use super::*;
use crate::session::{GoalBlocker, GoalState};
use serde::{Deserialize, Serialize};

pub const METHOD_GOALS_LIST: &str = "_goose/unstable/goals/list";
pub const METHOD_GOALS_GET: &str = "_goose/unstable/goals/get";
pub const METHOD_GOALS_UPSERT: &str = "_goose/unstable/goals/upsert";
pub const METHOD_GOALS_ACTION: &str = "_goose/unstable/goals/action";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionGoalDto {
    pub session_id: String,
    pub session_name: String,
    pub working_dir: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grind: Option<String>,
    /// Active text (`goal` or `grind`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// `"goal"` or `"grind"`.
    pub mode: String,
    pub active: bool,
    pub paused: bool,
    pub elapsed_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub budget_minutes: Option<u64>,
    pub timer_expired: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remaining_ms: Option<u64>,
    pub recovery_attempts: u32,
    pub max_recovery_attempts: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocker: Option<GoalBlocker>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalsListResponse {
    pub goals: Vec<SessionGoalDto>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalsGetRequest {
    pub session_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalsGetResponse {
    pub goal: SessionGoalDto,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalsUpsertRequest {
    pub session_id: String,
    pub text: String,
    /// `"goal"` (default) or `"grind"`.
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub budget_minutes: Option<u64>,
    #[serde(default)]
    pub max_recovery_attempts: Option<u32>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalsActionRequest {
    pub session_id: String,
    /// `"pause"`, `"resume"`, `"set_timer"`, `"unblock"`, or `"clear"`.
    pub action: String,
    #[serde(default)]
    pub budget_minutes: Option<u64>,
    #[serde(default)]
    pub extend_minutes: Option<u64>,
    #[serde(default)]
    pub hint: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalsActionResponse {
    pub goal: SessionGoalDto,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resume_prompt: Option<String>,
}

fn to_session_goal_dto(session: &Session, state: &GoalState, now_ms: i64) -> SessionGoalDto {
    let elapsed_ms = state.effective_elapsed_ms(now_ms);
    let remaining_ms = state.remaining_ms(now_ms);
    let timer_expired = state.timer_expired || state.is_budget_exceeded(now_ms);
    SessionGoalDto {
        session_id: session.id.clone(),
        session_name: session.name.clone(),
        working_dir: session.working_dir.display().to_string(),
        goal: state.goal.clone(),
        grind: state.grind.clone(),
        text: state.active_text().map(str::to_string),
        mode: state.mode().to_string(),
        active: state.is_active(),
        paused: state.paused,
        elapsed_ms,
        started_at_ms: state.started_at_ms,
        budget_minutes: state.budget_minutes,
        timer_expired,
        remaining_ms,
        recovery_attempts: state.recovery_attempts,
        max_recovery_attempts: state.max_recovery_attempts,
        blocker: state.blocker.clone(),
        updated_at_ms: state.updated_at_ms,
    }
}

impl GooseAcpAgent {
    pub(super) async fn on_goals_list(
        &self,
    ) -> Result<GoalsListResponse, agent_client_protocol::Error> {
        let now_ms = GoalState::now_ms();
        let sessions = self
            .session_manager
            .list_sessions()
            .await
            .internal_err_ctx("Failed to list sessions for goals")?;

        let mut goals: Vec<SessionGoalDto> = sessions
            .iter()
            .filter_map(|session| {
                let state = GoalState::of(session);
                if state.is_active() || state.blocker.is_some() {
                    Some(to_session_goal_dto(session, &state, now_ms))
                } else {
                    None
                }
            })
            .collect();

        // Sort: blocked needing user input first, then active running, then paused, then recent.
        goals.sort_by(|a, b| {
            let a_blocked = a.blocker.as_ref().is_some_and(|bl| bl.needs_user_input);
            let b_blocked = b.blocker.as_ref().is_some_and(|bl| bl.needs_user_input);
            b_blocked
                .cmp(&a_blocked)
                .then_with(|| a.paused.cmp(&b.paused))
                .then_with(|| b.updated_at_ms.cmp(&a.updated_at_ms))
        });

        Ok(GoalsListResponse { goals })
    }

    pub(super) async fn on_goals_get(
        &self,
        req: GoalsGetRequest,
    ) -> Result<GoalsGetResponse, agent_client_protocol::Error> {
        let now_ms = GoalState::now_ms();
        let session = self
            .session_manager
            .get_session(&req.session_id, false)
            .await
            .invalid_params_err_ctx("Session not found")?;
        let state = GoalState::of(&session);
        Ok(GoalsGetResponse {
            goal: to_session_goal_dto(&session, &state, now_ms),
        })
    }

    pub(super) async fn on_goals_upsert(
        &self,
        req: GoalsUpsertRequest,
    ) -> Result<GoalsGetResponse, agent_client_protocol::Error> {
        let text = req.text.trim();
        if text.is_empty() {
            return Err(
                agent_client_protocol::Error::invalid_params().data("Goal text cannot be empty")
            );
        }

        let now_ms = GoalState::now_ms();
        let session = self
            .session_manager
            .get_session(&req.session_id, false)
            .await
            .invalid_params_err_ctx("Session not found")?;

        let mut state = GoalState::of(&session);
        let is_grind = req
            .mode
            .as_deref()
            .is_some_and(|m| m.eq_ignore_ascii_case("grind"));

        if is_grind {
            state.goal = None;
        } else {
            state.grind = None;
        }
        state.start_with(is_grind, text.to_string(), now_ms);
        state.set_budget_minutes(req.budget_minutes, now_ms);
        if let Some(max_rec) = req.max_recovery_attempts {
            state.max_recovery_attempts = max_rec.clamp(1, 10);
        }

        self.session_manager
            .set_extension_state(&req.session_id, &state)
            .await
            .internal_err_ctx("Failed to save goal state")?;

        Ok(GoalsGetResponse {
            goal: to_session_goal_dto(&session, &state, now_ms),
        })
    }

    pub(super) async fn on_goals_action(
        &self,
        req: GoalsActionRequest,
    ) -> Result<GoalsActionResponse, agent_client_protocol::Error> {
        let now_ms = GoalState::now_ms();
        let session = self
            .session_manager
            .get_session(&req.session_id, false)
            .await
            .invalid_params_err_ctx("Session not found")?;

        let mut state = GoalState::of(&session);
        let action = req.action.trim().to_ascii_lowercase();
        let mut resume_prompt = None;

        match action.as_str() {
            "pause" => {
                if state.is_active() {
                    state.pause(now_ms);
                }
            }
            "resume" => {
                if let Some(active) = state.active_text().map(str::to_string) {
                    state.resume(now_ms, req.extend_minutes.or(Some(60)));
                    let hint = req.hint.as_deref().map(str::trim).filter(|s| !s.is_empty());
                    resume_prompt = Some(match hint {
                        Some(h) => format!(
                            "Continue working toward the active goal: {active}\n\nAdditional guidance: {h}"
                        ),
                        None => format!("Continue working toward the active goal: {active}"),
                    });
                }
            }
            "unblock" => {
                if let Some(active) = state.active_text().map(str::to_string) {
                    let prev_blocker = state
                        .blocker
                        .as_ref()
                        .map(|b| format!("[{}] {}", b.kind, b.summary));
                    state.resume(now_ms, req.extend_minutes.or(Some(60)));
                    let hint = req
                        .hint
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or("Blocker cleared — re-verify current state, switch approach if needed, and proceed.");
                    let prev_line = prev_blocker
                        .map(|b| format!("\nPrevious blocker: {b}"))
                        .unwrap_or_default();
                    resume_prompt = Some(format!(
                        "Blocker cleared — resume goal: {active}{prev_line}\n\nGuidance: {hint}"
                    ));
                }
            }
            "set_timer" => {
                state.set_budget_minutes(req.budget_minutes, now_ms);
            }
            "clear" => {
                state.clear_all(now_ms);
            }
            other => {
                return Err(agent_client_protocol::Error::invalid_params().data(format!(
                    "Unsupported goal action '{other}'; expected pause, resume, set_timer, unblock, or clear"
                )));
            }
        }

        self.session_manager
            .set_extension_state(&req.session_id, &state)
            .await
            .internal_err_ctx("Failed to persist goal action")?;

        Ok(GoalsActionResponse {
            goal: to_session_goal_dto(&session, &state, now_ms),
            resume_prompt,
        })
    }
}

//! Decides whether a completed response should finish, continue, recover from a
//! goal blocker, or retry the turn.

use anyhow::{anyhow, Result};
use async_trait::async_trait;
use goose_agent::inference::is_empty_response_marker;
use std::time::Duration;

use crate::agents::retry::{
    execute_on_failure_command_with_timeout, execute_success_checks_with_timeout,
};
use crate::agents::state_machine::{
    applied, ends_turn, messages_since_kickoff, not_applicable, trailing_error, yielded,
    yielded_with, ConversationEffect, Emitter, GooseEffect, Operation, OperationResult,
    SlashCommand,
};
use crate::agents::types::RetryConfig;
use crate::conversation::message::{
    Message, MessageContent, MessageErrorKind, SystemNotificationType,
};
use crate::conversation::Conversation;
use crate::session::{GoalState, Session};

pub(super) const NUDGED: &str = "nudged";
pub(super) const ATTEMPTS: &str = "attempts";
const TOOL_RECOVERY_TAG: &str = "tool_recovery_after";
const CONSECUTIVE_TOOL_ERRORS_FOR_RECOVERY: usize = 3;

fn retry_error(error: &str) -> Message {
    Message::assistant().with_error(
        MessageErrorKind::Other,
        format!("Retry logic encountered an error: {error}"),
    )
}

fn format_goal_duration(ms: u64) -> String {
    let total_sec = ms / 1000;
    let h = total_sec / 3600;
    let m = (total_sec % 3600) / 60;
    let s = total_sec % 60;
    if h > 0 {
        format!("{h}h {m:02}m {s:02}s")
    } else {
        format!("{m}m {s:02}s")
    }
}

fn format_goal_status_line(label: &str, value: &str, state: &GoalState, now_ms: i64) -> String {
    let mut parts = vec![format!("Current {label}: {value}")];
    let mut meta = Vec::new();
    if state.paused {
        meta.push("paused".to_string());
    }
    if let Some(budget) = state.budget_minutes {
        let elapsed = state.effective_elapsed_ms(now_ms);
        let rem = state.remaining_ms(now_ms).unwrap_or(0);
        if state.timer_expired {
            meta.push(format!("timer expired ({budget}m budget)"));
        } else {
            meta.push(format!(
                "elapsed {}, remaining {} of {budget}m",
                format_goal_duration(elapsed),
                format_goal_duration(rem)
            ));
        }
    } else if state.paused || state.blocker.is_some() {
        meta.push(format!(
            "elapsed {}",
            format_goal_duration(state.effective_elapsed_ms(now_ms))
        ));
    }
    if let Some(blocker) = &state.blocker {
        meta.push(format!("blocked [{}]: {}", blocker.kind, blocker.summary));
    }
    if !meta.is_empty() {
        parts.push(format!("({})", meta.join("; ")));
    }
    parts.join(" ")
}

fn extract_trailing_error_detail(
    conversation: &Conversation,
) -> Option<(MessageErrorKind, String)> {
    let kind = trailing_error(conversation)?;
    let last = conversation.last()?;
    let detail = last
        .content
        .iter()
        .find_map(|c| match c {
            MessageContent::Error(err) => Some(err.message.clone()),
            _ => None,
        })
        .unwrap_or_else(|| format!("{kind:?}"));
    Some((kind, detail))
}

/// Returns `Some(summary)` if the assistant text explicitly declares an external
/// blocker that requires user intervention (so the goal should pause instead of
/// being silently cleared).
pub(crate) fn detect_self_declared_blocker(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let strong_markers = [
        "blocked:",
        "status: blocked",
        "i am blocked",
        "i'm blocked",
        "cannot proceed without",
        "unable to proceed without",
        "requires manual intervention",
        "needs user input",
        "waiting for user",
        "complete the captcha",
        "captcha challenge",
        "payment required",
        "credentials required",
    ];
    if !strong_markers.iter().any(|marker| lower.contains(marker)) {
        return None;
    }
    let summary_line = trimmed
        .lines()
        .find(|line| {
            let l = line.to_ascii_lowercase();
            strong_markers.iter().any(|m| l.contains(m))
        })
        .unwrap_or_else(|| trimmed.lines().next().unwrap_or(trimmed))
        .trim();
    let clipped: String = summary_line.chars().take(240).collect();
    Some(clipped)
}

/// Inspects trailing tool responses since kickoff and returns
/// `Some((last_tool_msg_key, summary))` when at least `CONSECUTIVE_TOOL_ERRORS_FOR_RECOVERY`
/// consecutive tool calls ended in error.
fn detect_consecutive_tool_error_streak(messages: &[Message]) -> Option<(String, String)> {
    let mut consecutive = 0usize;
    let mut last_error_text = String::new();
    let mut last_key = String::new();

    for (idx, msg) in messages.iter().enumerate().rev() {
        let mut saw_tool_resp = false;
        let mut msg_had_error = false;
        let mut msg_had_success = false;
        for content in &msg.content {
            if let MessageContent::ToolResponse(resp) = content {
                saw_tool_resp = true;
                match &resp.tool_result {
                    Err(err) => {
                        msg_had_error = true;
                        if last_error_text.is_empty() {
                            last_error_text = err.to_string();
                        }
                    }
                    Ok(call_res) if call_res.is_error == Some(true) => {
                        msg_had_error = true;
                        if last_error_text.is_empty() {
                            last_error_text = call_res
                                .content
                                .iter()
                                .filter_map(|c| c.as_text().map(|t| t.text.as_str()))
                                .collect::<Vec<_>>()
                                .join(" ");
                        }
                    }
                    Ok(_) => {
                        msg_had_success = true;
                    }
                }
            }
        }
        if saw_tool_resp {
            if msg_had_success {
                break;
            }
            if msg_had_error {
                if last_key.is_empty() {
                    last_key = msg.id.clone().unwrap_or_else(|| format!("idx:{idx}"));
                }
                consecutive += 1;
            }
        } else if !msg.as_concat_text().trim().is_empty() && consecutive == 0 {
            // Keep scanning past the trailing assistant summary message.
            continue;
        } else if consecutive > 0 {
            // Keep scanning across intermediate assistant tool-request turns.
            continue;
        }
    }

    if consecutive >= CONSECUTIVE_TOOL_ERRORS_FOR_RECOVERY {
        let clipped: String = last_error_text.trim().chars().take(200).collect();
        let summary = if clipped.is_empty() {
            format!("{consecutive} consecutive tool calls failed")
        } else {
            format!("{consecutive} consecutive tool calls failed (last: {clipped})")
        };
        Some((last_key, summary))
    } else {
        None
    }
}

fn is_fatal_error(kind: &MessageErrorKind, detail: &str) -> bool {
    if matches!(
        kind,
        MessageErrorKind::Authentication | MessageErrorKind::CreditsExhausted
    ) {
        return true;
    }
    let lower = detail.to_ascii_lowercase();
    lower.contains("invalid api key")
        || lower.contains("unauthorized")
        || lower.contains("insufficient_quota")
        || lower.contains("billing")
}

fn build_transient_error_recovery_prompt(
    goal: &str,
    detail: &str,
    attempt: u32,
    max: u32,
) -> String {
    let lower = detail.to_ascii_lowercase();
    let strategy_hint = if lower.contains("-32602")
        || lower.contains("truncated")
        || lower.contains("stream decode")
    {
        "The previous step hit a truncated/stream-decode error (often caused by oversized tool arguments or output). Use smaller, incremental tool calls or file patches rather than large inline payloads."
    } else if lower.contains("context") || lower.contains("token") {
        "The previous step hit a context/token limit. Keep reasoning concise, avoid dumping large outputs, and focus on the next concrete verification step."
    } else {
        "The previous step hit a transient runtime/network error. Verify current workspace state before repeating any side-effecting step and continue cleanly."
    };

    format!(
        "Goal blocker recovery ({attempt}/{max}): previous turn interrupted by error: `{detail}`.\n\
         {strategy_hint}\n\n\
         **Active Goal:** {goal}\n\n\
         Continue working toward the goal. If this blocker genuinely requires user action, begin your reply with `BLOCKED:` and state exactly what is needed."
    )
}

pub struct RetryOperation {
    retry_timeout: Duration,
    on_failure_timeout: Duration,
}

impl RetryOperation {
    pub fn new(retry_timeout: Duration, on_failure_timeout: Duration) -> Self {
        Self {
            retry_timeout,
            on_failure_timeout,
        }
    }

    fn retry_config(session: &Session) -> Option<&RetryConfig> {
        session
            .recipe
            .as_ref()
            .and_then(|recipe| recipe.retry.as_ref())
    }

    fn reset_conversation(conversation: &Conversation) -> Result<Conversation> {
        let messages = messages_since_kickoff(conversation)?;
        let kickoff = conversation.len() - messages.len();
        Ok(Conversation::new_unvalidated(
            conversation.messages()[..=kickoff].to_vec(),
        ))
    }

    fn goal_was_nudged(&self, messages: &[Message]) -> bool {
        messages
            .iter()
            .any(|message| self.message_meta(message, NUDGED).is_some())
    }

    fn tool_streak_already_recovered(&self, messages: &[Message], streak_key: &str) -> bool {
        messages.iter().any(|message| {
            self.message_meta(message, TOOL_RECOVERY_TAG)
                .and_then(serde_json::Value::as_str)
                == Some(streak_key)
        })
    }

    /// Attempts are counted on the kickoff message because a retry replaces the
    /// conversation with everything up to and including it — the only message
    /// that outlives the attempt it belongs to.
    fn attempts(&self, messages: &[Message]) -> u32 {
        messages
            .first()
            .and_then(|message| self.message_meta(message, ATTEMPTS))
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0) as u32
    }

    fn pause_with_blocker(
        &self,
        state: &mut GoalState,
        kind: &str,
        summary: String,
        now_ms: i64,
        emit: &Emitter,
    ) -> Result<OperationResult<GooseEffect>> {
        state.record_blocker(kind, summary.clone(), true, now_ms);
        let notice = emit.message(Message::assistant().with_system_notification(
            SystemNotificationType::InlineMessage,
            format!(
                "Goal paused [{kind}]: {summary} — use `/goal unblock <hint>`, `/goal resume`, or the Goals tab to continue."
            ),
        ));
        yielded_with([GooseEffect::extension_state(state)?, notice.into()])
    }
}

#[async_trait]
impl Operation<Session, GooseEffect> for RetryOperation {
    fn name(&self) -> &'static str {
        "retry"
    }

    async fn run_command(
        &self,
        command: &SlashCommand<'_>,
        session: &Session,
        conversation: &Conversation,
        emit: &Emitter,
    ) -> Result<OperationResult<GooseEffect>> {
        let is_grind = match command.command {
            "goal" => false,
            "grind" => true,
            _ => return not_applicable(),
        };
        let label = if is_grind { "grind goal" } else { "goal" };
        let now_ms = GoalState::now_ms();
        let mut state = GoalState::of(session);
        let params = command.params_str.trim();

        let (first_token, rest_tokens) = params
            .split_once(char::is_whitespace)
            .map(|(a, b)| (a.to_ascii_lowercase(), b.trim()))
            .unwrap_or_else(|| (params.to_ascii_lowercase(), ""));

        let mut persist_state = false;
        let mut starts_turn = false;
        let mut kickoff_prompt: Option<String> = None;

        let response = if params.is_empty() || first_token == "status" {
            let current = if is_grind {
                state.grind.as_deref()
            } else {
                state.goal.as_deref()
            };
            match current {
                Some(value) => Message::assistant()
                    .with_text(format_goal_status_line(label, value, &state, now_ms)),
                None => Message::assistant().with_text(format!(
                    "No {label} set. Use `/{command_name} <description>` to set one.",
                    command_name = command.command
                )),
            }
        } else if matches!(first_token.as_str(), "off" | "clear" | "none") && rest_tokens.is_empty()
        {
            if is_grind {
                state.grind = None;
            } else {
                state.goal = None;
            }
            if !state.is_active() {
                state.clear_all(now_ms);
            } else {
                state.updated_at_ms = Some(now_ms);
            }
            persist_state = true;
            let text = if is_grind {
                "Grind cleared. The agent will finish normally."
            } else {
                "Goal cleared. The agent will finish normally."
            };
            Message::assistant().with_text(text)
        } else if first_token == "pause" && rest_tokens.is_empty() {
            if !state.is_active() {
                Message::assistant().with_text(format!("No active {label} to pause."))
            } else {
                state.pause(now_ms);
                persist_state = true;
                Message::assistant().with_text(format!(
                    "Paused {label} at {} elapsed. Use `/{} resume` or the Goals tab to continue.",
                    format_goal_duration(state.elapsed_ms),
                    command.command
                ))
            }
        } else if first_token == "resume" {
            if let Some(active) = state.active_text().map(str::to_string) {
                state.resume(now_ms, Some(60));
                persist_state = true;
                starts_turn = true;
                let extra = if rest_tokens.is_empty() {
                    String::new()
                } else {
                    format!("\n\nAdditional user guidance: {rest_tokens}")
                };
                kickoff_prompt = Some(format!(
                    "Resume working toward the active goal:\n\n**Goal:** {active}{extra}"
                ));
                Message::assistant().with_text(format!("Resumed {label}: {active}"))
            } else {
                Message::assistant().with_text(format!("No {label} set to resume."))
            }
        } else if matches!(first_token.as_str(), "timer" | "budget") {
            if rest_tokens.is_empty() {
                let current_budget = state
                    .budget_minutes
                    .map(|m| format!("{m}m"))
                    .unwrap_or_else(|| "unlimited".to_string());
                Message::assistant().with_text(format!(
                    "Current timer budget: {current_budget}. Usage: `/{} timer <30m|1h|2h|off>`.",
                    command.command
                ))
            } else if let Some(parsed_budget) = GoalState::parse_duration_minutes(rest_tokens) {
                state.set_budget_minutes(parsed_budget, now_ms);
                persist_state = true;
                let desc = parsed_budget
                    .map(|m| format!("{m} minutes"))
                    .unwrap_or_else(|| "unlimited".to_string());
                Message::assistant().with_text(format!("Goal timer budget set to {desc}."))
            } else {
                Message::assistant().with_text(format!(
                    "Invalid duration `{rest_tokens}`. Examples: `30m`, `1h`, `4h`, or `off`."
                ))
            }
        } else if first_token == "unblock" {
            if let Some(active) = state.active_text().map(str::to_string) {
                let prev_blocker = state
                    .blocker
                    .as_ref()
                    .map(|b| format!("[{}] {}", b.kind, b.summary));
                state.resume(now_ms, Some(60));
                persist_state = true;
                starts_turn = true;
                let hint_line = if rest_tokens.is_empty() {
                    "The user cleared the blocker. Re-assess the environment, switch strategy if needed, and proceed.".to_string()
                } else {
                    format!("User unblock guidance: {rest_tokens}")
                };
                let prev_line = prev_blocker
                    .map(|b| format!("\nPrevious blocker: {b}"))
                    .unwrap_or_default();
                kickoff_prompt = Some(format!(
                    "Blocker cleared — resume working toward the goal:\n\n**Goal:** {active}{prev_line}\n\n{hint_line}"
                ));
                Message::assistant()
                    .with_text(format!("Blocker cleared. Resuming {label}: {active}"))
            } else {
                Message::assistant().with_text(format!("No active {label} to unblock."))
            }
        } else {
            state.start_with(is_grind, params.to_string(), now_ms);
            persist_state = true;
            starts_turn = true;
            kickoff_prompt = Some(format!(
                "Start working toward this goal now:\n\n**Goal:** {params}"
            ));
            let text = if !is_grind {
                format!(
                    "Goal set. The agent will verify this goal is met before finishing:\n\n> {params}"
                )
            } else {
                format!(
                    "Grind goal set. The agent will keep working until max_turns is reached:\n\n> {params}"
                )
            };
            Message::assistant().with_text(text)
        };

        let command_message = messages_since_kickoff(conversation)?
            .first()
            .cloned()
            .ok_or_else(|| anyhow!("slash command conversation has no kickoff message"))?;
        let message_id = command_message
            .id
            .clone()
            .ok_or_else(|| anyhow!("Persisted slash command message has no id"))?;
        let command_message = command_message.with_visibility(true, false);
        let response = response.with_visibility(true, false);
        emit.message(command_message);
        let response = emit.message(response);

        let mut effects = vec![
            ConversationEffect::SetMessageVisibility {
                message_id,
                user_visible: true,
                agent_visible: false,
            }
            .into(),
            response.into(),
        ];
        if persist_state {
            effects.push(GooseEffect::extension_state(&state)?);
        }
        if starts_turn {
            if let Some(prompt) = kickoff_prompt {
                effects.push(
                    Message::user()
                        .with_text(prompt)
                        .with_visibility(false, true)
                        .into(),
                );
            }
            applied(effects)
        } else {
            yielded_with(effects)
        }
    }

    async fn run(
        &self,
        session: &Session,
        conversation: &Conversation,
        emit: &Emitter,
    ) -> Result<OperationResult<GooseEffect>> {
        let messages = messages_since_kickoff(conversation)?;
        let mut state = GoalState::of(session);
        let now_ms = GoalState::now_ms();

        // 0. Active goal pause / time-budget enforcement.
        if state.is_active() {
            if state.paused {
                if ends_turn(messages) || trailing_error(conversation).is_some() {
                    return yielded();
                }
                return not_applicable();
            }

            if state.is_budget_exceeded(now_ms) {
                let budget_min = state.budget_minutes.unwrap_or(0);
                state.timer_expired = true;
                return self.pause_with_blocker(
                    &mut state,
                    "time_budget_expired",
                    format!("Time budget of {budget_min}m reached"),
                    now_ms,
                    emit,
                );
            }

            // 1. Recover from trailing provider / stream / network errors while a goal is active.
            if let Some((err_kind, detail)) = extract_trailing_error_detail(conversation) {
                let goal_text = state.active_text().unwrap_or_default().to_string();
                let max_attempts = state.max_recovery_attempts.max(1);
                if is_fatal_error(&err_kind, &detail) {
                    return self.pause_with_blocker(
                        &mut state,
                        "auth_or_billing",
                        detail,
                        now_ms,
                        emit,
                    );
                }
                if state.recovery_attempts < max_attempts {
                    state.recovery_attempts += 1;
                    let attempt = state.recovery_attempts;
                    state.record_blocker("transient_error", detail.clone(), false, now_ms);
                    let recovery_prompt = build_transient_error_recovery_prompt(
                        &goal_text,
                        &detail,
                        attempt,
                        max_attempts,
                    );
                    let recovery_msg = Message::user()
                        .with_text(recovery_prompt)
                        .with_visibility(false, true);
                    emit.message(Message::assistant().with_system_notification(
                        SystemNotificationType::InlineMessage,
                        format!(
                            "Goal blocker recovery ({attempt}/{max_attempts}): transient error — retrying"
                        ),
                    ));
                    return applied([GooseEffect::extension_state(&state)?, recovery_msg.into()]);
                } else {
                    return self.pause_with_blocker(
                        &mut state,
                        "transient_error",
                        format!("Exhausted {max_attempts} recovery attempts; last error: {detail}"),
                        now_ms,
                        emit,
                    );
                }
            }

            // 2. Recover from empty / CoT-exhausted responses before EmptyResponseOperation yields.
            if let Some(last) = messages.last() {
                if is_empty_response_marker(last) && !last.is_user_visible() {
                    let goal_text = state.active_text().unwrap_or_default().to_string();
                    let max_attempts = state.max_recovery_attempts.max(1);
                    if state.recovery_attempts < max_attempts {
                        state.recovery_attempts += 1;
                        let attempt = state.recovery_attempts;
                        state.record_blocker(
                            "empty_response",
                            "Model returned an empty/truncated response (reasoning may have exhausted output budget)",
                            false,
                            now_ms,
                        );
                        let recovery_msg = Message::user()
                            .with_text(format!(
                                "Goal blocker recovery ({attempt}/{max_attempts}): your previous turn produced no final answer or tool call (likely due to output/reasoning token budget).\n\
                                 Keep reasoning brief and emit one concrete, small tool call or concise answer toward the goal:\n\n\
                                 **Goal:** {goal_text}"
                            ))
                            .with_visibility(false, true);
                        emit.message(Message::assistant().with_system_notification(
                            SystemNotificationType::InlineMessage,
                            format!(
                                "Goal blocker recovery ({attempt}/{max_attempts}): empty/truncated turn — retrying with shorter step"
                            ),
                        ));
                        return applied([
                            GooseEffect::extension_state(&state)?,
                            recovery_msg.into(),
                        ]);
                    } else {
                        return self.pause_with_blocker(
                            &mut state,
                            "empty_response",
                            format!(
                                "Model returned empty/truncated responses {max_attempts} times"
                            ),
                            now_ms,
                            emit,
                        );
                    }
                }
            }
        }

        if !ends_turn(messages) {
            return not_applicable();
        }

        // 3. Detect repeated tool-failure loops when the model tries to stop or spin.
        if state.is_active() {
            if let Some((streak_key, summary)) = detect_consecutive_tool_error_streak(messages) {
                if !self.tool_streak_already_recovered(messages, &streak_key) {
                    let max_attempts = state.max_recovery_attempts.max(1);
                    if state.recovery_attempts < max_attempts {
                        state.recovery_attempts += 1;
                        let attempt = state.recovery_attempts;
                        let goal_text = state.active_text().unwrap_or_default().to_string();
                        state.record_blocker("tool_failure_loop", summary.clone(), false, now_ms);
                        let mut recovery_msg = Message::user()
                            .with_text(format!(
                                "Goal blocker recovery ({attempt}/{max_attempts}): {summary}.\n\
                                 Stop repeating the failing command. Inspect the root cause or switch to a different approach/tool.\n\
                                 If external user input is required, reply starting with `BLOCKED:` explaining what is needed.\n\n\
                                 **Goal:** {goal_text}"
                            ))
                            .with_visibility(false, true);
                        self.set_message_meta(
                            &mut recovery_msg,
                            TOOL_RECOVERY_TAG,
                            serde_json::json!(streak_key),
                        );
                        emit.message(Message::assistant().with_system_notification(
                            SystemNotificationType::InlineMessage,
                            format!(
                                "Goal blocker recovery ({attempt}/{max_attempts}): repeated tool errors — requesting strategy switch"
                            ),
                        ));
                        return applied([
                            GooseEffect::extension_state(&state)?,
                            recovery_msg.into(),
                        ]);
                    } else {
                        return self.pause_with_blocker(
                            &mut state,
                            "tool_failure_loop",
                            summary,
                            now_ms,
                            emit,
                        );
                    }
                }
            }

            // 4. Preserve goal instead of clearing if assistant explicitly declares an unresolved blocker.
            if let Some(last_text) = messages.last().map(Message::as_concat_text) {
                if let Some(blocker_summary) = detect_self_declared_blocker(&last_text) {
                    return self.pause_with_blocker(
                        &mut state,
                        "self_declared",
                        blocker_summary,
                        now_ms,
                        emit,
                    );
                }
            }
        }

        if !self.goal_was_nudged(messages) {
            if let Some(goal) = &state.goal {
                let nudge = format!(
                    "Before finishing, check whether the following goal has been fully met:\n\n\
                     **Goal:** {goal}\n\n\
                     If not, continue working toward it."
                );
                let mut message = Message::user()
                    .with_text(&nudge)
                    .with_visibility(false, true);
                self.set_message_meta(&mut message, NUDGED, serde_json::json!(true));
                emit.message(Message::assistant().with_system_notification(
                    SystemNotificationType::InlineMessage,
                    format!("Goal: {goal}"),
                ));
                return applied([message.into()]);
            }
        }

        if let Some(grind) = &state.grind {
            let nudge = format!(
                "Keep working. The grind goal is not yet complete:\n\n\
                 **Goal:** {grind}\n\n\
                 Continue until it is fully done."
            );
            let message = Message::user()
                .with_text(&nudge)
                .with_visibility(false, true);
            emit.message(Message::assistant().with_system_notification(
                SystemNotificationType::InlineMessage,
                format!("Grind: {grind}"),
            ));
            return applied([message.into()]);
        }

        if state.goal.is_some() {
            state.clear_all(now_ms);
            return applied([GooseEffect::extension_state(&state)?]);
        }

        let Some(retry_config) = Self::retry_config(session) else {
            return not_applicable();
        };

        let retry_timeout = retry_config
            .timeout_seconds
            .map(Duration::from_secs)
            .unwrap_or(self.retry_timeout);
        let success =
            execute_success_checks_with_timeout(&retry_config.checks, retry_timeout).await;
        let success = match success {
            Ok(success) => success,
            Err(error) => {
                let message = emit.message(retry_error(&error.to_string()));
                return applied([message.into()]);
            }
        };
        if success {
            return not_applicable();
        }

        let attempts = self.attempts(messages);
        if attempts >= retry_config.max_retries {
            let message = Message::assistant().with_error(
                MessageErrorKind::Other,
                format!(
                    "Maximum retry attempts ({}) exceeded. Unable to complete the task successfully.",
                    retry_config.max_retries
                ),
            );
            #[cfg(feature = "telemetry")]
            crate::posthog::emit_error(
                "retry_max_exceeded",
                &format!("Max retries ({}) exceeded", retry_config.max_retries),
            );
            let message = emit.message(message);
            return applied([message.into()]);
        }

        if let Some(command) = &retry_config.on_failure {
            let timeout = retry_config
                .on_failure_timeout_seconds
                .map(Duration::from_secs)
                .unwrap_or(self.on_failure_timeout);
            if let Err(error) = execute_on_failure_command_with_timeout(command, timeout).await {
                let message = emit.message(retry_error(&error.to_string()));
                return applied([message.into()]);
            }
        }

        let mut reset = Self::reset_conversation(conversation)?;
        if let Some(kickoff) = reset.messages_mut().last_mut() {
            self.set_message_meta(kickoff, ATTEMPTS, serde_json::json!(attempts + 1));
        }
        applied([reset.into()])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::state_machine::{RunStatus, StepResult};
    use crate::session::ExtensionState;
    use rmcp::model::{CallToolResult, ContentBlock};
    use tokio_util::sync::CancellationToken;

    fn test_emitter() -> Emitter {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        Emitter::new(tx, CancellationToken::new())
    }

    fn dummy_session_with_goal(state: &GoalState) -> Session {
        let mut extension_data = crate::session::ExtensionData::default();
        state
            .to_extension_data(&mut extension_data)
            .expect("encode goal state");
        let now = chrono::Utc::now();
        Session {
            id: "test-goal-session".to_string(),
            working_dir: std::path::PathBuf::from("."),
            name: "Test Goal Session".to_string(),
            user_set_name: false,
            session_type: crate::session::SessionType::User,
            created_at: now,
            updated_at: now,
            extension_data,
            usage: Default::default(),
            accumulated_usage: Default::default(),
            accumulated_cost: None,
            schedule_id: None,
            recipe: None,
            user_recipe_values: None,
            conversation: None,
            message_count: 0,
            last_message_at: None,
            provider_name: None,
            model_config: None,
            goose_mode: Default::default(),
            archived_at: None,
            project_id: None,
            parent_session_id: None,
            last_message_snippet: None,
            system_prompt_override: None,
            system_prompt_extras: Default::default(),
            container: None,
        }
    }

    #[test]
    fn test_parse_duration_minutes() {
        assert_eq!(GoalState::parse_duration_minutes("30m"), Some(Some(30)));
        assert_eq!(GoalState::parse_duration_minutes("2h"), Some(Some(120)));
        assert_eq!(GoalState::parse_duration_minutes("45"), Some(Some(45)));
        assert_eq!(GoalState::parse_duration_minutes("off"), Some(None));
        assert_eq!(GoalState::parse_duration_minutes("unlimited"), Some(None));
        assert_eq!(GoalState::parse_duration_minutes("bad"), None);
    }

    #[test]
    fn test_detect_self_declared_blocker() {
        assert!(detect_self_declared_blocker("All tests pass, goal is met.").is_none());
        let hit = detect_self_declared_blocker(
            "Progress saved.\nBLOCKED: Waiting for OAuth token refresh from user.",
        )
        .expect("should detect blocker");
        assert!(hit.contains("BLOCKED:"));
    }

    #[test]
    fn test_goal_state_pause_resume_and_budget_expiry() {
        let mut state = GoalState::default();
        state.start_with(false, "ship tests".into(), 1_000);
        state.set_budget_minutes(Some(30), 1_000);
        assert!(!state.is_budget_exceeded(1_000 + 29 * 60_000));
        assert!(state.is_budget_exceeded(1_000 + 30 * 60_000));

        state.pause(1_000 + 10 * 60_000);
        assert!(state.paused);
        assert_eq!(state.elapsed_ms, 10 * 60_000);
        assert_eq!(state.effective_elapsed_ms(1_000 + 99 * 60_000), 10 * 60_000);

        state.timer_expired = true;
        state.resume(2_000_000, Some(60));
        assert!(!state.paused);
        assert!(!state.timer_expired);
        assert_eq!(state.budget_minutes, Some(90));
    }

    #[tokio::test]
    async fn test_transient_error_recovers_then_pauses_preserving_goal() {
        let op = RetryOperation::new(Duration::from_secs(5), Duration::from_secs(5));
        let emit = test_emitter();

        let mut state = GoalState::default();
        state.start_with(false, "finish benchmark".into(), GoalState::now_ms());
        state.max_recovery_attempts = 2;

        let conv = Conversation::new_unvalidated(vec![
            Message::user().with_text("continue"),
            Message::assistant().with_error(
                MessageErrorKind::Other,
                "Stream decode error: -32602 truncated",
            ),
        ]);

        // Attempt 1 -> recovers via applied(...) (RunStatus::Continuing)
        let session = dummy_session_with_goal(&state);
        let res = op.run(&session, &conv, &emit).await.unwrap();
        assert!(matches!(
            res,
            OperationResult::Applied(StepResult {
                status: RunStatus::Continuing,
                ..
            })
        ));

        // Once max_recovery_attempts is reached -> yields & pauses with needs_user_input
        state.recovery_attempts = 2;
        let session = dummy_session_with_goal(&state);
        let res = op.run(&session, &conv, &emit).await.unwrap();
        assert!(matches!(
            res,
            OperationResult::Applied(StepResult {
                status: RunStatus::Yielded,
                ..
            })
        ));
    }

    #[tokio::test]
    async fn test_fatal_auth_error_pauses_immediately() {
        let op = RetryOperation::new(Duration::from_secs(5), Duration::from_secs(5));
        let emit = test_emitter();

        let mut state = GoalState::default();
        state.start_with(false, "finish benchmark".into(), GoalState::now_ms());
        let session = dummy_session_with_goal(&state);

        let conv = Conversation::new_unvalidated(vec![
            Message::user().with_text("continue"),
            Message::assistant()
                .with_error(MessageErrorKind::Authentication, "401 Invalid API key"),
        ]);

        let res = op.run(&session, &conv, &emit).await.unwrap();
        assert!(matches!(
            res,
            OperationResult::Applied(StepResult {
                status: RunStatus::Yielded,
                ..
            })
        ));
    }

    #[tokio::test]
    async fn test_tool_failure_loop_triggers_recovery() {
        let op = RetryOperation::new(Duration::from_secs(5), Duration::from_secs(5));
        let emit = test_emitter();

        let mut state = GoalState::default();
        state.start_with(false, "fix build".into(), GoalState::now_ms());
        let session = dummy_session_with_goal(&state);

        let err_res = || {
            Ok(CallToolResult::error(vec![ContentBlock::text(
                "command failed: syntax error",
            )]))
        };
        let conv = Conversation::new_unvalidated(vec![
            Message::user().with_text("fix it"),
            Message::user()
                .with_id("t1")
                .with_tool_response("c1", err_res()),
            Message::user()
                .with_id("t2")
                .with_tool_response("c2", err_res()),
            Message::user()
                .with_id("t3")
                .with_tool_response("c3", err_res()),
            Message::assistant().with_text("I tried three times and gave up."),
        ]);

        let res = op.run(&session, &conv, &emit).await.unwrap();
        assert!(matches!(
            res,
            OperationResult::Applied(StepResult {
                status: RunStatus::Continuing,
                ..
            })
        ));
    }

    #[tokio::test]
    async fn test_self_declared_blocker_pauses_instead_of_clearing() {
        let op = RetryOperation::new(Duration::from_secs(5), Duration::from_secs(5));
        let emit = test_emitter();

        let mut state = GoalState::default();
        state.start_with(false, "deploy release".into(), GoalState::now_ms());
        let session = dummy_session_with_goal(&state);

        let conv = Conversation::new_unvalidated(vec![
            Message::user().with_text("go"),
            Message::assistant()
                .with_text("BLOCKED: Credentials required for registry login before pushing."),
        ]);

        let res = op.run(&session, &conv, &emit).await.unwrap();
        assert!(matches!(
            res,
            OperationResult::Applied(StepResult {
                status: RunStatus::Yielded,
                ..
            })
        ));
    }

    #[tokio::test]
    async fn test_expired_timer_pauses_goal() {
        let op = RetryOperation::new(Duration::from_secs(5), Duration::from_secs(5));
        let emit = test_emitter();

        let mut state = GoalState::default();
        let long_ago = GoalState::now_ms() - 120 * 60_000;
        state.start_with(false, "overnight sweep".into(), long_ago);
        state.set_budget_minutes(Some(60), long_ago);
        let session = dummy_session_with_goal(&state);

        let conv = Conversation::new_unvalidated(vec![
            Message::user().with_text("keep going"),
            Message::assistant().with_text("Still working on step 4."),
        ]);

        let res = op.run(&session, &conv, &emit).await.unwrap();
        assert!(matches!(
            res,
            OperationResult::Applied(StepResult {
                status: RunStatus::Yielded,
                ..
            })
        ));
    }
}

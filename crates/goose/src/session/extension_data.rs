// Extension data management for sessions
// Provides a simple way to store extension-specific data with versioned keys

use crate::config::base::Config;
use crate::config::extensions::is_extension_available;
use crate::config::ExtensionConfig;
use crate::session::{Session, SessionManager};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

/// Extension data containing all extension states
/// Keys are in format "extension_name.version" (e.g., "todo.v0")
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ExtensionData {
    #[serde(flatten)]
    pub extension_states: HashMap<String, Value>,
}

impl ExtensionData {
    /// Create a new empty ExtensionData
    pub fn new() -> Self {
        Self {
            extension_states: HashMap::new(),
        }
    }

    /// Get extension state for a specific extension and version
    pub fn get_extension_state(&self, extension_name: &str, version: &str) -> Option<&Value> {
        let key = format!("{}.{}", extension_name, version);
        self.extension_states.get(&key)
    }

    /// Set extension state for a specific extension and version
    pub fn set_extension_state(&mut self, extension_name: &str, version: &str, state: Value) {
        let key = format!("{}.{}", extension_name, version);
        self.extension_states.insert(key, state);
    }
}

/// Helper trait for extension-specific state management
pub trait ExtensionState: Sized + Serialize + for<'de> Deserialize<'de> {
    /// The name of the extension
    const EXTENSION_NAME: &'static str;

    /// The version of the extension state format
    const VERSION: &'static str;

    /// Convert from JSON value
    fn from_value(value: &Value) -> Result<Self> {
        serde_json::from_value(value.clone()).map_err(|e| {
            anyhow::anyhow!(
                "Failed to deserialize {} state: {}",
                Self::EXTENSION_NAME,
                e
            )
        })
    }

    /// Convert to JSON value
    fn to_value(&self) -> Result<Value> {
        serde_json::to_value(self).map_err(|e| {
            anyhow::anyhow!("Failed to serialize {} state: {}", Self::EXTENSION_NAME, e)
        })
    }

    /// Get state from extension data
    fn from_extension_data(extension_data: &ExtensionData) -> Option<Self> {
        extension_data
            .get_extension_state(Self::EXTENSION_NAME, Self::VERSION)
            .and_then(|v| Self::from_value(v).ok())
    }

    /// Save state to extension data
    fn to_extension_data(&self, extension_data: &mut ExtensionData) -> Result<()> {
        let value = self.to_value()?;
        extension_data.set_extension_state(Self::EXTENSION_NAME, Self::VERSION, value);
        Ok(())
    }
}

/// TODO extension state implementation
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TodoState {
    pub content: String,
}

impl ExtensionState for TodoState {
    const EXTENSION_NAME: &'static str = "todo";
    const VERSION: &'static str = "v0";
}

impl TodoState {
    /// Create a new TODO state
    pub fn new(content: String) -> Self {
        Self { content }
    }
}

pub const DEFAULT_GOAL_MAX_RECOVERY_ATTEMPTS: u32 = 3;

fn default_max_recovery_attempts() -> u32 {
    DEFAULT_GOAL_MAX_RECOVERY_ATTEMPTS
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GoalBlocker {
    /// Classification such as `"transient_error"`, `"empty_response"`,
    /// `"tool_failure_loop"`, `"self_declared"`, `"auth_or_billing"`, or
    /// `"time_budget_expired"`.
    pub kind: String,
    pub summary: String,
    pub detected_at_ms: i64,
    #[serde(default)]
    pub recovery_attempts: u32,
    #[serde(default)]
    pub needs_user_input: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GoalState {
    pub goal: Option<String>,
    pub grind: Option<String>,
    #[serde(default)]
    pub paused: bool,
    /// Accumulated active milliseconds prior to the current active run.
    #[serde(default)]
    pub elapsed_ms: u64,
    /// Epoch milliseconds when the current active timer started (`None` when paused/cleared).
    #[serde(default)]
    pub started_at_ms: Option<i64>,
    /// Optional total time budget in minutes (`None` = unlimited).
    #[serde(default)]
    pub budget_minutes: Option<u64>,
    #[serde(default)]
    pub timer_expired: bool,
    #[serde(default)]
    pub recovery_attempts: u32,
    #[serde(default = "default_max_recovery_attempts")]
    pub max_recovery_attempts: u32,
    #[serde(default)]
    pub blocker: Option<GoalBlocker>,
    #[serde(default)]
    pub updated_at_ms: Option<i64>,
}

impl Default for GoalState {
    fn default() -> Self {
        Self {
            goal: None,
            grind: None,
            paused: false,
            elapsed_ms: 0,
            started_at_ms: None,
            budget_minutes: None,
            timer_expired: false,
            recovery_attempts: 0,
            max_recovery_attempts: DEFAULT_GOAL_MAX_RECOVERY_ATTEMPTS,
            blocker: None,
            updated_at_ms: None,
        }
    }
}

impl ExtensionState for GoalState {
    const EXTENSION_NAME: &'static str = "goal";
    const VERSION: &'static str = "v0";
}

impl GoalState {
    pub fn of(session: &Session) -> Self {
        Self::from_extension_data(&session.extension_data).unwrap_or_default()
    }

    pub fn now_ms() -> i64 {
        chrono::Utc::now().timestamp_millis()
    }

    pub fn is_active(&self) -> bool {
        self.goal.is_some() || self.grind.is_some()
    }

    pub fn active_text(&self) -> Option<&str> {
        self.goal.as_deref().or(self.grind.as_deref())
    }

    pub fn mode(&self) -> &'static str {
        if self.grind.is_some() && self.goal.is_none() {
            "grind"
        } else {
            "goal"
        }
    }

    pub fn effective_elapsed_ms(&self, now_ms: i64) -> u64 {
        if self.paused {
            return self.elapsed_ms;
        }
        let delta = self
            .started_at_ms
            .map(|start| (now_ms - start).max(0) as u64)
            .unwrap_or(0);
        self.elapsed_ms.saturating_add(delta)
    }

    pub fn remaining_ms(&self, now_ms: i64) -> Option<u64> {
        let budget_ms = self.budget_minutes?.saturating_mul(60_000);
        Some(budget_ms.saturating_sub(self.effective_elapsed_ms(now_ms)))
    }

    pub fn is_budget_exceeded(&self, now_ms: i64) -> bool {
        let Some(budget_min) = self.budget_minutes else {
            return false;
        };
        let budget_ms = budget_min.saturating_mul(60_000);
        self.effective_elapsed_ms(now_ms) >= budget_ms
    }

    pub fn start_with(&mut self, is_grind: bool, text: String, now_ms: i64) {
        let unchanged = if is_grind {
            self.grind.as_deref() == Some(text.as_str())
        } else {
            self.goal.as_deref() == Some(text.as_str())
        };
        if is_grind {
            self.grind = Some(text);
        } else {
            self.goal = Some(text);
        }
        if !unchanged {
            self.elapsed_ms = 0;
        }
        self.paused = false;
        self.started_at_ms = Some(now_ms);
        self.timer_expired = false;
        self.recovery_attempts = 0;
        self.blocker = None;
        if self.max_recovery_attempts == 0 {
            self.max_recovery_attempts = DEFAULT_GOAL_MAX_RECOVERY_ATTEMPTS;
        }
        self.updated_at_ms = Some(now_ms);
    }

    pub fn pause(&mut self, now_ms: i64) {
        self.elapsed_ms = self.effective_elapsed_ms(now_ms);
        self.paused = true;
        self.started_at_ms = None;
        self.updated_at_ms = Some(now_ms);
    }

    pub fn resume(&mut self, now_ms: i64, extend_if_expired_minutes: Option<u64>) {
        if self.timer_expired {
            if let Some(budget) = self.budget_minutes {
                let extra = extend_if_expired_minutes.unwrap_or(60);
                self.budget_minutes = Some(budget.saturating_add(extra));
            }
            self.timer_expired = false;
        }
        self.paused = false;
        self.started_at_ms = Some(now_ms);
        self.recovery_attempts = 0;
        self.blocker = None;
        self.updated_at_ms = Some(now_ms);
    }

    pub fn set_budget_minutes(&mut self, budget_minutes: Option<u64>, now_ms: i64) {
        self.budget_minutes = budget_minutes;
        self.timer_expired = self.is_budget_exceeded(now_ms);
        self.updated_at_ms = Some(now_ms);
    }

    pub fn record_blocker(
        &mut self,
        kind: impl Into<String>,
        summary: impl Into<String>,
        needs_user_input: bool,
        now_ms: i64,
    ) {
        self.blocker = Some(GoalBlocker {
            kind: kind.into(),
            summary: summary.into(),
            detected_at_ms: now_ms,
            recovery_attempts: self.recovery_attempts,
            needs_user_input,
        });
        if needs_user_input {
            self.pause(now_ms);
        } else {
            self.updated_at_ms = Some(now_ms);
        }
    }

    pub fn clear_blocker(&mut self, now_ms: i64) {
        self.blocker = None;
        self.recovery_attempts = 0;
        self.updated_at_ms = Some(now_ms);
    }

    pub fn clear_all(&mut self, now_ms: i64) {
        *self = Self {
            updated_at_ms: Some(now_ms),
            ..Self::default()
        };
    }

    pub fn parse_duration_minutes(spec: &str) -> Option<Option<u64>> {
        let lower = spec.trim().to_ascii_lowercase();
        if lower.is_empty() {
            return None;
        }
        if matches!(lower.as_str(), "off" | "none" | "clear" | "unlimited" | "0") {
            return Some(None);
        }
        if let Some(hours) = lower.strip_suffix('h') {
            let n = hours.trim().parse::<u64>().ok()?;
            return (n > 0).then_some(Some(n.saturating_mul(60)));
        }
        if let Some(mins) = lower.strip_suffix('m') {
            let n = mins.trim().parse::<u64>().ok()?;
            return (n > 0).then_some(Some(n));
        }
        let n = lower.parse::<u64>().ok()?;
        (n > 0).then_some(Some(n))
    }
}

/// Enabled extensions state implementation for storing which extensions are active
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnabledExtensionsState {
    pub extensions: Vec<ExtensionConfig>,
}

impl ExtensionState for EnabledExtensionsState {
    const EXTENSION_NAME: &'static str = "enabled_extensions";
    const VERSION: &'static str = "v0";
}

impl EnabledExtensionsState {
    pub fn new(extensions: Vec<ExtensionConfig>) -> Self {
        Self { extensions }
    }

    pub fn check_unique_keys(extensions: &[ExtensionConfig]) -> Result<()> {
        let mut keys = std::collections::HashSet::new();
        match extensions.iter().find(|config| !keys.insert(config.key())) {
            Some(config) => Err(anyhow::anyhow!(
                "extension '{}' appears twice in the selection",
                config.name()
            )),
            None => Ok(()),
        }
    }

    pub fn from_extension_data(extension_data: &ExtensionData) -> Option<Self> {
        let mut state = <Self as ExtensionState>::from_extension_data(extension_data)?;
        state.extensions.retain(is_extension_available);
        Some(state)
    }

    pub fn extensions_or_default(
        extension_data: Option<&ExtensionData>,
        config: &Config,
    ) -> Vec<ExtensionConfig> {
        extension_data
            .and_then(Self::from_extension_data)
            .map(|state| state.extensions)
            .unwrap_or_else(|| {
                crate::config::extensions::get_enabled_extensions_with_config(config)
            })
    }

    pub async fn for_session(
        session_manager: &SessionManager,
        session_id: &str,
        config: &Config,
    ) -> Vec<ExtensionConfig> {
        let session = session_manager.get_session(session_id, false).await.ok();
        Self::extensions_or_default(session.as_ref().map(|s| &s.extension_data), config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::NamedTempFile;
    use test_case::test_case;

    fn test_config() -> Config {
        let config_file = NamedTempFile::new().unwrap();
        let secrets_file = NamedTempFile::new().unwrap();
        Config::new_with_file_secrets(config_file.path(), secrets_file.path()).unwrap()
    }

    fn test_extension() -> ExtensionConfig {
        ExtensionConfig::Builtin {
            name: "developer".into(),
            description: "dev".into(),
            display_name: None,
            timeout: None,
            bundled: None,
            available_tools: vec![],
        }
    }

    fn extension_data_with(extensions: Vec<ExtensionConfig>) -> ExtensionData {
        let mut data = ExtensionData::new();
        EnabledExtensionsState::new(extensions)
            .to_extension_data(&mut data)
            .unwrap();
        data
    }

    #[test_case(
        Some(extension_data_with(vec![test_extension()])),
        Some(vec![test_extension()])
        ; "prefers_session_data"
    )]
    #[test_case(None, None ; "no_session_falls_back_to_config")]
    #[test_case(Some(ExtensionData::default()), None ; "empty_session_data_falls_back_to_config")]
    fn test_extensions_or_default(
        extension_data: Option<ExtensionData>,
        expected: Option<Vec<ExtensionConfig>>,
    ) {
        let config = test_config();
        let expected = expected.unwrap_or_else(|| {
            crate::config::extensions::get_enabled_extensions_with_config(&config)
        });
        assert_eq!(
            EnabledExtensionsState::extensions_or_default(extension_data.as_ref(), &config),
            expected,
        );
    }

    #[test]
    fn test_extension_data_basic_operations() {
        let mut extension_data = ExtensionData::new();

        // Test setting and getting extension state
        let todo_state = json!({"content": "- Task 1\n- Task 2"});
        extension_data.set_extension_state("todo", "v0", todo_state.clone());

        assert_eq!(
            extension_data.get_extension_state("todo", "v0"),
            Some(&todo_state)
        );
        assert_eq!(extension_data.get_extension_state("todo", "v1"), None);
    }

    #[test]
    fn test_multiple_extension_states() {
        let mut extension_data = ExtensionData::new();

        // Add multiple extension states
        extension_data.set_extension_state("todo", "v0", json!("TODO content"));
        extension_data.set_extension_state("memory", "v1", json!({"items": ["item1", "item2"]}));
        extension_data.set_extension_state("config", "v2", json!({"setting": true}));

        // Check all states exist
        assert_eq!(extension_data.extension_states.len(), 3);
        assert!(extension_data.get_extension_state("todo", "v0").is_some());
        assert!(extension_data.get_extension_state("memory", "v1").is_some());
        assert!(extension_data.get_extension_state("config", "v2").is_some());
    }

    #[test]
    fn test_todo_state_trait() {
        let mut extension_data = ExtensionData::new();

        // Create and save TODO state
        let todo = TodoState::new("- Task 1\n- Task 2".to_string());
        todo.to_extension_data(&mut extension_data).unwrap();

        // Retrieve TODO state
        let retrieved = TodoState::from_extension_data(&extension_data);
        assert!(retrieved.is_some());
        assert_eq!(retrieved.unwrap().content, "- Task 1\n- Task 2");
    }

    #[test]
    fn test_extension_data_serialization() {
        let mut extension_data = ExtensionData::new();
        extension_data.set_extension_state("todo", "v0", json!("TODO content"));
        extension_data.set_extension_state("memory", "v1", json!({"key": "value"}));

        // Serialize to JSON
        let json = serde_json::to_value(&extension_data).unwrap();

        // Check the structure
        assert!(json.is_object());
        assert_eq!(json.get("todo.v0"), Some(&json!("TODO content")));
        assert_eq!(json.get("memory.v1"), Some(&json!({"key": "value"})));

        // Deserialize back
        let deserialized: ExtensionData = serde_json::from_value(json).unwrap();
        assert_eq!(
            deserialized.get_extension_state("todo", "v0"),
            Some(&json!("TODO content"))
        );
        assert_eq!(
            deserialized.get_extension_state("memory", "v1"),
            Some(&json!({"key": "value"}))
        );
    }

    #[test]
    fn test_enabled_extensions_state_filters_unavailable_platform() {
        let mut extension_data = ExtensionData::new();
        let state = EnabledExtensionsState::new(vec![
            ExtensionConfig::Platform {
                name: "definitely_not_real_platform_extension".to_string(),
                description: "unknown".to_string(),
                display_name: None,
                bundled: None,
                available_tools: Vec::new(),
            },
            ExtensionConfig::Builtin {
                name: "developer".to_string(),
                description: "".to_string(),
                display_name: Some("Developer".to_string()),
                timeout: None,
                bundled: None,
                available_tools: Vec::new(),
            },
        ]);

        state.to_extension_data(&mut extension_data).unwrap();

        let loaded =
            EnabledExtensionsState::from_extension_data(&extension_data).expect("state present");
        let names: Vec<String> = loaded.extensions.iter().map(|ext| ext.name()).collect();

        assert!(names.iter().any(|name| name == "developer"));
        assert!(!names
            .iter()
            .any(|name| name == "definitely_not_real_platform_extension"));
    }
}

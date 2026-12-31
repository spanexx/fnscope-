//! Pure compaction policy: settings parsing, context-window math and estimates.

use fnscope_store::{AssistantCompaction, AssistantMessage, AssistantSession};
use serde_json::Value;

use crate::agent::curated::ModelOption;
use crate::ai_settings::AiSettings;
use crate::assistant_memory::estimate_tokens;

/// Saved default buffer share when a model window is known.
pub const DEFAULT_COMPACTION_BUFFER: &str = "15%";
/// Saved default tokens kept verbatim beside the checkpoint.
pub const DEFAULT_COMPACTION_KEEP_TOKENS: i64 = 15_000;
/// Default share of the model window reserved below the auto-compaction trigger.
const DEFAULT_BUFFER_SHARE: f64 = 0.15;
/// Minimum reserve applied for windows large enough to afford it.
const RESERVE_MIN: usize = 16_000;
/// Windows at least this large keep `RESERVE_MIN` free by default.
const RESERVE_MIN_WINDOW: usize = 32_000;

/// True when the buffer string should use the default shared threshold rule.
pub fn is_default_buffer(raw: &str) -> bool {
    let trimmed = raw.trim();
    trimmed.is_empty() || trimmed == DEFAULT_COMPACTION_BUFFER
}

/// Parses a percentage spec from `1%` to `99%`, decimals allowed.
fn percent_buffer(raw: &str) -> Option<f64> {
    let number = raw.trim().strip_suffix('%')?;
    if number.is_empty() || number.chars().any(char::is_whitespace) {
        return None;
    }
    let value = number.parse::<f64>().ok()?;
    (value.is_finite() && (1.0..=99.0).contains(&value)).then_some(value)
}

/// Parses a non-negative integer token count string.
fn token_buffer(raw: &str) -> Option<usize> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || !trimmed.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    trimmed.parse::<usize>().ok()
}

/// Validates a browser-supplied compaction buffer string.
pub fn validate_compaction_buffer(raw: &str) -> Result<(), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || percent_buffer(trimmed).is_some() || token_buffer(trimmed).is_some() {
        return Ok(());
    }
    Err("compaction buffer must be a percentage from 1% to 99% or a token count".to_owned())
}

/// Normalizes an invalid saved buffer back to the documented default.
pub fn normalize_compaction_buffer(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return DEFAULT_COMPACTION_BUFFER.to_owned();
    }
    if validate_compaction_buffer(trimmed).is_ok() {
        trimmed.to_owned()
    } else {
        DEFAULT_COMPACTION_BUFFER.to_owned()
    }
}

/// Normalizes a saved keep budget, treating negative values as the default.
pub fn normalize_compaction_keep_tokens(value: i64) -> i64 {
    if value >= 0 {
        value
    } else {
        DEFAULT_COMPACTION_KEEP_TOKENS
    }
}

/// Input window from `limit.context` / `limit.input`, capped like OpenCode.
///
/// The context window also holds the reply, so an input limit above it is clamped.
pub fn context_window_from_limit(object: &Value) -> Option<usize> {
    let limit = object.get("limit")?;
    let read = |key: &str| -> Option<usize> {
        limit
            .get(key)
            .and_then(|value| {
                value
                    .as_u64()
                    .or_else(|| value.as_i64().filter(|v| *v > 0).map(|v| v as u64))
            })
            .map(|value| value as usize)
            .filter(|value| *value > 0)
    };
    match (read("input"), read("context")) {
        (Some(input), Some(context)) => Some(input.min(context)),
        (Some(input), None) => Some(input),
        (None, Some(context)) => Some(context),
        (None, None) => None,
    }
}

/// Buffer tokens kept free for one known model window.
pub fn buffer_tokens(window: usize, spec: &str) -> usize {
    if window == 0 {
        return 0;
    }
    if !is_default_buffer(spec) {
        let trimmed = spec.trim();
        let explicit = if let Some(percent) = percent_buffer(trimmed) {
            Some(((window as f64) * percent / 100.0).round() as usize)
        } else {
            token_buffer(trimmed)
        };
        if let Some(tokens) = explicit.filter(|tokens| *tokens < window) {
            return tokens;
        }
    }
    let share = ((window as f64) * DEFAULT_BUFFER_SHARE).floor() as usize;
    let reserve = if window >= RESERVE_MIN_WINDOW {
        RESERVE_MIN
    } else {
        0
    };
    share.max(reserve)
}

/// Auto-compaction threshold for a known window: window minus its buffer.
pub fn threshold_for_window(window: usize, spec: &str) -> usize {
    window.saturating_sub(buffer_tokens(window, spec)).max(1)
}

/// Effective auto-compaction threshold, falling back to the session ceiling.
pub fn auto_threshold(context_window: Option<usize>, token_ceiling: usize, spec: &str) -> usize {
    match context_window.filter(|window| *window > 0) {
        Some(window) => threshold_for_window(window, spec),
        None => token_ceiling.max(1),
    }
}

/// Resolves the selected model's context window from settings and catalog data.
pub fn resolve_context_window(
    settings: &AiSettings,
    opencode_models: &[ModelOption],
) -> Option<i64> {
    if settings.model_source == "opencode" {
        let selected = settings.model.trim();
        return opencode_models
            .iter()
            .find(|model| {
                model.id == selected
                    || model.id.split_once('/').map(|(_, tail)| tail) == Some(selected)
            })
            .and_then(|model| model.context_window)
            .map(|window| window as i64);
    }
    if settings.active_profile_id.is_empty() {
        return None;
    }
    settings
        .profiles
        .iter()
        .find(|profile| profile.id == settings.active_profile_id)
        .and_then(|profile| profile.context_window)
        .filter(|window| *window > 0)
}

/// Resolves the context window for live server state without holding locks.
pub fn context_window_for_state(state: &crate::AppState, settings: &AiSettings) -> Option<i64> {
    let models = if settings.model_source == "opencode" {
        state.opencode.catalog_models()
    } else {
        Vec::new()
    };
    resolve_context_window(settings, &models)
}

/// True when a stored message can be part of compacted conversation history.
pub fn compactable_message(
    message: &AssistantMessage,
    focus_seq: i64,
    current_user_seq: i64,
) -> bool {
    message.seq > focus_seq
        && message.seq < current_user_seq
        && message.status == "complete"
        && !message.content.trim().is_empty()
        && !(message.role == "assistant"
            && fnscope_agent::looks_like_raw_tool_trace(&message.content))
}

/// Estimated prompt tokens for one archived ask, honoring an applied checkpoint.
pub fn estimate_prompt_tokens(
    session: &AssistantSession,
    messages: &[AssistantMessage],
    current_user_seq: i64,
    checkpoint: Option<&AssistantCompaction>,
    context: &str,
    question: &str,
) -> usize {
    let mut total = estimate_tokens(crate::assistant::system_prompt())
        + estimate_tokens(&session.culture_notes)
        + estimate_tokens(context)
        + estimate_tokens(question);
    if let Some(checkpoint) = checkpoint {
        total += estimate_tokens(&checkpoint.summary) + 8;
    }
    let through_seq = checkpoint.map(|row| row.through_seq).unwrap_or(0);
    for message in messages {
        if message.seq <= session.focus_seq
            || message.seq <= through_seq
            || message.seq == current_user_seq
            || message.content.trim().is_empty()
            || matches!(message.status.as_str(), "streaming" | "interrupted")
            || (message.role == "assistant"
                && fnscope_agent::looks_like_raw_tool_trace(&message.content))
        {
            continue;
        }
        total += estimate_tokens(&message.content);
    }
    total
}

/// True when at least one compactable older message is newer than `through_seq`.
pub fn has_new_compactable_messages(
    session: &AssistantSession,
    messages: &[AssistantMessage],
    current_user_seq: i64,
    through_seq: i64,
) -> bool {
    messages.iter().any(|message| {
        compactable_message(message, session.focus_seq, current_user_seq)
            && message.seq > through_seq
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_settings::{AiSource, ProviderProfile};
    use serde_json::json;

    fn settings_with_profile(context_window: Option<i64>) -> AiSettings {
        let profile = ProviderProfile {
            id: "prof_1".to_owned(),
            name: "Demo".to_owned(),
            base_url: "http://127.0.0.1:1/v1".to_owned(),
            api_key: None,
            model: "m".to_owned(),
            thinking: String::new(),
            models: vec!["m".to_owned()],
            context_window,
        };
        AiSettings {
            base_url: "http://127.0.0.1:1/v1".to_owned(),
            model: "m".to_owned(),
            thinking: String::new(),
            model_source: "provider".to_owned(),
            api_key: None,
            enrich_scans: false,
            token_ceiling: 200_000,
            compaction_mode: "deterministic".to_owned(),
            auto_compaction: true,
            compaction_buffer: "15%".to_owned(),
            compaction_keep_tokens: 15_000,
            agent_runtime: "auto".to_owned(),
            tool_mode: "mcp".to_owned(),
            profiles: vec![profile.view("prof_1")],
            active_profile_id: "prof_1".to_owned(),
            source: AiSource::Saved,
        }
    }

    #[test]
    fn buffer_and_threshold_follow_default_and_explicit_rules() {
        assert_eq!(buffer_tokens(200_000, "15%"), 30_000);
        assert_eq!(threshold_for_window(200_000, "15%"), 170_000);
        assert_eq!(buffer_tokens(128_000, ""), 19_200);
        assert_eq!(threshold_for_window(128_000, ""), 108_800);
        assert_eq!(buffer_tokens(32_000, "15%"), 16_000);
        assert_eq!(threshold_for_window(32_000, "15%"), 16_000);
        assert_eq!(buffer_tokens(16_000, "15%"), 2_400);
        assert_eq!(buffer_tokens(100_000, "20%"), 20_000);
        assert_eq!(threshold_for_window(100_000, "12.5%"), 87_500);
        assert_eq!(buffer_tokens(100_000, "20000"), 20_000);
        assert_eq!(threshold_for_window(100_000, "20000"), 80_000);
        // A token buffer at or above the window is ignored and default applies.
        assert_eq!(buffer_tokens(100_000, "250000"), 16_000);
        assert_eq!(threshold_for_window(100_000, "0"), 100_000);
    }

    #[test]
    fn threshold_falls_back_to_session_ceiling_without_a_window() {
        assert_eq!(auto_threshold(None, 50_000, "15%"), 50_000);
        assert_eq!(auto_threshold(Some(0), 16_000, "15%"), 16_000);
        assert_eq!(auto_threshold(Some(200_000), 50_000, "15%"), 170_000);
    }

    #[test]
    fn buffer_validation_and_normalization_accept_percent_and_tokens() {
        for valid in ["1%", "15%", "12.5%", "99%", "15000", "0"] {
            assert!(validate_compaction_buffer(valid).is_ok(), "{valid}");
        }
        for invalid in ["0%", "100%", "-5", "abc", "15 %", "1.5"] {
            assert!(validate_compaction_buffer(invalid).is_err(), "{invalid}");
        }
        assert_eq!(normalize_compaction_buffer(" 20% "), "20%");
        assert_eq!(normalize_compaction_buffer("bad"), "15%");
        assert_eq!(normalize_compaction_buffer(""), "15%");
        assert_eq!(normalize_compaction_keep_tokens(-5), 15_000);
        assert_eq!(normalize_compaction_keep_tokens(0), 0);
    }

    #[test]
    fn limit_context_and_input_parse_like_opencode() {
        assert_eq!(
            context_window_from_limit(&json!({"limit": {"context": 200000}})),
            Some(200_000)
        );
        assert_eq!(
            context_window_from_limit(&json!({"limit": {"input": 128000}})),
            Some(128_000)
        );
        assert_eq!(
            context_window_from_limit(&json!({"limit": {"context": 200000, "input": 150000}})),
            Some(150_000)
        );
        assert_eq!(
            context_window_from_limit(&json!({"limit": {"context": 100000, "input": 200000}})),
            Some(100_000)
        );
        assert_eq!(
            context_window_from_limit(&json!({"limit": {"context": 0}})),
            None
        );
        assert_eq!(context_window_from_limit(&json!({})), None);
    }

    #[test]
    fn context_window_resolves_from_opencode_catalog_or_profile() {
        let mut settings = settings_with_profile(Some(128_000));
        assert_eq!(resolve_context_window(&settings, &[]), Some(128_000));
        settings.model_source = "opencode".to_owned();
        settings.model = "opencode/demo".to_owned();
        assert_eq!(
            resolve_context_window(
                &settings,
                &[ModelOption {
                    id: "opencode/demo".to_owned(),
                    label: "Demo".to_owned(),
                    provider: "OpenCode".to_owned(),
                    source: "opencode".to_owned(),
                    free: true,
                    vision: false,
                    thinking: Vec::new(),
                    context_window: Some(200_000),
                }]
            ),
            Some(200_000)
        );
        settings.model = "opencode/missing".to_owned();
        assert_eq!(resolve_context_window(&settings, &[]), None);
    }
}

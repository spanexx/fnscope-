//! Text and summary formatting helpers shared by the OpenCode turn adapter.

use serde_json::Value;

/// Clips one text value to a character budget for trace/log detail fields.
pub(super) fn clip_text(text: &str, limit: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= limit {
        trimmed.to_owned()
    } else {
        format!(
            "{}…",
            trimmed
                .chars()
                .take(limit.saturating_sub(1))
                .collect::<String>()
        )
    }
}

/// Builds a short one-line thought summary from raw reasoning markdown.
pub(super) fn summarize_thought(text: &str) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .map(|line| {
            line.trim_matches(|character: char| {
                character.is_whitespace() || matches!(character, '#' | '*' | '-' | '>' | '`')
            })
        })
        .find(|line| !line.is_empty())
        .unwrap_or("Thinking");
    let collapsed = line.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= 160 {
        collapsed
    } else {
        let mut out: String = collapsed.chars().take(159).collect();
        out.push('…');
        out
    }
}

/// First non-empty string value among `keys` on a JSON object.
pub(super) fn first_string(value: &Value, keys: &[&str]) -> String {
    for key in keys {
        if let Some(text) = value.get(*key).and_then(Value::as_str) {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                return trimmed.to_owned();
            }
        }
    }
    String::new()
}

/// Clips one label segment without splitting a UTF-8 character.
pub(super) fn clip_label(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        text.to_owned()
    } else {
        format!(
            "{}…",
            text.chars()
                .take(limit.saturating_sub(1))
                .collect::<String>()
        )
    }
}

/// Extracts a readable failure message from an OpenCode tool error payload.
pub(super) fn tool_error_text(tool: &str, state: &Value) -> String {
    let raw = match state.get("error") {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    };
    if let Ok(parsed) = serde_json::from_str::<Value>(&raw) {
        if let Some(message) = parsed
            .pointer("/error/message")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|message| !message.is_empty())
        {
            return message.to_owned();
        }
        if let Some(summary) = parsed
            .get("summary")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|summary| !summary.is_empty())
        {
            return summary.to_owned();
        }
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        format!(
            "{} failed",
            crate::agent::opencode::canonical_tool_name(tool)
        )
    } else if trimmed.chars().count() <= 600 {
        trimmed.to_owned()
    } else {
        format!("{}…", trimmed.chars().take(599).collect::<String>())
    }
}

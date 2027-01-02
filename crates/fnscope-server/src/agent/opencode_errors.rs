//! Failures reported by OpenCode, its provider or sidecar, rendered for users.
//!
//! A provider failure arrives as a named error object rather than a thrown
//! exception, so this module extracts the human message and decides when an
//! apparently idle turn must be sealed as an error instead of a final answer.

use super::opencode_text::{clip_text, first_string};
use serde_json::Value;

/// Reads a numeric HTTP-style status from a named error payload.
fn status_code(value: &Value) -> Option<u16> {
    let raw = value
        .get("statusCode")
        .or_else(|| value.get("status"))
        .or_else(|| value.get("code"))?;
    raw.as_u64()
        .and_then(|code| u16::try_from(code).ok())
        .or_else(|| raw.as_str().and_then(|text| text.trim().parse().ok()))
}

/// Finds a provider message inside one error object, including JSON response bodies.
fn error_message(data: &Value, error: &Value) -> String {
    let direct = first_string(data, &["message", "error", "detail", "reason"]);
    if !direct.is_empty() {
        return direct;
    }
    if let Some(nested) = data.get("error").filter(|value| value.is_object()) {
        let text = first_string(nested, &["message", "detail", "reason"]);
        if !text.is_empty() {
            return text;
        }
    }
    let outer = first_string(error, &["message", "error", "detail", "reason"]);
    if !outer.is_empty() {
        return outer;
    }
    let body = data
        .get("responseBody")
        .or_else(|| data.get("body"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if body.is_empty() {
        return String::new();
    }
    if let Ok(parsed) = serde_json::from_str::<Value>(body) {
        let text = first_string(&parsed, &["message", "detail", "reason"]);
        if !text.is_empty() {
            return text;
        }
        if let Some(nested) = parsed.get("error") {
            let text = first_string(nested, &["message", "detail", "reason"]);
            if !text.is_empty() {
                return text;
            }
        }
    }
    clip_text(body, 400)
}

/// Picks a plain-English category for a provider error without hiding its message.
fn error_kind(name: &str, status: Option<u16>, lower_message: &str) -> &'static str {
    let lower_name = name.to_ascii_lowercase();
    if matches!(status, Some(401 | 403))
        || lower_name.contains("auth")
        || lower_message.contains("api key")
        || lower_message.contains("unauthorized")
        || lower_message.contains("authentication")
        || lower_message.contains("invalid key")
    {
        return "Authentication error";
    }
    if matches!(status, Some(402 | 429))
        || lower_message.contains("quota")
        || lower_message.contains("rate limit")
        || lower_message.contains("rate-limit")
        || lower_message.contains("too many requests")
        || lower_message.contains("insufficient")
        || lower_message.contains("credit")
        || lower_message.contains("billing")
        || lower_message.contains("usage limit")
    {
        return "Quota or rate limit error";
    }
    if lower_message.contains("context length")
        || lower_message.contains("maximum context")
        || lower_message.contains("context window")
        || lower_message.contains("too many tokens")
        || lower_message.contains("token limit exceeded")
    {
        return "Context length error";
    }
    if lower_name.contains("abort") {
        return "Request aborted";
    }
    if matches!(status, Some(500..=599)) {
        return "Provider server error";
    }
    if matches!(status, Some(400..=499))
        || lower_name.contains("api")
        || lower_name.contains("provider")
    {
        return "Provider error";
    }
    "OpenCode error"
}

/// Renders one OpenCode NamedError (APIError, ProviderAuthError, ...) as text.
pub(super) fn provider_error_message(error: &Value) -> Option<String> {
    match error {
        Value::String(text) => {
            let trimmed = text.trim();
            (!trimmed.is_empty()).then(|| clip_text(trimmed, 800))
        }
        Value::Object(_) => {
            let name = first_string(error, &["name", "type"]);
            let data = error
                .get("data")
                .filter(|value| value.is_object())
                .unwrap_or(error);
            let status = status_code(data).or_else(|| status_code(error));
            let message = error_message(data, error);
            if name.is_empty() && status.is_none() && message.is_empty() {
                return None;
            }
            let kind = error_kind(&name, status, &message.to_ascii_lowercase());
            let mut meta = Vec::new();
            if let Some(status) = status {
                meta.push(format!("HTTP {status}"));
            }
            if !name.is_empty() && !name.eq_ignore_ascii_case(kind) {
                meta.push(name.clone());
            }
            let mut rendered = kind.to_owned();
            if !meta.is_empty() {
                rendered.push_str(&format!(" ({})", meta.join(", ")));
            }
            if message.is_empty() {
                if !name.is_empty() {
                    rendered.push_str(&format!(": {name}"));
                } else {
                    rendered.push_str(" without a message");
                }
            } else {
                rendered.push_str(": ");
                rendered.push_str(&message);
            }
            Some(clip_text(&rendered, 800))
        }
        _ => None,
    }
}

/// Extracts the failure reason from one `session.error` SSE event.
pub(super) fn session_error_message(event: &Value) -> Option<String> {
    let props = event.get("properties").unwrap_or(&Value::Null);
    match props.get("error").or_else(|| event.get("error")) {
        Some(error) if !error.is_null() => {
            Some(provider_error_message(error).unwrap_or_else(|| {
                format!(
                    "OpenCode session error: {}",
                    clip_text(&error.to_string(), 400)
                )
            }))
        }
        Some(_) => Some("OpenCode reported a session error without details.".to_owned()),
        None => None,
    }
}

/// Extracts `info.error` attached to an assistant message snapshot.
pub(super) fn message_error_message(info: &Value) -> Option<String> {
    let error = info.get("error").filter(|value| !value.is_null())?;
    Some(provider_error_message(error).unwrap_or_else(|| {
        format!(
            "OpenCode message error: {}",
            clip_text(&error.to_string(), 400)
        )
    }))
}

/// True when a step-finish reason ends the assistant message rather than continuing tools.
pub(super) fn step_reason_is_terminal(reason: &str) -> bool {
    !matches!(reason, "tool-calls")
}

/// Maps an abnormal `step-finish` reason to a user-visible turn failure.
pub(super) fn step_finish_error(reason: &str, part: &Value) -> Option<String> {
    match reason {
        "stop" | "tool-calls" => None,
        "error" => {
            if let Some(error) = part.get("error").filter(|value| !value.is_null()) {
                if let Some(message) = provider_error_message(error) {
                    return Some(message);
                }
            }
            let raw = first_string(part, &["error", "message"]);
            Some(if raw.is_empty() {
                "OpenCode ended the step with an error.".to_owned()
            } else {
                clip_text(&raw, 600)
            })
        }
        "aborted" => Some("OpenCode aborted the step before it finished.".to_owned()),
        "length" => {
            Some("OpenCode stopped the response at the token limit (truncated output).".to_owned())
        }
        "content-filter" => {
            Some("OpenCode stopped the response due to a content filter.".to_owned())
        }
        "unknown" => Some("OpenCode ended the step for an unknown reason.".to_owned()),
        other => Some(format!(
            "OpenCode ended the step with unexpected reason `{other}`."
        )),
    }
}

/// Failure text for an idle turn that produced no assistant prose.
pub(super) fn empty_idle_error(end_reason: &str) -> String {
    format!(
        "OpenCode finished without producing an answer ({end_reason}). \
         The provider may have rejected the request, hit a quota or rate limit, or returned an empty response."
    )
}

/// Failure text for a sidecar that exited mid-turn, carrying a bounded log tail.
pub(super) fn sidecar_exited_error(tail: &str) -> String {
    let mut message = "OpenCode sidecar exited before the turn finished.".to_owned();
    let tail = tail.trim();
    if !tail.is_empty() {
        message.push_str(" Sidecar log tail: ");
        message.push_str(&clip_text(tail, 1200));
    }
    message
}

/// Failure text for a bounded turn timeout, carrying a bounded log tail.
pub(super) fn timeout_error(tail: &str) -> String {
    let mut message = "OpenCode turn timed out before the session became idle.".to_owned();
    let tail = tail.trim();
    if !tail.is_empty() {
        message.push_str(" Sidecar log tail: ");
        message.push_str(&clip_text(tail, 1200));
    }
    message
}

/// Resolves the sealed outcome, never turning an error or empty run into `final`.
pub(super) fn resolve_turn_outcome(
    end_reason: &'static str,
    partial_answer: &str,
    observed_answer: &str,
    error: Option<&str>,
) -> (&'static str, String, Option<String>) {
    if end_reason == "cancelled" {
        return ("cancelled", partial_answer.to_owned(), None);
    }
    if let Some(message) = error.map(str::trim).filter(|message| !message.is_empty()) {
        return ("error", message.to_owned(), Some(message.to_owned()));
    }
    if observed_answer.trim().is_empty() {
        let message = empty_idle_error(end_reason);
        return ("error", message.clone(), Some(message));
    }
    ("final", observed_answer.to_owned(), None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn provider_quota_error_keeps_message_and_status() {
        let error = json!({
            "name": "APIError",
            "data": {
                "message": "You exceeded your current quota, please check your plan and billing details.",
                "statusCode": 429,
                "isRetryable": false
            }
        });
        let rendered = provider_error_message(&error).expect("message");
        assert!(rendered.contains("Quota or rate limit error"), "{rendered}");
        assert!(rendered.contains("HTTP 429"), "{rendered}");
        assert!(
            rendered.contains("exceeded your current quota"),
            "{rendered}"
        );
    }

    #[test]
    fn provider_auth_and_context_errors_are_classified() {
        let auth = provider_error_message(&json!({
            "name": "ProviderAuthError",
            "data": { "message": "Invalid API key", "statusCode": 401 }
        }))
        .expect("auth");
        assert!(auth.contains("Authentication error"), "{auth}");
        let context = provider_error_message(&json!({
            "name": "APIError",
            "data": { "message": "This model's maximum context length is 128000 tokens", "statusCode": 400 }
        }))
        .expect("context");
        assert!(context.contains("Context length error"), "{context}");
        assert!(context.contains("maximum context length"), "{context}");
    }

    #[test]
    fn session_error_event_and_message_info_parse_named_errors() {
        let event = json!({
            "type": "session.error",
            "properties": {
                "sessionID": "ses_test",
                "error": {
                    "name": "APIError",
                    "data": { "message": "Rate limit exceeded", "statusCode": 429 }
                }
            }
        });
        let message = session_error_message(&event).expect("session error");
        assert!(message.contains("Rate limit exceeded"), "{message}");
        let info = json!({ "error": { "name": "APIError", "data": { "message": "quota exhausted", "statusCode": 402 } } });
        let message = message_error_message(&info).expect("info error");
        assert!(message.contains("quota exhausted"), "{message}");
        assert!(message_error_message(&json!({ "error": null })).is_none());
    }

    #[test]
    fn step_finish_reasons_map_to_errors_and_terminal_states() {
        assert!(step_finish_error("stop", &json!({})).is_none());
        assert!(step_finish_error("tool-calls", &json!({})).is_none());
        for reason in ["error", "aborted", "length", "unknown"] {
            assert!(step_finish_error(reason, &json!({})).is_some(), "{reason}");
            assert!(step_reason_is_terminal(reason), "{reason}");
        }
        assert!(!step_reason_is_terminal("tool-calls"));
        let detail = step_finish_error(
            "error",
            &json!({ "error": { "name": "APIError", "data": { "message": "overloaded", "statusCode": 529 } } }),
        )
        .expect("step error");
        assert!(detail.contains("overloaded"), "{detail}");
    }

    #[test]
    fn outcome_resolution_never_marks_error_or_empty_as_final() {
        let (reason, answer, error) =
            resolve_turn_outcome("session_idle", "partial", "", Some("Quota exceeded"));
        assert_eq!(reason, "error");
        assert_eq!(answer, "Quota exceeded");
        assert_eq!(error.as_deref(), Some("Quota exceeded"));

        let (reason, answer, error) = resolve_turn_outcome("session_idle", "", "", None);
        assert_eq!(reason, "error");
        assert!(answer.contains("without producing an answer"), "{answer}");
        assert_eq!(error.as_deref(), Some(answer.as_str()));

        let (reason, answer, error) = resolve_turn_outcome("session_idle", "", "Done.", None);
        assert_eq!(reason, "final");
        assert_eq!(answer, "Done.");
        assert!(error.is_none());

        let (reason, answer, error) =
            resolve_turn_outcome("cancelled", "Partial answer.", "ignored", Some("ignored"));
        assert_eq!(reason, "cancelled");
        assert_eq!(answer, "Partial answer.");
        assert!(error.is_none());
    }

    #[test]
    fn sidecar_and_timeout_errors_append_bounded_log_tails() {
        let exited = sidecar_exited_error("panic at line 1\nprocess exited");
        assert!(exited.contains("sidecar exited"), "{exited}");
        assert!(exited.contains("panic at line 1"), "{exited}");
        let timeout = timeout_error("");
        assert!(timeout.contains("timed out"), "{timeout}");
        assert!(!timeout.contains("Sidecar log tail"));
    }
}

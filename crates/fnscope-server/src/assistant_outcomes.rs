//! Maps an engine turn result onto the assistant response without hiding failures.

use crate::agent::run::AgentTurnResult;

/// Response fields derived from one engine turn outcome.
pub(crate) struct EngineOutcome {
    /// True only for a final turn with real answer text.
    pub(crate) ok: bool,
    /// Answer prose for a successful turn; absent for failures.
    pub(crate) answer: Option<String>,
    /// User-facing failure reason for a non-final or empty turn.
    pub(crate) error: Option<String>,
    /// Sealed turn reason when it was not a normal final answer.
    pub(crate) reason: Option<String>,
    /// Persisted assistant status, promoted to `failed` for error outcomes.
    pub(crate) assistant_status: Option<String>,
}

/// Builds response fields, turning error/empty/non-final results into `ok:false`.
pub(crate) fn engine_outcome(result: &AgentTurnResult) -> EngineOutcome {
    let ok = result.reason == "final" && !result.answer.trim().is_empty();
    if ok {
        return EngineOutcome {
            ok: true,
            answer: Some(result.answer.clone()),
            error: None,
            reason: None,
            assistant_status: Some(result.status.clone()),
        };
    }
    let reason = if result.reason == "final" {
        "error"
    } else {
        result.reason
    };
    let assistant_status = if result.status == "complete" || result.reason == "final" {
        "failed".to_owned()
    } else {
        result.status.clone()
    };
    EngineOutcome {
        ok: false,
        answer: None,
        error: Some(turn_failure_message(reason, &result.answer)),
        reason: Some(reason.to_owned()),
        assistant_status: Some(assistant_status),
    }
}

/// Human message for a non-final engine outcome.
pub(crate) fn turn_failure_message(reason: &str, answer: &str) -> String {
    let trimmed = answer.trim();
    if reason == "error" && !trimmed.is_empty() {
        return trimmed.to_owned();
    }
    match reason {
        "error" => "The assistant turn failed without an error message.".to_owned(),
        "cancelled" => "Turn cancelled.".to_owned(),
        "step_limit" => "Turn stopped at the step limit.".to_owned(),
        "permission_denied" => "Turn stopped: permission denied.".to_owned(),
        other if !trimmed.is_empty() => {
            format!("Turn ended without a final answer ({other}): {trimmed}")
        }
        other => format!("Turn ended without a final answer ({other})."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(reason: &'static str, answer: &str, status: &str) -> AgentTurnResult {
        AgentTurnResult {
            scope_id: "s1".to_owned(),
            answer: answer.to_owned(),
            status: status.to_owned(),
            reason,
            wrote: false,
            model: None,
            usage: None,
            duration_ms: 1,
        }
    }

    #[test]
    fn final_answer_keeps_ok_true_and_unchanged_reason() {
        let outcome = engine_outcome(&result("final", "Done.", "complete"));
        assert!(outcome.ok);
        assert_eq!(outcome.answer.as_deref(), Some("Done."));
        assert!(outcome.error.is_none());
        assert!(outcome.reason.is_none());
        assert_eq!(outcome.assistant_status.as_deref(), Some("complete"));
    }

    #[test]
    fn error_empty_and_cancelled_outcomes_are_not_ok() {
        let quota = engine_outcome(&result(
            "error",
            "Quota or rate limit error (HTTP 429): exceeded your quota",
            "failed",
        ));
        assert!(!quota.ok);
        assert!(quota.answer.is_none());
        assert_eq!(quota.reason.as_deref(), Some("error"));
        assert!(quota
            .error
            .as_deref()
            .is_some_and(|message| message.contains("exceeded your quota")));
        assert_eq!(quota.assistant_status.as_deref(), Some("failed"));

        let empty = engine_outcome(&result("final", "  ", "complete"));
        assert!(!empty.ok);
        assert_eq!(empty.reason.as_deref(), Some("error"));
        assert_eq!(empty.assistant_status.as_deref(), Some("failed"));
        assert!(empty.error.is_some());

        let cancelled = engine_outcome(&result("cancelled", "partial", "interrupted"));
        assert!(!cancelled.ok);
        assert_eq!(cancelled.reason.as_deref(), Some("cancelled"));
        assert_eq!(cancelled.error.as_deref(), Some("Turn cancelled."));
        assert_eq!(cancelled.assistant_status.as_deref(), Some("interrupted"));
    }
}

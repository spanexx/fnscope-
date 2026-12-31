//! Controller sealing helpers kept separate so the turn loop stays compact.

use super::*;

/// True when a final reply contains raw tool-call trace lines such as
/// `instrument: todo_write` instead of a native tool call or plain answer.
pub fn looks_like_raw_tool_trace(text: &str) -> bool {
    text.lines().any(|line| {
        let trimmed = line.trim_start();
        let rest = trimmed
            .strip_prefix("instrument:")
            .or_else(|| trimmed.strip_prefix("Instrument:"));
        let Some(rest) = rest else {
            return false;
        };
        let name = rest
            .trim_start()
            .split(|c: char| c.is_whitespace() || matches!(c, '{' | '(' | '['))
            .next()
            .unwrap_or("");
        !name.is_empty()
            && (name.contains('.') || name.contains('_'))
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ':'))
    })
}

pub(super) fn finish<S: EventSink>(sink: &mut S, outcome: ControllerOutcome) -> ControllerOutcome {
    sink.emit(AgentEvent::ScopeSealed {
        reason: outcome.reason.as_str().to_owned(),
    });
    outcome
}

/// Seals the turn as cancelled with any prose already produced, without a late FinalReply.
pub(super) fn cancelled(
    transcript: Vec<TranscriptMessage>,
    steps: usize,
    partial: String,
) -> ControllerOutcome {
    ControllerOutcome {
        answer: partial,
        reason: SealingReason::Cancelled,
        steps,
        transcript,
    }
}

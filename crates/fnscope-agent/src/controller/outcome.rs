//! Controller sealing helpers kept separate so the turn loop stays compact.

use super::*;

/// Maximum continuation nudges before a text-only reply with open tasks seals.
pub(super) const MAX_PENDING_TASK_NUDGES: u32 = 2;

/// Maximum continuation nudges for a final reply that only announces intent.
pub(super) const MAX_ANNOUNCED_INTENT_NUDGES: u32 = 1;

/// Empty provider replies retried before the turn seals an error.
pub(super) const MAX_EMPTY_REPLY_RETRIES: u32 = 3;

/// Raw tool-syntax final replies retried before the turn seals an error.
pub(super) const MAX_RAW_TOOL_TRACE_RETRIES: u32 = 2;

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

/// Seals a step-limit ending with any prose already produced, without a late retry.
pub(super) fn seal_step_limit<S: EventSink>(
    sink: &mut S,
    transcript: Vec<TranscriptMessage>,
    last_text: String,
    steps: usize,
) -> ControllerOutcome {
    let answer = last_text;
    if !answer.trim().is_empty() {
        sink.emit(AgentEvent::FinalReply {
            content: answer.clone(),
        });
    }
    finish(
        sink,
        ControllerOutcome {
            answer,
            reason: SealingReason::StepLimit,
            steps,
            transcript,
        },
    )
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

/// Seals an exhausted empty/failed final reply as an honest engine error.
///
/// Never reuses prose from an earlier tool step as the final answer; emits an
/// `ActionFailed` for the engine and persists an explicit error message.
pub(super) fn seal_final_error<S: EventSink>(
    sink: &mut S,
    transcript: Vec<TranscriptMessage>,
    steps: usize,
    reason: &str,
) -> ControllerOutcome {
    let reason = reason.trim();
    let reason = if reason.is_empty() {
        "The assistant returned no final answer."
    } else {
        reason
    };
    sink.emit(AgentEvent::ActionFailed {
        call_id: "engine".to_owned(),
        error: reason.to_owned(),
        retryable: false,
    });
    finish(
        sink,
        ControllerOutcome {
            answer: format!(
                "The assistant could not produce a final answer after retrying. {reason}"
            ),
            reason: SealingReason::Error,
            steps,
            transcript,
        },
    )
}

/// Titles of the tasks that are not completed yet, in list order.
fn open_task_titles(tasks: &[TaskItem]) -> Vec<String> {
    tasks
        .iter()
        .filter(|task| task.status != "completed")
        .map(|task| task.title.clone())
        .collect()
}

/// Asks the model to keep working when it tried to finish with open tasks.
///
/// Returns true when the turn must continue instead of sealing. The nudge is
/// bounded so a model that insists on finishing cannot loop forever, and it
/// never rewrites the model's answer: the final text stays exactly what the
/// model said once the nudges are spent.
pub(super) fn nudge_open_tasks<S: EventSink>(
    sink: &mut S,
    transcript: &mut Vec<TranscriptMessage>,
    tasks: &[TaskItem],
    nudges: &mut u32,
    text: &str,
) -> bool {
    if *nudges >= MAX_PENDING_TASK_NUDGES {
        return false;
    }
    let pending = open_task_titles(tasks);
    if pending.is_empty() {
        return false;
    }
    *nudges += 1;
    sink.emit(AgentEvent::ThoughtSummary {
        summary: format!(
            "Still unfinished: {}. Finish them or update the task list.",
            pending.join(", ")
        ),
    });
    if !text.trim().is_empty() {
        transcript.push(TranscriptMessage::assistant(text));
    }
    transcript.push(TranscriptMessage::system(format!(
        "You still have {} incomplete task(s): {}. Do not finish yet: complete them, or update todo_write so it matches reality, then reply.",
        pending.len(),
        pending.join(", ")
    )));
    true
}

/// True when a text-only reply opens by announcing a future action.
///
/// Conservative on purpose: only a leading promise phrase counts so ordinary
/// final answers and summaries never get nudged.
pub(super) fn announces_future_action(text: &str) -> bool {
    let normalized = text
        .trim_start()
        .replace('\u{2019}', "'")
        .to_ascii_lowercase();
    const PREFIXES: &[&str] = &[
        "i'll ",
        "i will ",
        "i'm going to ",
        "i am going to ",
        "let me ",
        "next, i'll ",
        "next i'll ",
        "next, let me ",
        "next let me ",
        "now i'll ",
        "now let me ",
        "first, i'll ",
        "first i'll ",
        "first, let me ",
        "first let me ",
    ];
    const NON_ACTION_STARTS: &[&str] = &[
        "know ",
        "note ",
        "mention ",
        "summarize ",
        "clarify ",
        "keep that in mind",
    ];
    PREFIXES.iter().any(|prefix| {
        let Some(rest) = normalized.strip_prefix(prefix) else {
            return false;
        };
        !NON_ACTION_STARTS
            .iter()
            .any(|start| rest.starts_with(start))
    })
}

/// Nudges once when a final reply promises future work without a tool call.
pub(super) fn nudge_announced_intent<S: EventSink>(
    sink: &mut S,
    transcript: &mut Vec<TranscriptMessage>,
    nudges: &mut u32,
    text: &str,
) -> bool {
    if *nudges >= MAX_ANNOUNCED_INTENT_NUDGES || !announces_future_action(text) {
        return false;
    }
    *nudges += 1;
    sink.emit(AgentEvent::ThoughtSummary {
        summary: "The assistant announced an action without calling a tool; asking it to continue."
            .to_owned(),
    });
    transcript.push(TranscriptMessage::assistant(text));
    transcript.push(TranscriptMessage::system(
        "Your previous message announced an upcoming action but did not call a tool. Take that action now with a native tool call, or give the user a complete final answer.",
    ));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intent_detector_only_matches_leading_promises() {
        for text in [
            "I'll re-establish the workspace state and try again.",
            "  let me inspect the schema",
            "I’m going to run the tests now.",
            "Next, let me check the draft.",
        ] {
            assert!(announces_future_action(text), "{text}");
        }
        for text in [
            "Done.",
            "The file has three lines.",
            "I'll note that the build passed: 42 tests green.",
            "Let me know if you want more.",
        ] {
            assert!(!announces_future_action(text), "{text}");
        }
    }
}

//! Pure step-limit policy: report shape, decisions, classifier parser and caps.
//!
//! This is the black-box contract shared by the controller and the server's
//! "underground watcher". The controller only asks a [`StepLimitGuard`] for a
//! decision at a soft chunk boundary. One responsibility lives here: turning a
//! bounded progress report into a deterministic, fail-closed decision.
//!
//! Loopholes this module explicitly guards against:
//! - Infinite auto loop / token burn: auto continuation stops after
//!   [`DEFAULT_AUTO_CONTINUE_CAP`] chunks and a hard total step cap of
//!   [`DEFAULT_HARD_STEP_CAP`] always seals the turn.
//! - Biased or incorrect classifier: the classifier is advisory only; caps,
//!   cancellation, loop and no-progress vetoes override every YES.
//! - Judge failure/hang: malformed, empty, timed-out or failed replies fail
//!   closed to `AskUser`, never to silent continuation.
//! - Same-backend usage pollution: the server is expected to run the classifier
//!   through an isolated backend clone (see `AssistantBackend::classifier_backend`);
//!   the controller's own `AgentModel` usage/reasoning is untouched here.
//! - Stale UI / restart: paused decisions are events with scope/turn identifiers;
//!   an absent waiter answers 404/409 instead of pretending to resume.
//! - Concurrent turns/scopes: waiter keys include project, session, scope and
//!   turn; the registry only signals one exact pending waiter.
//! - Cancel while waiting: the waiter is cancel-aware and the controller checks
//!   the token again after waking, sealing `Cancelled` instead of continuing.
//! - User never clicks Continue: waiting is bounded (server default 10 minutes);
//!   timeout disarms the waiter and seals `StepLimit`.
//! - Deterministic loop/repeat/no-progress: duplicate, alternating or repeated
//!   failed tool signatures veto automatic continuation and ask the user.

use super::guard::{alternating, trailing_repeat};
use super::CancelToken;
use crate::events::TaskItem;

/// Default soft chunk: one review boundary after this many model steps.
pub const DEFAULT_SOFT_CHUNK: usize = 24;
/// Default automatic-continue budget before the user must confirm.
pub const DEFAULT_AUTO_CONTINUE_CAP: usize = 3;
/// Hard total step cap across every chunk; never overridden by classifier/user.
pub const DEFAULT_HARD_STEP_CAP: usize = 192;
/// Recent tool signatures included in one progress report.
const RECENT_SIGNATURES: usize = 8;
/// Longest signature excerpt sent to the classifier.
const SIGNATURE_EXCERPT_CHARS: usize = 160;
/// Longest assistant text excerpt sent to the classifier.
const TEXT_EXCERPT_CHARS: usize = 400;

/// Bounded progress snapshot handed to a guard at a soft step boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepLimitReport {
    /// Model steps completed before this boundary.
    pub step: usize,
    /// Size of one soft chunk in model steps.
    pub soft_limit: usize,
    /// Automatic continuations already granted this turn.
    pub auto_continues_used: usize,
    /// Automatic continuations allowed before asking the user.
    pub auto_continue_cap: usize,
    /// Absolute model-step ceiling for this turn.
    pub hard_step_cap: usize,
    /// Total tool calls observed so far.
    pub tool_calls: usize,
    /// Newest-last recent tool signatures, already clipped for ELI5 prompts.
    pub recent_tools: Vec<String>,
    /// Length of the trailing identical signature streak.
    pub duplicate_calls: usize,
    /// True when the recent tail alternates A,B,A,B.
    pub alternating_calls: bool,
    /// Consecutive trailing tool calls without an `ok` outcome.
    pub consecutive_failures: usize,
    /// Titles of tasks that are not completed yet.
    pub open_tasks: Vec<String>,
    /// Short excerpt of the last assistant prose, if any.
    pub last_text_excerpt: String,
    /// Wall time spent in the turn so far, when known.
    pub elapsed_ms: Option<u64>,
    /// True when the shared cancel token was already set.
    pub cancelled: bool,
}

/// What the watcher decided at a soft step boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StepLimitDecision {
    /// Automatically extend the current turn by one more soft chunk.
    Continue { reason: String },
    /// Pause and show a Continue button; wait for the user's explicit click.
    AskUser { reason: String },
    /// Stop the turn as `StepLimit`; no further chunk is granted.
    Stop { reason: String },
}

/// Synchronous guard invoked by the controller at soft boundaries.
pub trait StepLimitGuard {
    /// Reviews the bounded report and returns Continue, AskUser or Stop.
    fn judge(&mut self, report: &StepLimitReport) -> StepLimitDecision;

    /// Blocks until the user continues (`true`) or the wait is cancelled,
    /// timed out or closed (`false`). Must be cancel-aware.
    fn wait_for_user(
        &mut self,
        scope_id: &str,
        turn_id: Option<&str>,
        cancel: &CancelToken,
    ) -> bool;
}

/// Clips an excerpt without splitting a UTF-8 scalar.
fn clip(text: &str, limit: usize) -> String {
    let cleaned = text.replace(['\r', '\n'], " ");
    let trimmed = cleaned.trim();
    if trimmed.chars().count() <= limit {
        return trimmed.to_owned();
    }
    trimmed
        .chars()
        .take(limit.saturating_sub(1))
        .collect::<String>()
        + "\u{2026}"
}

/// Extracts the outcome label from a `tool|args|outcome` signature.
fn outcome_of(signature: &str) -> &str {
    signature
        .rsplit_once('|')
        .map(|(_, outcome)| outcome)
        .unwrap_or("")
}

/// Builds the report from controller state without mutating the loop.
#[allow(clippy::too_many_arguments)]
pub fn build_report(
    step: usize,
    soft_limit: usize,
    auto_continues_used: usize,
    signatures: &[String],
    tasks: &[TaskItem],
    last_text: &str,
    elapsed_ms: Option<u64>,
    cancelled: bool,
    alternating_threshold: usize,
) -> StepLimitReport {
    let recent_start = signatures.len().saturating_sub(RECENT_SIGNATURES);
    let recent_tools = signatures[recent_start..]
        .iter()
        .map(|signature| clip(signature, SIGNATURE_EXCERPT_CHARS))
        .collect();
    let consecutive_failures = signatures
        .iter()
        .rev()
        .take_while(|signature| outcome_of(signature) != "ok")
        .count();
    StepLimitReport {
        step,
        soft_limit,
        auto_continues_used,
        auto_continue_cap: DEFAULT_AUTO_CONTINUE_CAP,
        hard_step_cap: DEFAULT_HARD_STEP_CAP.max(soft_limit),
        tool_calls: signatures.len(),
        recent_tools,
        duplicate_calls: trailing_repeat(signatures),
        alternating_calls: alternating(signatures, alternating_threshold),
        consecutive_failures,
        open_tasks: tasks
            .iter()
            .filter(|task| task.status != "completed")
            .map(|task| task.title.clone())
            .collect(),
        last_text_excerpt: clip(last_text, TEXT_EXCERPT_CHARS),
        elapsed_ms,
        cancelled,
    }
}

/// Returns true when deterministic signals say a classifier cannot be trusted
/// to keep going without the user's explicit consent.
pub fn has_loop_or_stall_signal(report: &StepLimitReport) -> bool {
    report.duplicate_calls >= 2 || report.alternating_calls || report.consecutive_failures >= 4
}

/// Deterministic veto, evaluated before and after any classifier reply.
///
/// Order matters: cancellation and the hard cap stop the turn outright; loop or
/// stall signals ask the user; the auto-continue budget also asks the user.
pub fn deterministic_veto(report: &StepLimitReport) -> Option<StepLimitDecision> {
    if report.cancelled {
        return Some(StepLimitDecision::Stop {
            reason: "The turn was cancelled; automatic continuation is not allowed.".to_owned(),
        });
    }
    if report.step >= report.hard_step_cap {
        return Some(StepLimitDecision::Stop {
            reason: format!(
                "Hard step cap reached ({} steps); automatic continuation is disabled.",
                report.hard_step_cap
            ),
        });
    }
    if report.duplicate_calls >= 2 {
        return Some(StepLimitDecision::AskUser {
            reason:
                "The same tool call repeated with the same outcome; confirm whether to keep going."
                    .to_owned(),
        });
    }
    if report.alternating_calls {
        return Some(StepLimitDecision::AskUser {
            reason: "The agent is alternating between the same tool calls; confirm whether to keep going."
                .to_owned(),
        });
    }
    if report.consecutive_failures >= 4 {
        return Some(StepLimitDecision::AskUser {
            reason: "Recent tool calls are repeatedly failing; confirm whether to keep going."
                .to_owned(),
        });
    }
    if report.auto_continues_used >= report.auto_continue_cap {
        return Some(StepLimitDecision::AskUser {
            reason: format!(
                "Automatic continuation budget reached ({}/{}); confirm whether to continue.",
                report.auto_continues_used, report.auto_continue_cap
            ),
        });
    }
    None
}

/// Applies every deterministic guardrail to a proposed decision.
///
/// A classifier or fake guard can never override cancel, hard cap, loop/stall
/// vetoes or the automatic-continue budget.
pub fn enforce_decision(
    report: &StepLimitReport,
    decision: StepLimitDecision,
) -> StepLimitDecision {
    if let Some(veto) = deterministic_veto(report) {
        return veto;
    }
    match decision {
        StepLimitDecision::Continue { .. }
            if report.auto_continues_used >= report.auto_continue_cap =>
        {
            StepLimitDecision::AskUser {
                reason: format!(
                    "Automatic continuation budget reached ({}/{}); confirm whether to continue.",
                    report.auto_continues_used, report.auto_continue_cap
                ),
            }
        }
        other => other,
    }
}

/// Parses one classifier reply strictly as YES/NO or a JSON boolean.
///
/// Accepted forms:
/// - `YES` / `NO`, optionally followed by `REASON: ...` on the next line.
/// - `YES: reason` / `NO: reason` on one line.
/// - JSON `true` / `false`.
///
/// Anything empty, ambiguous or malformed fails closed to `AskUser`.
pub fn parse_classifier_reply(text: &str) -> StepLimitDecision {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return StepLimitDecision::AskUser {
            reason: "The progress check returned an empty reply; confirm whether to continue."
                .to_owned(),
        };
    }
    if let Ok(serde_json::Value::Bool(flag)) = serde_json::from_str::<serde_json::Value>(trimmed) {
        return boolean_decision(flag, "");
    }
    let mut lines = trimmed.lines();
    let first = lines.next().unwrap_or("").trim();
    let upper = first.to_ascii_uppercase();
    let (flag, inline_reason) = if upper == "YES" {
        (Some(true), "")
    } else if upper == "NO" {
        (Some(false), "")
    } else if let Some(rest) = first
        .strip_prefix("YES:")
        .or_else(|| first.strip_prefix("yes:"))
    {
        (Some(true), rest.trim())
    } else if let Some(rest) = first
        .strip_prefix("NO:")
        .or_else(|| first.strip_prefix("no:"))
    {
        (Some(false), rest.trim())
    } else {
        (None, "")
    };
    let Some(flag) = flag else {
        return StepLimitDecision::AskUser {
            reason: format!(
                "The progress check reply was not strict YES/NO: {}",
                clip(first, 120)
            ),
        };
    };
    let mut reason = inline_reason.to_owned();
    if reason.is_empty() {
        for line in lines {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let without_prefix = line
                .strip_prefix("REASON:")
                .or_else(|| line.strip_prefix("reason:"))
                .or_else(|| line.strip_prefix("Reason:"))
                .unwrap_or(line)
                .trim();
            if !without_prefix.is_empty() {
                reason = without_prefix.to_owned();
            }
            break;
        }
    }
    boolean_decision(flag, &reason)
}

/// Converts a parsed boolean plus optional reason into a decision.
fn boolean_decision(flag: bool, reason: &str) -> StepLimitDecision {
    let reason = clip(reason, 200);
    if flag {
        StepLimitDecision::Continue {
            reason: if reason.is_empty() {
                "Progress check approved continuing.".to_owned()
            } else {
                reason
            },
        }
    } else {
        StepLimitDecision::AskUser {
            reason: if reason.is_empty() {
                "Progress check did not approve automatic continuation; confirm whether to continue."
                    .to_owned()
            } else {
                reason
            },
        }
    }
}

/// Short stable label for a decision, used in events and traces.
pub fn decision_label(decision: &StepLimitDecision) -> &'static str {
    match decision {
        StepLimitDecision::Continue { .. } => "continue",
        StepLimitDecision::AskUser { .. } => "ask_user",
        StepLimitDecision::Stop { .. } => "stop",
    }
}

/// Reason text for a decision.
pub fn decision_reason(decision: &StepLimitDecision) -> &str {
    match decision {
        StepLimitDecision::Continue { reason }
        | StepLimitDecision::AskUser { reason }
        | StepLimitDecision::Stop { reason } => reason,
    }
}

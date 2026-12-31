//! Controller boundary handler for the step-limit watcher.
//!
//! Keeps the main turn loop compact: emits review/continued/paused events,
//! asks the guard, enforces policy again and waits for the user when needed.
//! The caller still owns transcript/answer sealing and cancellation checks.

use super::{
    enforce_decision, AgentEvent, CancelToken, EventSink, StepLimitDecision, StepLimitGuard,
    StepLimitReport,
};

/// What the loop should do after one soft boundary review.
pub(super) enum BoundaryAction {
    /// A chunk was granted (automatically or by the user): run the next step.
    Extended,
    /// The turn must seal as `StepLimit` (timeout, hard cap or stop decision).
    Seal,
}

/// Reviews one soft boundary and mutates the chunk/auto budgets when extended.
pub(super) fn review_boundary<S: EventSink>(
    sink: &mut S,
    guard: &mut dyn StepLimitGuard,
    synthetic_report: &StepLimitReport,
    scope_id: &str,
    soft_limit: usize,
    chunk_limit: &mut usize,
    auto_continues: &mut usize,
    cancel: &CancelToken,
) -> BoundaryAction {
    let steps_used = synthetic_report.step;
    let hard_limit = synthetic_report.hard_step_cap;
    let auto_cap = synthetic_report.auto_continue_cap;
    sink.emit(AgentEvent::StepLimitReached {
        step: steps_used,
        limit: *chunk_limit,
        soft_chunk: soft_limit,
        decision: "review".to_owned(),
        reason: "Checking progress at the step limit.".to_owned(),
        auto_continues: *auto_continues,
        auto_cap,
        hard_limit,
    });
    let decision = enforce_decision(synthetic_report, guard.judge(synthetic_report));
    let extend = |chunk_limit: &mut usize| {
        *chunk_limit = chunk_limit.saturating_add(soft_limit);
    };
    match decision {
        StepLimitDecision::Continue { reason } => {
            *auto_continues += 1;
            extend(chunk_limit);
            sink.emit(AgentEvent::StepLimitContinued {
                step: steps_used,
                limit: *chunk_limit,
                soft_chunk: soft_limit,
                decision: "auto".to_owned(),
                reason,
                automatic: true,
                auto_continues: *auto_continues,
                auto_cap,
                hard_limit,
            });
            BoundaryAction::Extended
        }
        StepLimitDecision::AskUser { reason } => {
            sink.emit(AgentEvent::StepLimitPaused {
                scope_id: scope_id.to_owned(),
                step: steps_used,
                limit: *chunk_limit,
                soft_chunk: soft_limit,
                decision: "ask_user".to_owned(),
                reason,
                auto_continues: *auto_continues,
                auto_cap,
                hard_limit,
            });
            let resumed = guard.wait_for_user(scope_id, None, cancel);
            if cancel.is_cancelled() || !resumed {
                return BoundaryAction::Seal;
            }
            extend(chunk_limit);
            sink.emit(AgentEvent::StepLimitContinued {
                step: steps_used,
                limit: *chunk_limit,
                soft_chunk: soft_limit,
                decision: "user".to_owned(),
                reason: "User continued after the step-limit pause.".to_owned(),
                automatic: false,
                auto_continues: *auto_continues,
                auto_cap,
                hard_limit,
            });
            BoundaryAction::Extended
        }
        StepLimitDecision::Stop { reason } => {
            sink.emit(AgentEvent::StepLimitPaused {
                scope_id: scope_id.to_owned(),
                step: steps_used,
                limit: *chunk_limit,
                soft_chunk: soft_limit,
                decision: "stop".to_owned(),
                reason,
                auto_continues: *auto_continues,
                auto_cap,
                hard_limit,
            });
            BoundaryAction::Seal
        }
    }
}

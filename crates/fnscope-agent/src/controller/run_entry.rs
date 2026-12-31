//! Public controller entry points: legacy bounded run and watcher-aware run.

use super::{run_loop, AgentModel, ControllerConfig, ControllerOutcome, EventSink, StepLimitGuard};
use crate::diagnostics::Diagnostics;
use crate::permission::PermissionGate;
use crate::tools::ToolRegistry;

/// Runs one bounded controller turn without a step-limit watcher.
pub fn run<M: AgentModel, S: EventSink>(
    scope_id: &str,
    assistant_seq: i64,
    mode: &str,
    question: &str,
    model: &mut M,
    registry: &ToolRegistry,
    gate: &mut dyn PermissionGate,
    sink: &mut S,
    diagnostics: &mut dyn Diagnostics,
    config: &ControllerConfig,
) -> ControllerOutcome {
    run_loop(
        scope_id,
        assistant_seq,
        mode,
        question,
        model,
        registry,
        gate,
        sink,
        diagnostics,
        config,
        None,
    )
}

/// Runs one controller turn with an optional watcher at soft step boundaries.
#[allow(clippy::too_many_arguments)]
pub fn run_with_guard<M: AgentModel, S: EventSink>(
    scope_id: &str,
    assistant_seq: i64,
    mode: &str,
    question: &str,
    model: &mut M,
    registry: &ToolRegistry,
    gate: &mut dyn PermissionGate,
    sink: &mut S,
    diagnostics: &mut dyn Diagnostics,
    config: &ControllerConfig,
    guard: Option<&mut dyn StepLimitGuard>,
) -> ControllerOutcome {
    run_loop(
        scope_id,
        assistant_seq,
        mode,
        question,
        model,
        registry,
        gate,
        sink,
        diagnostics,
        config,
        guard,
    )
}

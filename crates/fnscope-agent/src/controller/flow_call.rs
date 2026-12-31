//! Runs the special `flow.run` control tool through the normal tool gate.
//!
//! Kept in its own module so the turn loop stays focused on step boundaries
//! and the flow control tool keeps one validation/permission path.

use super::*;

/// Runs `flow.run` through the same validation, permission gate and nested
/// dispatcher as every other tool step.
pub(super) fn execute_flow_call<S: EventSink>(
    scope_id: &str,
    call: &ToolCall,
    registry: &ToolRegistry,
    gate: &mut dyn PermissionGate,
    sink: &mut S,
    args_preview_chars: usize,
) -> ToolObservation {
    let started = Instant::now();
    let parsed = match serde_json::from_value::<FlowRunArgs>(call.args.clone()) {
        Ok(parsed) => parsed,
        Err(error) => {
            return ToolObservation::failed(call, "validation", format!("{}: {error}", call.name))
        }
    };
    let authorized = {
        let mut observer = FlowControllerObserver {
            sink,
            args_preview_chars,
        };
        let mut dispatcher =
            ToolDispatcher::new(registry, gate, &mut observer).with_scope(scope_id);
        dispatcher.authorize_custom(call)
    };
    if let Err(observation) = authorized {
        return observation;
    }
    sink.emit(AgentEvent::ActionStarted {
        call_id: call.id.clone(),
        label: describe_action(call),
    });
    let outcome = {
        let mut observer = FlowControllerObserver {
            sink,
            args_preview_chars,
        };
        let mut execute_step = |step_call: &ToolCall| -> ToolObservation {
            let mut dispatcher =
                ToolDispatcher::new(registry, gate, &mut observer).with_scope(scope_id);
            dispatcher.dispatch(step_call)
        };
        run_flow(&parsed, &call.id, &mut execute_step)
    };
    ToolObservation::from_result_in_scope(
        call,
        outcome.result,
        started.elapsed(),
        crate::tool::ToolOrigin::Backend,
        scope_id,
    )
}

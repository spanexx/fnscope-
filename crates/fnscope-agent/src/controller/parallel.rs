//! Concurrent execution for independent read-only tool calls in one model step.

use super::*;
use crate::events::args_preview;
use crate::permission::Effect;
use crate::tool::{ToolObservation, ToolOrigin};
use crate::tools::ToolSpec;
use guard::call_signature;
use std::time::Instant;

/// Read-only tools that never mutate workspace, session or permission state.
pub(super) fn is_safe_name(name: &str) -> bool {
    matches!(
        name,
        "workspace.read_file"
            | "workspace.list_dir"
            | "workspace.search_file"
            | "workspace.searchFunctions"
            | "workspace.getFunction"
            | "blueprint.listSchemas"
            | "blueprint.listDrafts"
            | "blueprint.getDraft"
            | "blueprint.getSchema"
            | "agent.inspect"
            | "wait.list"
    )
}

/// True when every call in the batch can run concurrently without prompts.
pub(super) fn can_run_parallel(
    calls: &[ToolCall],
    registry: &ToolRegistry,
    advertised: &[ToolSpec],
    gate: &dyn PermissionGate,
) -> bool {
    calls.len() > 1
        && calls.iter().all(|call| {
            is_safe_name(&call.name)
                && registry.contains(&call.name)
                && registry.is_executable(&call.name)
                && advertised.iter().any(|spec| spec.name == call.name)
                && matches!(gate.check(call), Effect::Allow)
        })
}

/// Runs one read-only batch concurrently and emits observations in call order.
pub(super) fn run_batch<S: EventSink>(
    registry: &ToolRegistry,
    calls: Vec<ToolCall>,
    scope_id: &str,
    sink: &mut S,
    transcript: &mut Vec<TranscriptMessage>,
    signatures: &mut Vec<String>,
    args_preview_chars: usize,
) {
    for call in &calls {
        sink.emit(AgentEvent::ActionProposed {
            call_id: call.id.clone(),
            tool: call.name.clone(),
            args_preview: args_preview(&call.args, args_preview_chars),
            args: Some(call.args.clone()),
            risk: "unknown".to_owned(),
            reason: None,
        });
    }
    let observations: Vec<ToolObservation> = std::thread::scope(|scope| {
        let handles: Vec<_> = calls
            .iter()
            .map(|call| {
                scope.spawn(move || {
                    let started = Instant::now();
                    let result = registry.execute(call);
                    let source = registry.origin(&call.name).unwrap_or(ToolOrigin::Backend);
                    ToolObservation::from_result_in_scope(
                        call,
                        result,
                        started.elapsed(),
                        source,
                        scope_id,
                    )
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().expect("parallel tool worker panicked"))
            .collect()
    });
    for (call, observation) in calls.into_iter().zip(observations) {
        if observation.ok {
            sink.emit(AgentEvent::Observation {
                call_id: call.id.clone(),
                ok: true,
                summary: observation.summary.clone(),
                simulated: observation.simulated,
                duration_ms: Some(observation.duration_ms),
                child_scope_id: observation
                    .data
                    .get("childScopeId")
                    .and_then(|value| value.as_str())
                    .map(str::to_owned),
                output: (!observation.data.is_null()).then(|| observation.data.to_string()),
            });
        } else {
            sink.emit(AgentEvent::ActionFailed {
                call_id: call.id.clone(),
                error: observation.summary.clone(),
                retryable: true,
            });
        }
        transcript.push(TranscriptMessage::tool_for_with_content(
            &call,
            observation.transcript(),
            observation.content.clone(),
        ));
        let label = if observation.ok { "ok" } else { "error" };
        signatures.push(call_signature(&call, label));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parallel_allowlist_excludes_writes_and_shell() {
        assert!(is_safe_name("workspace.read_file"));
        assert!(is_safe_name("workspace.search_file"));
        assert!(is_safe_name("agent.inspect"));
        assert!(!is_safe_name("workspace.write_file"));
        assert!(!is_safe_name("terminal.run"));
        assert!(!is_safe_name("code.run"));
    }
}

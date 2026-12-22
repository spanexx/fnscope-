//! Bounded ReAct controller.
//!
//! This file owns only the loop orchestration. Contracts, discovery, tasks,
//! labels and the loop guard live in sibling modules, one job each.

mod contract;
mod discovery;
mod guard;
mod labels;
mod parallel;
mod tasks;
mod ui_actions;

#[cfg(test)]
mod tests;

pub use contract::{
    AgentModel, CancelToken, ControllerConfig, ControllerOutcome, EventSink, ModelReply,
    SealingReason, TranscriptMessage, WorkspaceFlush,
};
pub use labels::describe_action;
pub(crate) use tasks::parse_tasks;

use crate::diagnostics::Diagnostics;
use crate::events::{args_preview, AgentEvent, TaskItem};
use crate::flow::{run_flow, FlowRunArgs, FLOW_TOOL_NAME};
use crate::permission::PermissionGate;
use crate::tool::{DispatchObserver, ToolDispatcher, ToolObservation};
use crate::tools::{ToolCall, ToolRegistry, ToolSpec};
use discovery::{core_tools, discover_schemas, discovery_summary, partition_discovered};
use guard::{alternating, call_signature, trailing_repeat};
use labels::{
    describe_permission, invalidated_paths, is_workspace_mutation, permission_resources,
    thought_summary,
};
use parallel::{can_run_concurrently, execute_read_only};
use serde_json::{json, Value};
use std::time::Instant;
use tasks::with_tasks;
use ui_actions::{normalize_ui_call, validate_ui_call};

/// Bridges dispatcher lifecycle hooks into the existing agent event stream.
struct ControllerObserver<'a, S: EventSink> {
    sink: &'a mut S,
    args_preview_chars: usize,
}

impl<S: EventSink> DispatchObserver for ControllerObserver<'_, S> {
    fn permission_asked(&mut self, call: &ToolCall) {
        self.sink.emit(AgentEvent::PermissionAsked {
            call_id: call.id.clone(),
            action: call.name.clone(),
            resources: permission_resources(call),
            preview: describe_permission(call, self.args_preview_chars.max(400)),
        });
    }

    fn permission_replied(&mut self, call: &ToolCall, reply: &str, feedback: Option<&str>) {
        self.sink.emit(AgentEvent::PermissionReplied {
            call_id: call.id.clone(),
            reply: reply.to_owned(),
            feedback: feedback.map(str::to_owned),
        });
    }

    fn action_started(&mut self, call: &ToolCall) {
        self.sink.emit(AgentEvent::ActionStarted {
            call_id: call.id.clone(),
            label: describe_action(call),
        });
    }
}

/// Observer for nested flow steps: permission prompts stay visible, while the
/// flow's own trace row is the single readable record of each step.
struct FlowControllerObserver<'a, S: EventSink> {
    sink: &'a mut S,
    args_preview_chars: usize,
}

impl<S: EventSink> DispatchObserver for FlowControllerObserver<'_, S> {
    fn permission_asked(&mut self, call: &ToolCall) {
        self.sink.emit(AgentEvent::PermissionAsked {
            call_id: call.id.clone(),
            action: call.name.clone(),
            resources: permission_resources(call),
            preview: describe_permission(call, self.args_preview_chars.max(400)),
        });
    }

    fn permission_replied(&mut self, call: &ToolCall, reply: &str, feedback: Option<&str>) {
        self.sink.emit(AgentEvent::PermissionReplied {
            call_id: call.id.clone(),
            reply: reply.to_owned(),
            feedback: feedback.map(str::to_owned),
        });
    }

    fn action_started(&mut self, _call: &ToolCall) {}
}

/// Runs the special `flow.run` control tool through the same validation,
/// permission gate and nested dispatcher as every other tool step.
fn execute_flow_call<S: EventSink>(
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
    sink.emit(AgentEvent::ScopeOpened {
        scope_id: scope_id.to_owned(),
        assistant_seq,
        mode: mode.to_owned(),
        title: "Execution Scope".to_owned(),
    });
    model.set_mode(mode);
    let mut transcript = vec![TranscriptMessage::user(question)];
    let mut signatures: Vec<String> = Vec::new();
    let mut last_text = String::new();
    let mut advertised = core_tools(registry);
    // A session's checklist survives the previous scope; the server hydrates it
    // from the latest TasksUpdated event before the first model call.
    let mut tasks: Vec<TaskItem> = config.initial_tasks.clone();
    let mut tasks_complete_nudged = false;
    let mut empty_reply_retries = 0u32;
    let mut pending_task_nudges = 0u32;

    for step in 1..=config.max_steps.max(1) {
        // A cancel between steps must stop before another model call is paid for.
        if config.cancel.is_cancelled() {
            flush_workspace(config, "tool");
            return finish(sink, cancelled(transcript, step - 1));
        }
        sink.emit(AgentEvent::StepStarted {
            step,
            max_steps: config.max_steps,
        });
        sink.emit(AgentEvent::ThoughtStarted { step });
        let thought_started = Instant::now();
        let prompt_transcript = with_tasks(&transcript, &tasks);
        let mut streamed_thought = String::new();
        let (reply, model_error) = {
            let mut on_delta = |text: &str| {
                if !text.is_empty() {
                    streamed_thought.push_str(text);
                    sink.emit_live(AgentEvent::ThoughtDelta {
                        step,
                        text: text.to_owned(),
                    });
                }
            };
            match model.complete_streaming(
                &prompt_transcript,
                &registry.specs(),
                &advertised,
                &mut on_delta,
            ) {
                Ok(reply) => (Some(reply), None),
                Err(error) => (None, Some(error)),
            }
        };
        let reply = match (reply, model_error) {
            (Some(reply), _) => reply,
            (None, Some(error)) => {
                // An empty provider reply is transient far more often than fatal;
                // retry it a bounded number of times. A length cutoff is different:
                // the provider stopped at the output ceiling, so the same prompt
                // would truncate again and the retry only burns tokens.
                let truncated = error.contains("finish_reason: length");
                if empty_reply_retries < MAX_EMPTY_REPLY_RETRIES
                    && error.contains("empty answer")
                    && !truncated
                {
                    empty_reply_retries += 1;
                    eprintln!(
                        "assistant empty reply retry: attempt={} step={} error={}",
                        empty_reply_retries, step, error
                    );
                    // Close this step's thought before the retry opens the next
                    // one, so the UI never keeps an orphaned spinner.
                    sink.emit(AgentEvent::ThoughtCompleted {
                        step,
                        duration_ms: thought_started.elapsed().as_millis() as u64,
                        summary: "The provider returned an empty reply; retrying once.".to_owned(),
                        full_text: Some(streamed_thought.clone()),
                    });
                    transcript.push(TranscriptMessage::system(
                        "The provider returned an empty reply. Answer the question or call a tool; never return an empty message.",
                    ));
                    continue;
                }
                if truncated {
                    eprintln!(
                        "assistant empty reply not retried: step={} error={}",
                        step, error
                    );
                }
                sink.emit(AgentEvent::ThoughtCompleted {
                    step,
                    duration_ms: thought_started.elapsed().as_millis() as u64,
                    summary: error.clone(),
                    full_text: Some(error.clone()),
                });
                sink.emit(AgentEvent::ActionFailed {
                    call_id: format!("model-step-{step}"),
                    error: error.clone(),
                    retryable: !truncated,
                });
                eprintln!("assistant model step failed: step={} error={}", step, error);
                return finish(
                    sink,
                    ControllerOutcome {
                        answer: format!("The assistant could not continue: {error}"),
                        reason: SealingReason::Error,
                        steps: step,
                        transcript,
                    },
                );
            }
            (None, None) => {
                return finish(
                    sink,
                    ControllerOutcome {
                        answer: "The assistant returned no reply.".to_owned(),
                        reason: SealingReason::Error,
                        steps: step,
                        transcript,
                    },
                )
            }
        };
        let reasoning = model.last_reasoning();
        let (text, calls) = match reply {
            ModelReply::Final(text) => {
                let summary = thought_summary(reasoning.as_deref(), &text);
                let full_text =
                    complete_thought(reasoning.as_deref(), &streamed_thought, &text, &summary);
                sink.emit(AgentEvent::ThoughtCompleted {
                    step,
                    duration_ms: thought_started.elapsed().as_millis() as u64,
                    summary,
                    full_text: Some(full_text),
                });
                if nudge_open_tasks(
                    sink,
                    &mut transcript,
                    &tasks,
                    &mut pending_task_nudges,
                    &text,
                ) {
                    continue;
                }
                sink.emit(AgentEvent::FinalReply {
                    content: text.clone(),
                });
                return finish(
                    sink,
                    ControllerOutcome {
                        answer: text,
                        reason: SealingReason::Final,
                        steps: step,
                        transcript,
                    },
                );
            }
            ModelReply::ToolCalls { text, calls } => (text, calls),
        };
        let summary = thought_summary(reasoning.as_deref(), &text);
        let full_text = complete_thought(reasoning.as_deref(), &streamed_thought, &text, &summary);
        sink.emit(AgentEvent::ThoughtCompleted {
            step,
            duration_ms: thought_started.elapsed().as_millis() as u64,
            summary,
            full_text: Some(full_text),
        });
        if !text.trim().is_empty() {
            // The model said something before continuing with tools; surface it
            // in the thread instead of hiding it inside the trace.
            sink.emit(AgentEvent::InterimMessage {
                step,
                content: text.clone(),
            });
        }
        last_text = text.clone();
        if calls.is_empty()
            && nudge_open_tasks(
                sink,
                &mut transcript,
                &tasks,
                &mut pending_task_nudges,
                &text,
            )
        {
            continue;
        }
        // One assistant message per tool-call step, even with empty prose:
        // native replay needs the call ids before their tool results.
        transcript.push(TranscriptMessage::assistant_with_calls(
            text.clone(),
            calls.clone(),
        ));
        if calls.is_empty() {
            sink.emit(AgentEvent::FinalReply {
                content: text.clone(),
            });
            return finish(
                sink,
                ControllerOutcome {
                    answer: text,
                    reason: SealingReason::Final,
                    steps: step,
                    transcript,
                },
            );
        }

        let mut index = 0;
        while index < calls.len() {
            // Cancellation between calls stops the batch without proposing more work.
            if config.cancel.is_cancelled() {
                flush_workspace(config, "tool");
                return finish(sink, cancelled(transcript, step));
            }
            let mut call = calls[index].clone();
            // A read after a write must see the fresh graph: flush the batch's
            // deferred scan before dispatching a non-mutating call. Mutations
            // keep batching so one step costs one scan.
            if !is_workspace_mutation(&call.name) {
                flush_workspace(config, "tool");
            }
            // Consecutive independent reads may share this step; any other call
            // is a barrier that keeps the provider's order and the serial path.
            let run_len = parallel_run_len(
                &calls,
                index,
                registry,
                gate,
                &advertised,
                &signatures,
                config,
            );
            if run_len >= 2 {
                if config.cancel.is_cancelled() {
                    flush_workspace(config, "tool");
                    return finish(sink, cancelled(transcript, step));
                }
                let run_calls: Vec<ToolCall> = calls[index..index + run_len].to_vec();
                // Propose/start rows stay on the main thread in provider order;
                // workers never touch the sink.
                for call in &run_calls {
                    sink.emit(AgentEvent::ActionProposed {
                        call_id: call.id.clone(),
                        tool: call.name.clone(),
                        args_preview: args_preview(&call.args, config.args_preview_chars),
                        args: Some(call.args.clone()),
                        risk: "unknown".to_owned(),
                        reason: None,
                    });
                    sink.emit(AgentEvent::ActionStarted {
                        call_id: call.id.clone(),
                        label: describe_action(call),
                    });
                }
                let observations = execute_read_only(registry, &run_calls, scope_id);
                // Observations replay in provider order even when handlers
                // finish out of order, so scope rows stay deterministic.
                for (call, observation) in run_calls.iter().zip(observations) {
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
                            output: (!observation.data.is_null())
                                .then(|| observation.data.to_string()),
                        });
                    } else {
                        let retryable = observation
                            .error
                            .as_ref()
                            .map(|error| error.kind != "permission")
                            .unwrap_or(true);
                        sink.emit(AgentEvent::ActionFailed {
                            call_id: call.id.clone(),
                            error: observation.summary.clone(),
                            retryable,
                        });
                    }
                    transcript.push(TranscriptMessage::tool_for_with_content(
                        call,
                        observation.transcript(),
                        observation.content.clone(),
                    ));
                    let outcome_label = if observation.ok { "ok" } else { "error" };
                    signatures.push(call_signature(call, outcome_label));
                }
                index += run_len;
                // A cancel during the segment still emits every started call's
                // row, then seals before the rest of the batch is launched.
                if config.cancel.is_cancelled() {
                    flush_workspace(config, "tool");
                    return finish(sink, cancelled(transcript, step));
                }
                continue;
            }
            // Browser-owned actions are validated here so a bad view or block id
            // becomes a repairable failure instead of a post-seal UI error.
            if call.name.starts_with("ui.") {
                normalize_ui_call(&mut call);
                if let Err(error) = validate_ui_call(&call) {
                    let message = format!("{}: {error}", call.name);
                    sink.emit(AgentEvent::ActionFailed {
                        call_id: call.id.clone(),
                        error: message.clone(),
                        retryable: true,
                    });
                    signatures.push(call_signature(&call, "invalid"));
                    transcript.push(TranscriptMessage::tool_for(&call, message));
                    index += 1;
                    continue;
                }
            }
            sink.emit(AgentEvent::ActionProposed {
                call_id: call.id.clone(),
                tool: call.name.clone(),
                args_preview: args_preview(&call.args, config.args_preview_chars),
                args: Some(call.args.clone()),
                risk: "unknown".to_owned(),
                reason: None,
            });
            if call.name == "todo_write" && !registry.is_executable(&call.name) {
                let action_started = Instant::now();
                match parse_tasks(&call.args) {
                    Ok(updated) => {
                        tasks = updated;
                        let done = tasks
                            .iter()
                            .filter(|task| task.status == "completed")
                            .count();
                        let summary = format!("Tasks  {done}/{}", tasks.len());
                        sink.emit(AgentEvent::ActionStarted {
                            call_id: call.id.clone(),
                            label: summary.clone(),
                        });
                        sink.emit(AgentEvent::TasksUpdated {
                            tasks: tasks.clone(),
                        });
                        let output = json!({ "tasks": tasks }).to_string();
                        sink.emit(AgentEvent::Observation {
                            call_id: call.id.clone(),
                            ok: true,
                            summary: summary.clone(),
                            simulated: false,
                            duration_ms: Some(action_started.elapsed().as_millis() as u64),
                            child_scope_id: None,
                            output: Some(output.clone()),
                        });
                        transcript.push(TranscriptMessage::tool_for(
                            &call,
                            format!("todo_write: ok -> {summary} | data={output}"),
                        ));
                        if !tasks_complete_nudged
                            && !tasks.is_empty()
                            && tasks.iter().all(|task| task.status == "completed")
                        {
                            tasks_complete_nudged = true;
                            transcript.push(TranscriptMessage::system(
                                "All tasks are complete. Reply with the final answer now; do not call more tools.",
                            ));
                        }
                        signatures.push(call_signature(&call, "ok"));
                    }
                    Err(error) => {
                        sink.emit(AgentEvent::ActionStarted {
                            call_id: call.id.clone(),
                            label: "Tasks  invalid".to_owned(),
                        });
                        sink.emit(AgentEvent::ActionFailed {
                            call_id: call.id.clone(),
                            error: error.clone(),
                            retryable: true,
                        });
                        transcript.push(TranscriptMessage::tool_for(
                            &call,
                            format!("todo_write: {error}"),
                        ));
                        signatures.push(call_signature(&call, "invalid"));
                    }
                }
                index += 1;
                continue;
            }
            if call.name == "tools.discover" && !registry.is_executable(&call.name) {
                sink.emit(AgentEvent::ActionStarted {
                    call_id: call.id.clone(),
                    label: "Loading tool schemas...".to_owned(),
                });
                let discover_started = Instant::now();
                let (found, already_loaded, missing) =
                    discover_schemas(registry, &call.args, &mut advertised);
                let summary = discovery_summary(found.len(), &already_loaded);
                let output = json!({
                    "tools": found,
                    "alreadyLoaded": already_loaded,
                    "missing": missing,
                })
                .to_string();
                sink.emit(AgentEvent::Observation {
                    call_id: call.id.clone(),
                    ok: true,
                    summary: summary.clone(),
                    simulated: false,
                    duration_ms: Some(discover_started.elapsed().as_millis() as u64),
                    child_scope_id: None,
                    output: Some(output.clone()),
                });
                transcript.push(TranscriptMessage::tool_for(
                    &call,
                    format!("tools.discover: ok -> {summary} | data={output}"),
                ));
                signatures.push(call_signature(&call, "ok"));
                index += 1;
                continue;
            }
            if registry.contains(&call.name)
                && registry.is_executable(&call.name)
                && !advertised.iter().any(|spec| spec.name == call.name)
            {
                let message = format!(
                    "{} is not loaded in this turn; call tools.discover with that name first",
                    call.name
                );
                sink.emit(AgentEvent::ActionFailed {
                    call_id: call.id.clone(),
                    error: message.clone(),
                    retryable: true,
                });
                transcript.push(TranscriptMessage::tool_for(&call, message));
                signatures.push(call_signature(&call, "not-loaded"));
                index += 1;
                continue;
            }
            let repeat = trailing_repeat(&signatures) + 1 >= config.repeat_threshold;
            let repeated = repeat || alternating(&signatures, config.alternating_threshold);
            let mut observation = if repeated {
                ToolObservation::failed(
                    &call,
                    "duplicate",
                    "Duplicate tool call with identical arguments; inspect current state or change approach.",
                )
            } else if call.name == FLOW_TOOL_NAME && !registry.is_executable(&call.name) {
                execute_flow_call(
                    scope_id,
                    &call,
                    registry,
                    gate,
                    sink,
                    config.args_preview_chars,
                )
            } else {
                let mut observer = ControllerObserver {
                    sink,
                    args_preview_chars: config.args_preview_chars,
                };
                let mut dispatcher =
                    ToolDispatcher::new(registry, gate, &mut observer).with_scope(scope_id);
                dispatcher.dispatch(&call)
            };
            if observation.ok {
                if call.name == "todo_write" {
                    if let Ok(updated) =
                        serde_json::from_value::<Vec<TaskItem>>(observation.data["tasks"].clone())
                    {
                        tasks = updated;
                        sink.emit(AgentEvent::TasksUpdated {
                            tasks: tasks.clone(),
                        });
                    }
                }
                if call.name == "tools.discover" {
                    if let Some(entries) = observation
                        .data
                        .get("tools")
                        .and_then(Value::as_array)
                        .cloned()
                    {
                        // Visibility is a turn filter over the one registry, not a
                        // second execution catalog: only schemas not advertised
                        // yet are echoed back and appended.
                        let (fresh, already_loaded) = partition_discovered(&entries, &advertised);
                        for entry in &fresh {
                            if let Some(name) = entry.get("name").and_then(Value::as_str) {
                                if let Some(spec) = registry.spec(name) {
                                    advertised.push(spec.clone());
                                }
                            }
                        }
                        let missing = observation
                            .data
                            .get("missing")
                            .cloned()
                            .unwrap_or_else(|| json!([]));
                        observation.summary = discovery_summary(fresh.len(), &already_loaded);
                        observation.data = json!({
                            "tools": fresh,
                            "alreadyLoaded": already_loaded,
                            "missing": missing,
                        });
                    }
                }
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
                if is_workspace_mutation(&call.name) {
                    let paths = invalidated_paths(&call, &observation.data);
                    sink.emit(AgentEvent::WorkspaceInvalidated { paths });
                }
                if call.name == FLOW_TOOL_NAME {
                    // A flow that ran a mutating nested tool must refresh the UI graph too.
                    let mut mutated = false;
                    let mut paths = Vec::new();
                    if let Some(steps) = observation.data.get("steps").and_then(Value::as_array) {
                        for step in steps {
                            let tool = step.get("tool").and_then(Value::as_str).unwrap_or_default();
                            if !is_workspace_mutation(tool) {
                                continue;
                            }
                            mutated = true;
                            if let Some(path) =
                                step.pointer("/resolvedInputs/path").and_then(Value::as_str)
                            {
                                paths.push(path.to_owned());
                            }
                        }
                    }
                    if mutated {
                        sink.emit(AgentEvent::WorkspaceInvalidated { paths });
                    }
                }
                if matches!(
                    call.name.as_str(),
                    "workspace.setFocus" | "workspace.clearFocus"
                ) {
                    let field = |key: &str| {
                        observation
                            .data
                            .get(key)
                            .and_then(|value| value.as_str())
                            .unwrap_or("")
                            .to_owned()
                    };
                    sink.emit(AgentEvent::FocusChanged {
                        target_kind: field("kind"),
                        id: field("id"),
                        name: field("name"),
                        file: observation
                            .data
                            .get("file")
                            .and_then(|value| value.as_str())
                            .map(str::to_owned),
                        scope_id: scope_id.to_owned(),
                    });
                }
                if call.name == "todo_write" {
                    if !tasks_complete_nudged
                        && !tasks.is_empty()
                        && tasks.iter().all(|task| task.status == "completed")
                    {
                        tasks_complete_nudged = true;
                        transcript.push(TranscriptMessage::system(
                            "All tasks are complete. Reply with the final answer now; do not call more tools.",
                        ));
                    }
                }
                if crate::diagnostics::is_mutation(&call.name) {
                    if let Some(report) = diagnostics.after_mutation(&call, &observation.data) {
                        sink.emit(AgentEvent::Diagnostics {
                            command: report.command.clone(),
                            ok: report.ok,
                            errors: report.errors.clone(),
                            checked: report.checked.clone(),
                        });
                        if !report.ok {
                            let mut message = format!("{} reported errors", report.command);
                            for line in &report.errors {
                                message.push('\n');
                                message.push_str(line);
                            }
                            // A diagnostic is follow-up system context, not a
                            // second tool result for the same call id.
                            transcript.push(TranscriptMessage::system(format!(
                                "Tool {} diagnostic: {message}",
                                call.name
                            )));
                        }
                    }
                }
            } else if repeated {
                // A duplicate does not reach a handler; it still produces one
                // synthetic failed observation the model and scope can see.
                sink.emit(AgentEvent::Observation {
                    call_id: call.id.clone(),
                    ok: false,
                    summary: observation.summary.clone(),
                    simulated: false,
                    duration_ms: Some(observation.duration_ms),
                    child_scope_id: None,
                    output: None,
                });
            } else if call.name == FLOW_TOOL_NAME {
                // A failed flow still keeps its full per-step trace in the session log.
                sink.emit(AgentEvent::Observation {
                    call_id: call.id.clone(),
                    ok: false,
                    summary: observation.summary.clone(),
                    simulated: observation.simulated,
                    duration_ms: Some(observation.duration_ms),
                    child_scope_id: None,
                    output: (!observation.data.is_null()).then(|| observation.data.to_string()),
                });
            } else {
                let retryable = observation
                    .error
                    .as_ref()
                    .map(|error| error.kind != "permission")
                    .unwrap_or(true);
                sink.emit(AgentEvent::ActionFailed {
                    call_id: call.id.clone(),
                    error: observation.summary.clone(),
                    retryable,
                });
            }
            transcript.push(TranscriptMessage::tool_for_with_content(
                &call,
                observation.transcript(),
                observation.content.clone(),
            ));
            // Keep a repeated call's trailing signature stable so the guard does
            // not reset after injecting its synthetic observation.
            let outcome_label = if repeat {
                signatures
                    .last()
                    .and_then(|signature| signature.rsplit_once('|'))
                    .map(|(_, outcome)| outcome.to_owned())
                    .unwrap_or_else(|| "duplicate".to_owned())
            } else if repeated {
                "duplicate".to_owned()
            } else if observation.ok {
                "ok".to_owned()
            } else {
                "error".to_owned()
            };
            signatures.push(call_signature(&call, &outcome_label));
            index += 1;
        }
        // The batch is done: one scan covers every mutation it made, and the
        // next model step reads a fresh graph.
        flush_workspace(config, "tool");
    }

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
            steps: config.max_steps,
            transcript,
        },
    )
}

/// Maximum continuation nudges before a text-only reply with open tasks seals.
const MAX_PENDING_TASK_NUDGES: u32 = 2;

/// Empty provider replies retried before the turn seals an error.
const MAX_EMPTY_REPLY_RETRIES: u32 = 3;

/// Flushes deferred workspace work when something is dirty.
///
/// A no-op without a gate keeps plain controller turns (tests, external
/// harnesses) free of workspace knowledge.
fn flush_workspace(config: &ControllerConfig, source: &str) {
    if let Some(flush) = config.workspace_flush.as_deref() {
        if flush.is_dirty() {
            flush.flush(source);
        }
    }
}

/// Length of the concurrent run starting at `start`, or 1 when the call must
/// stay on the serial path.
///
/// Only maximal runs of independent read-only calls qualify: a call that needs
/// a prompt, a mutation, an unknown handler or a guard verdict is a barrier.
fn parallel_run_len(
    calls: &[ToolCall],
    start: usize,
    registry: &ToolRegistry,
    gate: &dyn PermissionGate,
    advertised: &[ToolSpec],
    signatures: &[String],
    config: &ControllerConfig,
) -> usize {
    let mut pending: Vec<String> = Vec::new();
    for call in &calls[start..] {
        if !advertised.iter().any(|spec| spec.name == call.name) {
            break;
        }
        if !can_run_concurrently(call, registry, gate) {
            break;
        }
        let key = signature_key(call);
        // The guard decides on outcomes we do not know before execution, so a
        // key that could repeat or alternate stays serial and keeps its verdict.
        if pending.contains(&key) || recent_signature_key(signatures, &key, config) {
            break;
        }
        pending.push(key);
    }
    if pending.len() >= 2 {
        pending.len()
    } else {
        1
    }
}

/// `(tool, normalized args)` part of a loop-guard signature, without the outcome.
fn signature_key(call: &ToolCall) -> String {
    let signature = call_signature(call, "ok");
    signature
        .rsplit_once('|')
        .map(|(key, _)| key.to_owned())
        .unwrap_or(signature)
}

/// Conservative repeat/alternation pre-check over the recent guard window.
fn recent_signature_key(signatures: &[String], key: &str, config: &ControllerConfig) -> bool {
    let window = config
        .repeat_threshold
        .max(config.alternating_threshold)
        .saturating_sub(1);
    signatures.iter().rev().take(window).any(|signature| {
        signature
            .rsplit_once('|')
            .map(|(prefix, _)| prefix)
            .unwrap_or(signature.as_str())
            == key
    })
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
fn nudge_open_tasks<S: EventSink>(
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

/// Picks the complete reasoning for one step without collapsing whitespace.
///
/// Provider reasoning wins when present; otherwise the streamed fragments are
/// kept verbatim so a non-streaming or prose-only reply still persists its full text.
fn complete_thought(reasoning: Option<&str>, streamed: &str, text: &str, fallback: &str) -> String {
    reasoning
        .filter(|value| !value.trim().is_empty())
        .map(str::to_owned)
        .or_else(|| (!streamed.trim().is_empty()).then(|| streamed.to_owned()))
        .or_else(|| (!text.trim().is_empty()).then(|| text.to_owned()))
        .unwrap_or_else(|| fallback.to_owned())
}

fn finish<S: EventSink>(sink: &mut S, outcome: ControllerOutcome) -> ControllerOutcome {
    sink.emit(AgentEvent::ScopeSealed {
        reason: outcome.reason.as_str().to_owned(),
    });
    outcome
}

/// Seals the turn as cancelled without inventing a final answer.
fn cancelled(transcript: Vec<TranscriptMessage>, steps: usize) -> ControllerOutcome {
    ControllerOutcome {
        answer: String::new(),
        reason: SealingReason::Cancelled,
        steps,
        transcript,
    }
}

#[cfg(test)]
mod workspace_flush_tests {
    use super::*;
    use crate::diagnostics::NoDiagnostics;
    use crate::permission::AllowAll;
    use crate::tools::{Tool, ToolResult, ToolSpec};
    use serde_json::json;
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    #[derive(Default, Debug)]
    struct CountingFlush {
        dirty: AtomicBool,
        flushes: AtomicUsize,
        sources: Mutex<Vec<String>>,
    }

    impl CountingFlush {
        fn mark(&self) {
            self.dirty.store(true, Ordering::SeqCst);
        }

        fn flush_count(&self) -> usize {
            self.flushes.load(Ordering::SeqCst)
        }

        fn sources(&self) -> Vec<String> {
            self.sources
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone()
        }
    }

    impl WorkspaceFlush for CountingFlush {
        fn flush(&self, source: &str) {
            if self.dirty.swap(false, Ordering::SeqCst) {
                self.flushes.fetch_add(1, Ordering::SeqCst);
                self.sources
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .push(source.to_owned());
            }
        }

        fn is_dirty(&self) -> bool {
            self.dirty.load(Ordering::SeqCst)
        }
    }

    struct DirtyWrite {
        flush: Arc<CountingFlush>,
    }

    impl Tool for DirtyWrite {
        fn spec(&self) -> ToolSpec {
            ToolSpec::object(
                "workspace.write_file",
                "Write a file",
                &[("path", "string", true)],
            )
        }

        fn execute(&self, call: &ToolCall) -> ToolResult {
            self.flush.mark();
            let path = call
                .args
                .get("path")
                .and_then(|value| value.as_str())
                .unwrap_or("");
            ToolResult::done(format!("wrote {path}"), json!({ "path": path }))
        }
    }

    struct ReadOnly;

    impl Tool for ReadOnly {
        fn spec(&self) -> ToolSpec {
            ToolSpec::object("read_file", "Read a file", &[("path", "string", true)])
        }

        fn execute(&self, call: &ToolCall) -> ToolResult {
            let path = call
                .args
                .get("path")
                .and_then(|value| value.as_str())
                .unwrap_or("");
            ToolResult::done(format!("read {path}"), json!({ "path": path }))
        }
    }

    struct Scripted(VecDeque<ModelReply>);

    impl AgentModel for Scripted {
        fn complete(
            &mut self,
            _transcript: &[TranscriptMessage],
            _capabilities: &[ToolSpec],
            _advertised: &[ToolSpec],
        ) -> Result<ModelReply, String> {
            self.0
                .pop_front()
                .ok_or_else(|| "no scripted reply".to_owned())
        }
    }

    #[derive(Default)]
    struct Silent;

    impl EventSink for Silent {
        fn emit(&mut self, _event: AgentEvent) {}
    }

    fn write_call(id: &str, path: &str) -> ToolCall {
        ToolCall {
            id: id.to_owned(),
            name: "workspace.write_file".to_owned(),
            args: json!({ "path": path }),
        }
    }

    fn config_with(gate: &Arc<CountingFlush>) -> ControllerConfig {
        let flush: Arc<dyn WorkspaceFlush> = gate.clone();
        ControllerConfig {
            workspace_flush: Some(flush),
            ..ControllerConfig::default()
        }
    }

    #[test]
    fn a_multi_mutation_batch_flushes_the_workspace_once() {
        let gate = Arc::new(CountingFlush::default());
        let config = config_with(&gate);
        let mut registry = ToolRegistry::new();
        registry.register(Box::new(DirtyWrite {
            flush: Arc::clone(&gate),
        }));
        let mut model = Scripted(VecDeque::from(vec![
            ModelReply::ToolCalls {
                text: String::new(),
                calls: vec![
                    write_call("call-1", "src/a.rs"),
                    write_call("call-2", "src/b.rs"),
                ],
            },
            ModelReply::Final("Done.".to_owned()),
        ]));
        let mut sink = Silent;
        let _ = run(
            "s1",
            1,
            "build",
            "Write two files",
            &mut model,
            &registry,
            &mut AllowAll,
            &mut sink,
            &mut NoDiagnostics,
            &config,
        );
        assert_eq!(gate.flush_count(), 1);
        assert_eq!(gate.sources(), vec!["tool".to_owned()]);
        // A clean gate is never flushed again, even by the end-of-turn pass.
        flush_workspace(&config, "agent");
        assert_eq!(gate.flush_count(), 1);
    }

    #[test]
    fn a_read_after_a_write_flushes_before_dispatch() {
        let gate = Arc::new(CountingFlush::default());
        let config = config_with(&gate);
        let mut registry = ToolRegistry::new();
        registry.register(Box::new(DirtyWrite {
            flush: Arc::clone(&gate),
        }));
        registry.register(Box::new(ReadOnly));
        let mut model = Scripted(VecDeque::from(vec![
            ModelReply::ToolCalls {
                text: String::new(),
                calls: vec![
                    write_call("call-1", "src/a.rs"),
                    ToolCall {
                        id: "call-2".to_owned(),
                        name: "read_file".to_owned(),
                        args: json!({ "path": "src/a.rs" }),
                    },
                ],
            },
            ModelReply::Final("Done.".to_owned()),
        ]));
        let mut sink = Silent;
        let _ = run(
            "s1",
            1,
            "build",
            "Write then read",
            &mut model,
            &registry,
            &mut AllowAll,
            &mut sink,
            &mut NoDiagnostics,
            &config,
        );
        assert_eq!(gate.flush_count(), 1);
        assert_eq!(gate.sources(), vec!["tool".to_owned()]);
    }
}

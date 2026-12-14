//! Bounded ReAct controller.
//!
//! This file owns only the loop orchestration. Contracts, discovery, tasks,
//! labels and the loop guard live in sibling modules, one job each.

mod contract;
mod discovery;
mod guard;
mod labels;
mod tasks;
mod ui_actions;

#[cfg(test)]
mod tests;

pub use contract::{
    AgentModel, CancelToken, ControllerConfig, ControllerOutcome, EventSink, ModelReply,
    SealingReason, TranscriptMessage,
};
pub use labels::describe_action;
pub(crate) use tasks::parse_tasks;

use crate::diagnostics::Diagnostics;
use crate::events::{args_preview, AgentEvent, TaskItem};
use crate::permission::{Effect, PermissionGate, PermissionReply};
use crate::tool::{DispatchObserver, ToolDispatcher};
use crate::tools::{validate_arguments, ToolCall, ToolRegistry};
use discovery::{core_tools, discover_schemas};
use guard::{alternating, call_signature, trailing_repeat};
use labels::{
    describe_deferred, describe_permission, invalidated_paths, is_workspace_mutation,
    permission_resources, thought_summary,
};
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
    let mut deferred: Vec<ToolCall> = Vec::new();
    let mut signatures: Vec<String> = Vec::new();
    let mut nudged = false;
    let mut last_text = String::new();
    // Last Thought row, used only when a UI-only turn produced no prose at all.
    let mut last_summary: Option<String>;
    let mut advertised = core_tools(registry);
    // A session's checklist survives the previous scope; the server hydrates it
    // from the latest TasksUpdated event before the first model call.
    let mut tasks: Vec<TaskItem> = config.initial_tasks.clone();
    let mut tasks_complete_nudged = false;
    // Two chances to finish an open checklist before the scope seals with issues.
    let mut incomplete_nudged = 0usize;
    let mut empty_reply_retried = false;
    // A failed pre-seal impact check must not let the scope seal as clean.
    let mut impact_errors: Vec<String> = Vec::new();
    let mut impact_retries = 0usize;

    for step in 1..=config.max_steps.max(1) {
        // A cancel between steps must stop before another model call is paid for.
        if config.cancel.is_cancelled() {
            return finish(sink, interrupted(deferred, transcript, step - 1));
        }
        sink.emit(AgentEvent::StepStarted {
            step,
            max_steps: config.max_steps,
        });
        let repeat = trailing_repeat(&signatures);
        if repeat >= config.repeat_seal {
            return finish(
                sink,
                ControllerOutcome {
                    answer: format!(
                        "Stopped: the same call repeated {} times without progress.",
                        repeat
                    ),
                    actions: deferred,
                    reason: SealingReason::Stuck,
                    steps: step,
                    transcript,
                },
            );
        }
        if repeat >= config.repeat_threshold && !nudged {
            nudged = true;
            sink.emit(AgentEvent::ThoughtSummary {
                summary: "You are repeating the same call. Change the call or finish.".to_owned(),
            });
        }
        if alternating(&signatures, config.alternating_threshold) {
            if nudged {
                return finish(
                    sink,
                    ControllerOutcome {
                        answer: "Stopped: the assistant is alternating between the same calls."
                            .to_owned(),
                        actions: deferred,
                        reason: SealingReason::Stuck,
                        steps: step,
                        transcript,
                    },
                );
            }
            nudged = true;
            sink.emit(AgentEvent::ThoughtSummary {
                summary:
                    "You are alternating between the same two calls. Break the loop or finish."
                        .to_owned(),
            });
        }
        sink.emit(AgentEvent::ThoughtStarted { step });
        let thought_started = Instant::now();
        let prompt_transcript = with_tasks(&transcript, &tasks);
        let (reply, model_error) = {
            let mut on_delta = |text: &str| {
                if !text.is_empty() {
                    sink.emit(AgentEvent::ThoughtDelta {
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
                // retry once before turning it into a sealed failure.
                if !empty_reply_retried && error.contains("empty answer") {
                    empty_reply_retried = true;
                    sink.emit(AgentEvent::ThoughtSummary {
                        summary: "The provider returned an empty reply; retrying once.".to_owned(),
                    });
                    transcript.push(TranscriptMessage::system(
                        "The provider returned an empty reply. Answer the question or call a tool; never return an empty message.",
                    ));
                    continue;
                }
                sink.emit(AgentEvent::ThoughtCompleted {
                    step,
                    duration_ms: thought_started.elapsed().as_millis() as u64,
                    summary: error.clone(),
                });
                sink.emit(AgentEvent::ActionFailed {
                    call_id: format!("model-step-{step}"),
                    error: error.clone(),
                    retryable: true,
                });
                return finish(
                    sink,
                    ControllerOutcome {
                        answer: format!("The assistant could not continue: {error}"),
                        actions: deferred,
                        reason: SealingReason::Stuck,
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
                        actions: deferred,
                        reason: SealingReason::Stuck,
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
                sink.emit(AgentEvent::ThoughtCompleted {
                    step,
                    duration_ms: thought_started.elapsed().as_millis() as u64,
                    summary,
                });
                if !impact_errors.is_empty() {
                    if impact_retries < 2 {
                        impact_retries += 1;
                        sink.emit(AgentEvent::ThoughtSummary {
                            summary: "Pre-seal impact check found external breakage; repair it before sealing."
                                .to_owned(),
                        });
                        let mut message =
                            "Pre-seal impact check blocked sealing. Fix these external caller errors, then finish:\n"
                                .to_owned();
                        for line in &impact_errors {
                            message.push_str(line);
                            message.push('\n');
                        }
                        transcript.push(TranscriptMessage::tool(message));
                        continue;
                    }
                    let answer = format!(
                        "Stopped before sealing: the pre-seal impact check still fails.\n{}",
                        impact_errors.join("\n")
                    );
                    return finish(
                        sink,
                        ControllerOutcome {
                            answer,
                            actions: deferred,
                            reason: SealingReason::Stuck,
                            steps: step,
                            transcript,
                        },
                    );
                }
                // Unfinished tasks outrank a final reply: ask once more instead of
                // sealing while the model's own checklist still has open items.
                if nudge_incomplete_tasks(sink, &mut transcript, &tasks, &mut incomplete_nudged) {
                    continue;
                }
                let pending = unfinished_titles(&tasks);
                if !pending.is_empty() {
                    let answer = unfinished_answer(&text, &pending);
                    sink.emit(AgentEvent::FinalReply {
                        content: answer.clone(),
                    });
                    return finish(
                        sink,
                        ControllerOutcome {
                            answer,
                            actions: deferred,
                            reason: SealingReason::Stuck,
                            steps: step,
                            transcript,
                        },
                    );
                }
                sink.emit(AgentEvent::FinalReply {
                    content: text.clone(),
                });
                return finish(
                    sink,
                    ControllerOutcome {
                        answer: text,
                        actions: deferred,
                        reason: SealingReason::Final,
                        steps: step,
                        transcript,
                    },
                );
            }
            ModelReply::ToolCalls { text, calls } => (text, calls),
        };
        let summary = thought_summary(reasoning.as_deref(), &text);
        last_summary = Some(summary.clone());
        sink.emit(AgentEvent::ThoughtCompleted {
            step,
            duration_ms: thought_started.elapsed().as_millis() as u64,
            summary,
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
        if !text.trim().is_empty() {
            transcript.push(TranscriptMessage::assistant(text.clone()));
        }
        if calls.is_empty() {
            if !impact_errors.is_empty() {
                if impact_retries < 2 {
                    impact_retries += 1;
                    sink.emit(AgentEvent::ThoughtSummary {
                        summary: "Pre-seal impact check found external breakage; repair it before sealing."
                            .to_owned(),
                    });
                    let mut message =
                        "Pre-seal impact check blocked sealing. Fix these external caller errors, then finish:\n"
                            .to_owned();
                    for line in &impact_errors {
                        message.push_str(line);
                        message.push('\n');
                    }
                    transcript.push(TranscriptMessage::tool(message));
                    continue;
                }
                let answer = format!(
                    "Stopped before sealing: the pre-seal impact check still fails.\n{}",
                    impact_errors.join("\n")
                );
                return finish(
                    sink,
                    ControllerOutcome {
                        answer,
                        actions: deferred,
                        reason: SealingReason::Stuck,
                        steps: step,
                        transcript,
                    },
                );
            }
            if nudge_incomplete_tasks(sink, &mut transcript, &tasks, &mut incomplete_nudged) {
                continue;
            }
            let pending = unfinished_titles(&tasks);
            if !pending.is_empty() {
                let answer = unfinished_answer(&text, &pending);
                sink.emit(AgentEvent::FinalReply {
                    content: answer.clone(),
                });
                return finish(
                    sink,
                    ControllerOutcome {
                        answer,
                        actions: deferred,
                        reason: SealingReason::Stuck,
                        steps: step,
                        transcript,
                    },
                );
            }
            sink.emit(AgentEvent::FinalReply {
                content: text.clone(),
            });
            return finish(
                sink,
                ControllerOutcome {
                    answer: text,
                    actions: deferred,
                    reason: SealingReason::Final,
                    steps: step,
                    transcript,
                },
            );
        }

        let mut executed = false;
        for mut call in calls {
            // Cancellation between calls stops the batch without proposing more work.
            if config.cancel.is_cancelled() {
                return finish(sink, interrupted(deferred, transcript, step));
            }
            // Browser-owned actions are validated here so a bad view or block id
            // becomes a repairable failure instead of a post-seal UI error.
            if call.name.starts_with("ui.") {
                normalize_ui_call(&mut call);
                if let Err(error) = validate_ui_call(&call) {
                    executed = true;
                    let message = format!("{}: {error}", call.name);
                    sink.emit(AgentEvent::ActionFailed {
                        call_id: call.id.clone(),
                        error: message.clone(),
                        retryable: true,
                    });
                    signatures.push(call_signature(&call, "invalid"));
                    transcript.push(TranscriptMessage::tool(message));
                    continue;
                }
            }
            sink.emit(AgentEvent::ActionProposed {
                call_id: call.id.clone(),
                tool: call.name.clone(),
                args_preview: args_preview(&call.args, config.args_preview_chars),
                risk: "unknown".to_owned(),
                reason: None,
            });
            if call.name == "todo_write" && !registry.is_executable(&call.name) {
                executed = true;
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
                        transcript.push(TranscriptMessage::tool(format!(
                            "todo_write: ok -> {summary} | data={output}"
                        )));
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
                        transcript.push(TranscriptMessage::tool(format!("todo_write: {error}")));
                        signatures.push(call_signature(&call, "invalid"));
                    }
                }
                continue;
            }
            if call.name == "tools.discover" && !registry.is_executable(&call.name) {
                executed = true;
                sink.emit(AgentEvent::ActionStarted {
                    call_id: call.id.clone(),
                    label: "Loading tool schemas...".to_owned(),
                });
                let discover_started = Instant::now();
                let (found, missing) = discover_schemas(registry, &call.args, &mut advertised);
                let summary = format!("loaded {} tool schema(s)", found.len());
                let output = json!({ "tools": found, "missing": missing }).to_string();
                sink.emit(AgentEvent::Observation {
                    call_id: call.id.clone(),
                    ok: true,
                    summary: summary.clone(),
                    simulated: false,
                    duration_ms: Some(discover_started.elapsed().as_millis() as u64),
                    child_scope_id: None,
                    output: Some(output.clone()),
                });
                transcript.push(TranscriptMessage::tool(format!(
                    "tools.discover: ok -> {summary} | data={output}"
                )));
                signatures.push(call_signature(&call, "ok"));
                continue;
            }
            if !registry.is_executable(&call.name) {
                if let Some(spec) = registry.spec(&call.name) {
                    if let Err(error) = validate_arguments(spec, &call.args) {
                        executed = true;
                        let message = format!("{}: {error}", call.name);
                        sink.emit(AgentEvent::ActionFailed {
                            call_id: call.id.clone(),
                            error: message.clone(),
                            retryable: true,
                        });
                        signatures.push(call_signature(&call, "invalid"));
                        transcript.push(TranscriptMessage::tool(message));
                        continue;
                    }
                }
            }
            if registry.contains(&call.name)
                && registry.is_executable(&call.name)
                && !advertised.iter().any(|spec| spec.name == call.name)
            {
                executed = true;
                let message = format!(
                    "{} is not loaded in this turn; call tools.discover with that name first",
                    call.name
                );
                sink.emit(AgentEvent::ActionFailed {
                    call_id: call.id.clone(),
                    error: message.clone(),
                    retryable: true,
                });
                transcript.push(TranscriptMessage::tool(message));
                signatures.push(call_signature(&call, "not-loaded"));
                continue;
            }
            if !registry.contains(&call.name) || !registry.is_executable(&call.name) {
                match gate.check(&call) {
                    Effect::Allow => {
                        signatures.push(call_signature(&call, "deferred"));
                        deferred.push(call);
                    }
                    Effect::Deny => {
                        executed = true;
                        let message = format!("permission denied: {}", call.name);
                        sink.emit(AgentEvent::ActionFailed {
                            call_id: call.id.clone(),
                            error: message.clone(),
                            retryable: false,
                        });
                        signatures.push(call_signature(&call, "denied"));
                        transcript.push(TranscriptMessage::tool(message));
                    }
                    Effect::Ask => {
                        executed = true;
                        sink.emit(AgentEvent::PermissionAsked {
                            call_id: call.id.clone(),
                            action: call.name.clone(),
                            resources: permission_resources(&call),
                            preview: describe_permission(&call, config.args_preview_chars.max(400)),
                        });
                        match gate.ask(&call) {
                            PermissionReply::Once => {
                                sink.emit(AgentEvent::PermissionReplied {
                                    call_id: call.id.clone(),
                                    reply: "once".to_owned(),
                                    feedback: None,
                                });
                                signatures.push(call_signature(&call, "deferred"));
                                deferred.push(call);
                            }
                            PermissionReply::Always => {
                                sink.emit(AgentEvent::PermissionReplied {
                                    call_id: call.id.clone(),
                                    reply: "always".to_owned(),
                                    feedback: None,
                                });
                                gate.remember(&call);
                                signatures.push(call_signature(&call, "deferred"));
                                deferred.push(call);
                            }
                            PermissionReply::Reject(feedback) => {
                                sink.emit(AgentEvent::PermissionReplied {
                                    call_id: call.id.clone(),
                                    reply: "reject".to_owned(),
                                    feedback: feedback.clone(),
                                });
                                let message = feedback
                                    .filter(|text| !text.trim().is_empty())
                                    .unwrap_or_else(|| "permission rejected".to_owned());
                                sink.emit(AgentEvent::ActionFailed {
                                    call_id: call.id.clone(),
                                    error: message.clone(),
                                    retryable: false,
                                });
                                signatures.push(call_signature(&call, "rejected"));
                                transcript.push(TranscriptMessage::tool(message));
                            }
                        }
                    }
                }
                continue;
            }
            let observation = {
                let mut observer = ControllerObserver {
                    sink,
                    args_preview_chars: config.args_preview_chars,
                };
                let mut dispatcher = ToolDispatcher::new(registry, gate, &mut observer);
                dispatcher.dispatch(&call)
            };
            executed = true;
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
                    if let Some(found) = observation.data.get("tools").and_then(Value::as_array) {
                        // Visibility is a turn filter over the one registry, not a
                        // second execution catalog.
                        let _ = found;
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
                if call.name == "tools.discover" {
                    if let Some(found) = observation.data.get("tools").and_then(Value::as_array) {
                        for entry in found {
                            if let Some(name) = entry.get("name").and_then(Value::as_str) {
                                if !advertised.iter().any(|spec| spec.name == name) {
                                    if let Some(spec) = registry.spec(name) {
                                        advertised.push(spec.clone());
                                    }
                                }
                            }
                        }
                    }
                }
                if is_workspace_mutation(&call.name) {
                    let paths = invalidated_paths(&call, &observation.data);
                    sink.emit(AgentEvent::WorkspaceInvalidated { paths });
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
                            impact_errors = report.errors.clone();
                            impact_retries = 0;
                            let mut message = format!("{} reported errors", report.command);
                            for line in &report.errors {
                                message.push('\n');
                                message.push_str(line);
                            }
                            transcript.push(TranscriptMessage::tool(message));
                        } else {
                            impact_errors.clear();
                            impact_retries = 0;
                        }
                    }
                }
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
            transcript.push(TranscriptMessage::tool(observation.transcript()));
            signatures.push(call_signature(
                &call,
                if observation.ok { "ok" } else { "error" },
            ));
        }
        if !executed {
            // Only calls the UI owns. With unfinished tasks, ask once more first;
            // once that budget is spent, seal honestly instead of claiming a
            // clean finish.
            if nudge_incomplete_tasks(sink, &mut transcript, &tasks, &mut incomplete_nudged) {
                continue;
            }
            let pending = unfinished_titles(&tasks);
            let mut answer =
                deferred_answer(&deferred, &last_text, last_summary.as_deref().unwrap_or(""));
            if !pending.is_empty() {
                answer.push_str(&unfinished_clause(&pending));
            }
            sink.emit(AgentEvent::FinalReply {
                content: answer.clone(),
            });
            return finish(
                sink,
                ControllerOutcome {
                    answer,
                    actions: deferred,
                    reason: if pending.is_empty() {
                        SealingReason::Final
                    } else {
                        SealingReason::Stuck
                    },
                    steps: step,
                    transcript,
                },
            );
        }
    }

    let answer = if last_text.trim().is_empty() {
        format!(
            "Stopped after {} steps without a final reply.",
            config.max_steps
        )
    } else {
        last_text
    };
    let answer = if impact_errors.is_empty() {
        answer
    } else {
        format!(
            "Stopped after {} steps; the pre-seal impact check still fails.\n{}",
            config.max_steps,
            impact_errors.join("\n")
        )
    };
    sink.emit(AgentEvent::FinalReply {
        content: answer.clone(),
    });
    finish(
        sink,
        ControllerOutcome {
            answer,
            actions: deferred,
            reason: if impact_errors.is_empty() {
                SealingReason::MaxSteps
            } else {
                SealingReason::Stuck
            },
            steps: config.max_steps,
            transcript,
        },
    )
}

fn finish<S: EventSink>(sink: &mut S, outcome: ControllerOutcome) -> ControllerOutcome {
    sink.emit(AgentEvent::ScopeSealed {
        reason: outcome.reason.as_str().to_owned(),
    });
    outcome
}

/// Seals the turn as `interrupted`, keeping whatever the model already said.
///
/// The answer is deliberately plain: the UI shows it under a sealed scope and
/// the archived message status, not a provider error, tells the user why.
fn interrupted(
    deferred: Vec<ToolCall>,
    transcript: Vec<TranscriptMessage>,
    steps: usize,
) -> ControllerOutcome {
    ControllerOutcome {
        answer: "Stopped: the turn was cancelled.".to_owned(),
        actions: deferred,
        reason: SealingReason::Interrupted,
        steps,
        transcript,
    }
}

/// A real sentence for a turn whose calls the browser runs after the seal.
///
/// Model prose wins. Otherwise the deferred calls say what they will do, and the
/// last Thought is the final fallback, so a UI-only turn never answers with the
/// old literal "Deferred workspace actions." placeholder.
fn deferred_answer(calls: &[ToolCall], last_text: &str, last_summary: &str) -> String {
    if !last_text.trim().is_empty() {
        return last_text.to_owned();
    }
    let phrases: Vec<String> = calls.iter().take(3).map(describe_deferred).collect();
    if !phrases.is_empty() {
        return sentence(&phrases);
    }
    let summary = last_summary
        .trim()
        .trim_end_matches(|value: char| matches!(value, ',' | ';' | ':'));
    if !summary.is_empty() {
        let clipped: String = summary.chars().take(160).collect();
        let clipped = clipped.trim_end();
        return if clipped.ends_with('.') || clipped.ends_with('!') || clipped.ends_with('?') {
            clipped.to_owned()
        } else {
            format!("{clipped}.")
        };
    }
    "Updated the workspace view.".to_owned()
}

/// Capitalised, comma-joined sentence from short verb phrases.
fn sentence(phrases: &[String]) -> String {
    let joined = match phrases {
        [] => String::new(),
        [only] => only.clone(),
        [first, second] => format!("{first} and {second}"),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    };
    let mut chars = joined.chars();
    let text = match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => return String::new(),
    };
    if text.ends_with('.') || text.ends_with('!') || text.ends_with('?') {
        text
    } else {
        format!("{text}.")
    }
}

/// Titles still open in the model's task list, bounded for one prompt line.
fn unfinished_titles(tasks: &[TaskItem]) -> Vec<String> {
    tasks
        .iter()
        .filter(|task| task.status != "completed")
        .map(|task| task.title.clone())
        .take(4)
        .collect()
}

/// One sentence fragment naming what the model left open.
fn unfinished_clause(titles: &[String]) -> String {
    if titles.is_empty() {
        String::new()
    } else {
        format!(" Still unfinished: {}.", titles.join(", "))
    }
}

/// The model's prose plus an honest note about open tasks.
fn unfinished_answer(text: &str, titles: &[String]) -> String {
    let clause = unfinished_clause(titles);
    let text = text.trim();
    if text.is_empty() {
        format!("Stopped early.{clause}")
    } else {
        format!("{text}{clause}")
    }
}

/// Asks the model to finish its checklist before sealing; false when the budget
/// is spent or nothing is open.
fn nudge_incomplete_tasks<S: EventSink>(
    sink: &mut S,
    transcript: &mut Vec<TranscriptMessage>,
    tasks: &[TaskItem],
    nudged: &mut usize,
) -> bool {
    if *nudged >= 2 {
        return false;
    }
    let pending = unfinished_titles(tasks);
    if pending.is_empty() {
        return false;
    }
    *nudged += 1;
    sink.emit(AgentEvent::ThoughtSummary {
        summary: format!(
            "Still unfinished: {}. Finish them or update the task list.",
            pending.join(", ")
        ),
    });
    transcript.push(TranscriptMessage::system(format!(
        "You still have {} incomplete task(s): {}. Do not finish yet: complete them, or update todo_write so it matches reality, then reply.",
        pending.len(),
        pending.join(", ")
    )));
    true
}

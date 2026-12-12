//! Bounded ReAct controller.
//!
//! One controller run owns one Execution Scope: it emits the opening event, runs
//! model → tool → observation → model up to `max_steps`, nudges once on a repeat,
//! and seals the scope with a final, stuck, max-step or interrupted reason.

use crate::diagnostics::{self, Diagnostics};
use crate::events::{args_preview, AgentEvent};
use crate::permission::{Effect, PermissionGate, PermissionReply};
use crate::tools::{validate_arguments, ToolCall, ToolRegistry, ToolSpec};
use serde_json::Value;

/// One message passed to the model adapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TranscriptMessage {
    /// `user`, `assistant` or `tool`.
    pub role: String,
    /// Rendered content.
    pub content: String,
}

impl TranscriptMessage {
    /// User question or tool observation written as a user-role tool result.
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: "user".to_owned(),
            content: content.into(),
        }
    }

    /// Assistant text preceding tool calls.
    pub fn assistant(content: impl Into<String>) -> Self {
        Self {
            role: "assistant".to_owned(),
            content: content.into(),
        }
    }

    /// Tool observation.
    pub fn tool(content: impl Into<String>) -> Self {
        Self {
            role: "tool".to_owned(),
            content: content.into(),
        }
    }
}

/// One model response.
#[derive(Clone, Debug, PartialEq)]
pub enum ModelReply {
    /// The assistant is done; this text is the reply outside the scope.
    Final(String),
    /// The assistant wants tools; `text` is the prose before the calls.
    ToolCalls { text: String, calls: Vec<ToolCall> },
}

/// Model adapter owned by the server.
pub trait AgentModel {
    /// Produces the next reply from the bounded transcript and advertised tools.
    fn complete(
        &mut self,
        transcript: &[TranscriptMessage],
        tools: &[ToolSpec],
    ) -> Result<ModelReply, String>;
}

/// Event sink owned by the server; persistence happens before broadcast.
pub trait EventSink {
    /// Persists and/or broadcasts one event.
    fn emit(&mut self, event: AgentEvent);
}

/// Controller limits.
#[derive(Clone, Debug)]
pub struct ControllerConfig {
    /// Maximum model steps.
    pub max_steps: usize,
    /// Identical `(tool, args, result)` repeats that trigger one nudge.
    pub repeat_threshold: usize,
    /// Repeats after the nudge that seal the scope as stuck.
    pub repeat_seal: usize,
    /// A,B,A,B repeats that trigger one nudge.
    pub alternating_threshold: usize,
    /// Longest argument preview in an `ActionProposed` event.
    pub args_preview_chars: usize,
}

impl Default for ControllerConfig {
    fn default() -> Self {
        Self {
            max_steps: 10,
            repeat_threshold: 3,
            repeat_seal: 4,
            alternating_threshold: 4,
            args_preview_chars: 600,
        }
    }
}

/// Why the scope stopped changing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SealingReason {
    Final,
    Stuck,
    MaxSteps,
    Interrupted,
}

impl SealingReason {
    /// Store/UI value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Final => "final",
            Self::Stuck => "stuck",
            Self::MaxSteps => "stuck",
            Self::Interrupted => "interrupted",
        }
    }
}

/// What one controller run produced.
#[derive(Clone, Debug, PartialEq)]
pub struct ControllerOutcome {
    /// Human-readable reply.
    pub answer: String,
    /// Calls the UI still owns (unknown to the server registry).
    pub actions: Vec<ToolCall>,
    /// Why the scope sealed.
    pub reason: SealingReason,
    /// Steps actually used.
    pub steps: usize,
    /// Transcript including observations.
    pub transcript: Vec<TranscriptMessage>,
}

/// Runs one bounded ReAct turn.
#[allow(clippy::too_many_arguments)]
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
    let mut transcript = vec![TranscriptMessage::user(question)];
    let mut deferred: Vec<ToolCall> = Vec::new();
    let mut signatures: Vec<String> = Vec::new();
    let mut nudged = false;
    let mut planned = false;
    let mut last_text = String::new();

    for step in 1..=config.max_steps.max(1) {
        sink.emit(AgentEvent::StepStarted {
            step,
            max_steps: config.max_steps,
        });
        let reply = match model.complete(&transcript, &registry.specs()) {
            Ok(reply) => reply,
            Err(error) => {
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
        };
        let (text, calls) = match reply {
            ModelReply::Final(text) => {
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
        last_text = text.clone();
        if !text.trim().is_empty() {
            transcript.push(TranscriptMessage::assistant(text.clone()));
        }
        if calls.is_empty() {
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
        if !planned {
            planned = true;
            let plan = extract_plan(&text);
            if !plan.is_empty() {
                sink.emit(AgentEvent::PlanUpdated { steps: plan });
            }
        }

        let mut executed = false;
        for call in calls {
            sink.emit(AgentEvent::ActionProposed {
                call_id: call.id.clone(),
                tool: call.name.clone(),
                args_preview: args_preview(&call.args, config.args_preview_chars),
                risk: "unknown".to_owned(),
                reason: None,
            });
            if let Some(spec) = registry.spec(&call.name) {
                if let Err(error) = validate_arguments(spec, &call.args) {
                    executed = true;
                    let message = format!("{}: {error}", call.name);
                    sink.emit(AgentEvent::ActionFailed {
                        call_id: call.id.clone(),
                        error: message.clone(),
                        retryable: true,
                    });
                    transcript.push(TranscriptMessage::tool(message));
                    continue;
                }
            }
            if !registry.contains(&call.name) || !registry.is_executable(&call.name) {
                match gate.check(&call) {
                    Effect::Allow => deferred.push(call),
                    Effect::Deny => {
                        executed = true;
                        let message = format!("permission denied: {}", call.name);
                        sink.emit(AgentEvent::ActionFailed {
                            call_id: call.id.clone(),
                            error: message.clone(),
                            retryable: false,
                        });
                        transcript.push(TranscriptMessage::tool(message));
                    }
                    Effect::Ask => {
                        executed = true;
                        sink.emit(AgentEvent::PermissionAsked {
                            call_id: call.id.clone(),
                            action: call.name.clone(),
                            resources: Vec::new(),
                            preview: args_preview(&call.args, config.args_preview_chars),
                        });
                        match gate.ask(&call) {
                            PermissionReply::Once => {
                                sink.emit(AgentEvent::PermissionReplied {
                                    call_id: call.id.clone(),
                                    reply: "once".to_owned(),
                                    feedback: None,
                                });
                                deferred.push(call);
                            }
                            PermissionReply::Always => {
                                sink.emit(AgentEvent::PermissionReplied {
                                    call_id: call.id.clone(),
                                    reply: "always".to_owned(),
                                    feedback: None,
                                });
                                gate.remember(&call);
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
                                transcript.push(TranscriptMessage::tool(message));
                            }
                        }
                    }
                }
                continue;
            }
            match gate.check(&call) {
                Effect::Allow => {}
                Effect::Deny => {
                    executed = true;
                    let message = format!("permission denied: {}", call.name);
                    sink.emit(AgentEvent::ActionFailed {
                        call_id: call.id.clone(),
                        error: message.clone(),
                        retryable: false,
                    });
                    transcript.push(TranscriptMessage::tool(message));
                    continue;
                }
                Effect::Ask => {
                    executed = true;
                    sink.emit(AgentEvent::PermissionAsked {
                        call_id: call.id.clone(),
                        action: call.name.clone(),
                        resources: Vec::new(),
                        preview: args_preview(&call.args, config.args_preview_chars),
                    });
                    match gate.ask(&call) {
                        PermissionReply::Once => {
                            sink.emit(AgentEvent::PermissionReplied {
                                call_id: call.id.clone(),
                                reply: "once".to_owned(),
                                feedback: None,
                            });
                        }
                        PermissionReply::Always => {
                            sink.emit(AgentEvent::PermissionReplied {
                                call_id: call.id.clone(),
                                reply: "always".to_owned(),
                                feedback: None,
                            });
                            gate.remember(&call);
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
                            transcript.push(TranscriptMessage::tool(message));
                            continue;
                        }
                    }
                }
            }
            executed = true;
            sink.emit(AgentEvent::ActionStarted {
                call_id: call.id.clone(),
                label: describe_action(&call),
            });
            let result = registry.execute(&call);
            if result.ok {
                sink.emit(AgentEvent::Observation {
                    call_id: call.id.clone(),
                    ok: true,
                    summary: result.summary.clone(),
                    simulated: result.simulated,
                    duration_ms: None,
                    child_scope_id: result
                        .data
                        .get("childScopeId")
                        .and_then(|value| value.as_str())
                        .map(str::to_owned),
                    output: (!result.data.is_null()).then(|| result.data.to_string()),
                });
                if diagnostics::is_mutation(&call.name) {
                    let paths = invalidated_paths(&call, &result.data);
                    sink.emit(AgentEvent::WorkspaceInvalidated { paths });
                }
            } else {
                sink.emit(AgentEvent::ActionFailed {
                    call_id: call.id.clone(),
                    error: result.summary.clone(),
                    retryable: true,
                });
            }
            let mut observed = format!(
                "{}: {} -> {}",
                call.name,
                if result.ok { "ok" } else { "error" },
                result.summary
            );
            if !result.data.is_null() {
                observed.push_str(" | data=");
                observed.push_str(&result.data.to_string());
            }
            transcript.push(TranscriptMessage::tool(observed));
            if result.ok && diagnostics::is_mutation(&call.name) {
                if let Some(report) = diagnostics.after_mutation(&call) {
                    sink.emit(AgentEvent::Diagnostics {
                        command: report.command.clone(),
                        ok: report.ok,
                        errors: report.errors.clone(),
                    });
                    if !report.ok {
                        let mut message = format!("{} reported errors", report.command);
                        for line in &report.errors {
                            message.push('\n');
                            message.push_str(line);
                        }
                        transcript.push(TranscriptMessage::tool(message));
                    }
                }
            }
            signatures.push(format!(
                "{}:{}:{}:{}",
                call.name, call.args, result.ok, result.summary
            ));
            let repeat = trailing_repeat(&signatures);
            if repeat >= config.repeat_threshold && !nudged {
                nudged = true;
                sink.emit(AgentEvent::ThoughtSummary {
                    summary: format!(
                        "You have repeated `{}` with the same arguments and result. Change the call or finish.",
                        call.name
                    ),
                });
            } else if repeat >= config.repeat_seal {
                return finish(
                    sink,
                    ControllerOutcome {
                        answer: format!(
                            "Stopped: `{}` repeated the same call and result {} times.",
                            call.name, repeat
                        ),
                        actions: deferred,
                        reason: SealingReason::Stuck,
                        steps: step,
                        transcript,
                    },
                );
            }
            if alternating(&signatures, config.alternating_threshold) {
                if !nudged {
                    nudged = true;
                    sink.emit(AgentEvent::ThoughtSummary {
                        summary:
                            "You are alternating between the same two calls. Break the loop or finish."
                                .to_owned(),
                    });
                } else {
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
            }
        }
        if !executed {
            // Only calls the UI owns: seal now and let the existing chip runner
            // execute them, preserving the historical action contract.
            let answer = if last_text.trim().is_empty() {
                "Deferred workspace actions.".to_owned()
            } else {
                last_text.clone()
            };
            sink.emit(AgentEvent::FinalReply {
                content: answer.clone(),
            });
            return finish(
                sink,
                ControllerOutcome {
                    answer,
                    actions: deferred,
                    reason: SealingReason::Final,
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
    sink.emit(AgentEvent::FinalReply {
        content: answer.clone(),
    });
    finish(
        sink,
        ControllerOutcome {
            answer,
            actions: deferred,
            reason: SealingReason::MaxSteps,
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

fn trailing_repeat(signatures: &[String]) -> usize {
    let Some(last) = signatures.last() else {
        return 0;
    };
    signatures
        .iter()
        .rev()
        .take_while(|entry| *entry == last)
        .count()
}

fn alternating(signatures: &[String], threshold: usize) -> bool {
    if threshold < 4 || signatures.len() < threshold {
        return false;
    }
    let tail = &signatures[signatures.len() - threshold..];
    (0..threshold.saturating_sub(2)).all(|index| tail[index] == tail[index + 2])
}

/// Pulls a short ordered plan out of the model's prose.
///
/// Providers are asked for numbered lines; bullets are accepted too. This is a
/// display projection, never hidden reasoning.
fn extract_plan(text: &str) -> Vec<String> {
    let mut steps = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        let rest = if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            Some(rest)
        } else {
            let digits = trimmed.chars().take_while(|ch| ch.is_ascii_digit()).count();
            if digits > 0 && digits <= 2 {
                trimmed[digits..]
                    .strip_prefix('.')
                    .or_else(|| trimmed[digits..].strip_prefix(')'))
                    .map(str::trim)
            } else {
                None
            }
        };
        if let Some(rest) = rest {
            let rest = rest.trim();
            if !rest.is_empty() {
                steps.push(rest.chars().take(160).collect());
            }
        }
        if steps.len() == 8 {
            break;
        }
    }
    steps
}

/// Human-readable status for the active row, written from the actual call.
pub fn describe_action(call: &ToolCall) -> String {
    let arg = |key: &str| call.args.get(key).and_then(Value::as_str).unwrap_or("");
    let nested = |key: &str| call.args.pointer(key).and_then(Value::as_str).unwrap_or("");
    match call.name.as_str() {
        "workspace.write_file" => format!("Writing {}...", arg("path")),
        "workspace.patch_file" => format!("Patching {}...", arg("path")),
        "workspace.read_file" => format!("Reading {}...", arg("path")),
        "workspace.list_dir" => {
            let path = arg("path");
            format!("Listing {}...", if path.is_empty() { "." } else { path })
        }
        "workspace.scanProject" => "Rescanning the project...".to_owned(),
        "workspace.generateCode" => "Generating files...".to_owned(),
        "workspace.invokeFn" => format!("Running {}...", arg("fnId")),
        "blueprint.upsertSchema" => {
            let schema = nested("/schema/name");
            format!(
                "Saving {} schema...",
                if schema.is_empty() { "the" } else { schema }
            )
        }
        "blueprint.upsertDraft" => {
            let draft = nested("/draft/name");
            format!(
                "Saving {} draft...",
                if draft.is_empty() { "the" } else { draft }
            )
        }
        "blueprint.deleteSchema" => "Deleting the schema...".to_owned(),
        "blueprint.deleteDraft" => "Deleting the draft...".to_owned(),
        "blueprint.upsertEdge" => "Linking the draft to its schema...".to_owned(),
        "terminal.run" => format!("Running `{}`...", arg("command")),
        "task" => {
            let description = arg("description");
            format!(
                "Delegating: {}...",
                if description.is_empty() {
                    "subtask"
                } else {
                    description
                }
            )
        }
        other => format!("Running {other}..."),
    }
}

/// Paths a mutation touched, for the UI's refresh event.
fn invalidated_paths(call: &ToolCall, data: &Value) -> Vec<String> {
    let mut paths = Vec::new();
    if let Some(path) = data.get("path").and_then(Value::as_str) {
        paths.push(path.to_owned());
    }
    if let Some(files) = data.get("files").and_then(Value::as_array) {
        paths.extend(files.iter().filter_map(Value::as_str).map(str::to_owned));
    }
    if paths.is_empty() {
        if let Some(path) = call.args.get("path").and_then(Value::as_str) {
            paths.push(path.to_owned());
        }
    }
    paths
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostics::NoDiagnostics;
    use crate::permission::AllowAll;
    use crate::tools::{Tool, ToolResult, ToolSpec};
    use serde_json::json;
    use std::collections::VecDeque;

    struct ReadFile;

    impl Tool for ReadFile {
        fn spec(&self) -> ToolSpec {
            ToolSpec::object("read_file", "Read a file", &[("path", "string", true)])
        }

        fn execute(&self, call: &ToolCall) -> ToolResult {
            let path = call
                .args
                .get("path")
                .and_then(|value| value.as_str())
                .unwrap_or("");
            if path.is_empty() {
                return ToolResult::failed("path is required");
            }
            ToolResult::done(format!("read {path} (3 lines)"), json!({ "path": path }))
        }
    }

    struct Scripted {
        replies: VecDeque<ModelReply>,
        transcripts: Vec<Vec<TranscriptMessage>>,
    }

    impl Scripted {
        fn new(replies: Vec<ModelReply>) -> Self {
            Self {
                replies: replies.into(),
                transcripts: Vec::new(),
            }
        }
    }

    impl AgentModel for Scripted {
        fn complete(
            &mut self,
            transcript: &[TranscriptMessage],
            _tools: &[ToolSpec],
        ) -> Result<ModelReply, String> {
            self.transcripts.push(transcript.to_vec());
            self.replies
                .pop_front()
                .ok_or_else(|| "no scripted reply".to_owned())
        }
    }

    #[derive(Default)]
    struct Recorder {
        events: Vec<AgentEvent>,
    }

    impl EventSink for Recorder {
        fn emit(&mut self, event: AgentEvent) {
            self.events.push(event);
        }
    }

    fn registry() -> ToolRegistry {
        let mut registry = ToolRegistry::new();
        registry.register(Box::new(ReadFile));
        registry
    }

    fn call(id: &str, name: &str, path: &str) -> ToolCall {
        ToolCall {
            id: id.to_owned(),
            name: name.to_owned(),
            args: json!({ "path": path }),
        }
    }

    #[test]
    fn an_ask_suspends_then_resumes_the_same_call() {
        struct Echo;
        impl Tool for Echo {
            fn spec(&self) -> ToolSpec {
                ToolSpec::object("echo", "Echo", &[("text", "string", true)])
            }
            fn execute(&self, call: &ToolCall) -> ToolResult {
                ToolResult::done("echoed", call.args.clone())
            }
        }
        struct AskOnce;
        impl PermissionGate for AskOnce {
            fn check(&self, _call: &ToolCall) -> Effect {
                Effect::Ask
            }
            fn ask(&mut self, _call: &ToolCall) -> PermissionReply {
                PermissionReply::Once
            }
            fn remember(&mut self, _call: &ToolCall) {}
        }
        let mut registry = ToolRegistry::new();
        registry.register(Box::new(Echo));
        let mut model = Scripted::new(vec![
            ModelReply::ToolCalls {
                text: "Echo it.".to_owned(),
                calls: vec![ToolCall {
                    id: "call-1".to_owned(),
                    name: "echo".to_owned(),
                    args: json!({ "text": "hi" }),
                }],
            },
            ModelReply::Final("Done.".to_owned()),
        ]);
        let mut sink = Recorder::default();
        let outcome = run(
            "s2",
            2,
            "build",
            "Echo hi",
            &mut model,
            &registry,
            &mut AskOnce,
            &mut sink,
            &mut NoDiagnostics,
            &ControllerConfig::default(),
        );
        assert_eq!(outcome.answer, "Done.");
        let kinds: Vec<&str> = sink.events.iter().map(|event| event.kind()).collect();
        assert!(kinds.contains(&"PermissionAsked"));
        assert!(kinds.contains(&"PermissionReplied"));
        assert!(kinds.contains(&"Observation"));
    }

    #[test]
    fn a_plan_and_the_full_data_payload_reach_the_ui_and_the_model() {
        struct Lookup;
        impl Tool for Lookup {
            fn spec(&self) -> ToolSpec {
                ToolSpec::object("lookup", "Look up", &[])
            }
            fn execute(&self, _call: &ToolCall) -> ToolResult {
                ToolResult::done(
                    "created the function",
                    json!({ "fnId": "greet", "returned": "Hello, Ada!", "nested": { "ok": true } }),
                )
            }
        }
        let mut registry = ToolRegistry::new();
        registry.register(Box::new(Lookup));
        let mut model = Scripted::new(vec![
            ModelReply::ToolCalls {
                text: "1. Create greet\n2. Run it with Ada".to_owned(),
                calls: vec![ToolCall {
                    id: "call-1".to_owned(),
                    name: "lookup".to_owned(),
                    args: json!({}),
                }],
            },
            ModelReply::Final("Done.".to_owned()),
        ]);
        let mut sink = Recorder::default();
        let outcome = run(
            "s2",
            2,
            "build",
            "Create greet",
            &mut model,
            &registry,
            &mut AllowAll,
            &mut sink,
            &mut NoDiagnostics,
            &ControllerConfig::default(),
        );
        assert_eq!(outcome.answer, "Done.");
        assert!(sink.events.iter().any(|event| matches!(
            event,
            AgentEvent::PlanUpdated { steps } if steps == &["Create greet", "Run it with Ada"]
        )));
        assert!(sink.events.iter().any(|event| matches!(
            event,
            AgentEvent::ActionStarted { label, .. } if label == "Running lookup..."
        )));
        assert!(sink.events.iter().any(|event| matches!(
            event,
            AgentEvent::Observation { output: Some(output), .. }
                if output.contains("\"returned\":\"Hello, Ada!\"")
                    && output.contains("\"nested\":{\"ok\":true}")
        )));
        assert!(model.transcripts[1].iter().any(|message| {
            message.role == "tool"
                && message.content.contains("\"fnId\":\"greet\"")
                && message.content.contains("\"nested\":{\"ok\":true}")
        }));
    }

    #[test]
    fn a_successful_file_mutation_emits_workspace_invalidated() {
        struct Writer;
        impl Tool for Writer {
            fn spec(&self) -> ToolSpec {
                ToolSpec::object(
                    "workspace.write_file",
                    "Write",
                    &[("path", "string", true), ("content", "string", true)],
                )
            }
            fn execute(&self, call: &ToolCall) -> ToolResult {
                let path = call
                    .args
                    .get("path")
                    .and_then(|value| value.as_str())
                    .unwrap_or("");
                ToolResult::done("wrote", json!({ "path": path, "bytes": 12 }))
            }
        }
        let mut registry = ToolRegistry::new();
        registry.register(Box::new(Writer));
        let mut model = Scripted::new(vec![
            ModelReply::ToolCalls {
                text: "Writing.".to_owned(),
                calls: vec![ToolCall {
                    id: "call-1".to_owned(),
                    name: "workspace.write_file".to_owned(),
                    args: json!({ "path": "src/greet.py", "content": "x" }),
                }],
            },
            ModelReply::Final("Done.".to_owned()),
        ]);
        let mut sink = Recorder::default();
        let _ = run(
            "s2",
            2,
            "build",
            "Write it",
            &mut model,
            &registry,
            &mut AllowAll,
            &mut sink,
            &mut NoDiagnostics,
            &ControllerConfig::default(),
        );
        assert!(
            sink.events.iter().any(|event| matches!(
                event,
                AgentEvent::WorkspaceInvalidated { paths } if paths == &["src/greet.py"]
            )),
            "{:?}",
            sink.events
        );
        assert!(sink.events.iter().any(|event| matches!(
            event,
            AgentEvent::ActionStarted { label, .. } if label == "Writing src/greet.py..."
        )));
    }

    #[test]
    fn invalid_tool_arguments_are_fed_back_before_deferring() {
        let mut registry = registry();
        registry.register_spec(ToolSpec::object(
            "blueprint.upsertSchema",
            "Create a schema",
            &[("schema", "object", true)],
        ));
        let mut model = Scripted::new(vec![
            ModelReply::ToolCalls {
                text: "Creating.".to_owned(),
                calls: vec![ToolCall {
                    id: "call-1".to_owned(),
                    name: "blueprint.upsertSchema".to_owned(),
                    args: json!({}),
                }],
            },
            ModelReply::Final("Fixed.".to_owned()),
        ]);
        let mut sink = Recorder::default();
        let outcome = run(
            "s2",
            2,
            "build",
            "Create a schema",
            &mut model,
            &registry,
            &mut AllowAll,
            &mut sink,
            &mut NoDiagnostics,
            &ControllerConfig::default(),
        );
        assert_eq!(outcome.answer, "Fixed.");
        assert!(outcome.actions.is_empty());
        assert!(sink.events.iter().any(|event| matches!(
            event,
            AgentEvent::ActionFailed { error, .. }
                if error.contains("missing required field `schema`")
        )));
        assert!(model.transcripts[1]
            .iter()
            .any(|message| message.role == "tool"
                && message.content.contains("missing required field")));
    }

    #[test]
    fn ask_reads_a_file_and_returns_the_observation_to_the_model() {
        let mut model = Scripted::new(vec![
            ModelReply::ToolCalls {
                text: "Let me read it.".to_owned(),
                calls: vec![call("call-1", "read_file", "src/greet.ts")],
            },
            ModelReply::Final("The file has three lines.".to_owned()),
        ]);
        let mut sink = Recorder::default();
        let outcome = run(
            "s2",
            2,
            "build",
            "Read greet.ts",
            &mut model,
            &registry(),
            &mut AllowAll,
            &mut sink,
            &mut NoDiagnostics,
            &ControllerConfig::default(),
        );

        assert_eq!(outcome.reason, SealingReason::Final);
        assert_eq!(outcome.answer, "The file has three lines.");
        assert_eq!(outcome.steps, 2);
        assert!(outcome.actions.is_empty());
        assert_eq!(model.transcripts.len(), 2);
        assert!(
            model.transcripts[1]
                .iter()
                .any(|message| message.role == "tool"
                    && message.content.contains("read src/greet.ts"))
        );
        let kinds: Vec<&str> = sink.events.iter().map(|event| event.kind()).collect();
        assert_eq!(
            kinds,
            [
                "ScopeOpened",
                "StepStarted",
                "ActionProposed",
                "ActionStarted",
                "Observation",
                "StepStarted",
                "FinalReply",
                "ScopeSealed"
            ]
        );
        assert!(sink.events.iter().any(|event| matches!(
            event,
            AgentEvent::Observation {
                ok: true,
                simulated: false,
                ..
            }
        )));
    }

    #[test]
    fn a_repeated_call_nudges_once_then_seals_stuck() {
        let repeated = || ModelReply::ToolCalls {
            text: "Trying again.".to_owned(),
            calls: vec![call("call-1", "read_file", "src/greet.ts")],
        };
        let mut model = Scripted::new(vec![repeated(), repeated(), repeated(), repeated()]);
        let mut sink = Recorder::default();
        let config = ControllerConfig {
            repeat_threshold: 2,
            repeat_seal: 3,
            ..ControllerConfig::default()
        };
        let outcome = run(
            "s2",
            2,
            "build",
            "Loop",
            &mut model,
            &registry(),
            &mut AllowAll,
            &mut sink,
            &mut NoDiagnostics,
            &config,
        );
        assert_eq!(outcome.reason, SealingReason::Stuck);
        assert!(outcome.answer.contains("repeated the same call"));
        assert_eq!(
            sink.events
                .iter()
                .filter(|event| matches!(event, AgentEvent::ThoughtSummary { .. }))
                .count(),
            1
        );
        assert!(matches!(
            sink.events.last(),
            Some(AgentEvent::ScopeSealed { reason }) if reason == "stuck"
        ));
    }

    #[test]
    fn a_tool_the_server_does_not_own_is_deferred_to_the_ui() {
        let mut model = Scripted::new(vec![ModelReply::ToolCalls {
            text: "I will switch the view.".to_owned(),
            calls: vec![ToolCall {
                id: "call-ui".to_owned(),
                name: "ui.switchView".to_owned(),
                args: json!({ "view": "map" }),
            }],
        }]);
        let mut sink = Recorder::default();
        let outcome = run(
            "s2",
            2,
            "build",
            "Show the map",
            &mut model,
            &registry(),
            &mut AllowAll,
            &mut sink,
            &mut NoDiagnostics,
            &ControllerConfig::default(),
        );
        assert_eq!(outcome.reason, SealingReason::Final);
        assert_eq!(outcome.actions.len(), 1);
        assert_eq!(outcome.actions[0].name, "ui.switchView");
        assert_eq!(outcome.answer, "I will switch the view.");
    }

    #[test]
    fn max_steps_seals_without_looping_forever() {
        let mut model = Scripted::new(
            (0..5)
                .map(|index| ModelReply::ToolCalls {
                    text: String::new(),
                    calls: vec![call(&format!("call-{index}"), "read_file", "src/a.ts")],
                })
                .collect(),
        );
        let mut sink = Recorder::default();
        let config = ControllerConfig {
            max_steps: 3,
            ..ControllerConfig::default()
        };
        let outcome = run(
            "s2",
            2,
            "build",
            "Keep reading",
            &mut model,
            &registry(),
            &mut AllowAll,
            &mut sink,
            &mut NoDiagnostics,
            &config,
        );
        assert_eq!(outcome.reason, SealingReason::MaxSteps);
        assert_eq!(outcome.steps, 3);
        assert!(outcome.answer.contains("Stopped after 3 steps"));
        assert!(matches!(
            sink.events.last(),
            Some(AgentEvent::ScopeSealed { reason }) if reason == "stuck"
        ));
    }
}

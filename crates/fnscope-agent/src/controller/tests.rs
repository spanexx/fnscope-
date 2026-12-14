//! Controller unit tests.

use super::*;
use crate::diagnostics::{Diagnostics, DiagnosticsReport, NoDiagnostics};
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
    advertised: Vec<Vec<String>>,
}

impl Scripted {
    fn new(replies: Vec<ModelReply>) -> Self {
        Self {
            replies: replies.into(),
            transcripts: Vec::new(),
            advertised: Vec::new(),
        }
    }
}

impl AgentModel for Scripted {
    fn complete(
        &mut self,
        transcript: &[TranscriptMessage],
        _capabilities: &[ToolSpec],
        advertised: &[ToolSpec],
    ) -> Result<ModelReply, String> {
        self.transcripts.push(transcript.to_vec());
        self.advertised
            .push(advertised.iter().map(|spec| spec.name.clone()).collect());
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
fn a_thought_and_the_full_data_payload_reach_the_ui_and_the_model() {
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
        AgentEvent::ThoughtCompleted { summary, .. }
            if summary.contains("1. Create greet") && summary.contains("2. Run it with Ada")
    )));
    assert!(sink.events.iter().any(|event| matches!(
        event,
        AgentEvent::ActionStarted { label, .. } if label == "Run  lookup"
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
fn tools_discover_loads_a_schema_for_the_next_step() {
    struct Writer;
    impl Tool for Writer {
        fn spec(&self) -> ToolSpec {
            ToolSpec::object(
                "workspace.write_file",
                "Write a file",
                &[("path", "string", true), ("content", "string", true)],
            )
        }
        fn execute(&self, call: &ToolCall) -> ToolResult {
            ToolResult::done("wrote", call.args.clone())
        }
    }
    let mut registry = ToolRegistry::new();
    registry.register_spec(ToolSpec::object(
        "tools.discover",
        "Load schemas",
        &[("tools", "array", true)],
    ));
    registry.register(Box::new(Writer));
    let mut model = Scripted::new(vec![
        ModelReply::ToolCalls {
            text: "1. Load the writer\n2. Write the file".to_owned(),
            calls: vec![ToolCall {
                id: "call-1".to_owned(),
                name: "tools.discover".to_owned(),
                args: json!({ "tools": ["workspace.write_file"] }),
            }],
        },
        ModelReply::ToolCalls {
            text: "Writing now.".to_owned(),
            calls: vec![ToolCall {
                id: "call-2".to_owned(),
                name: "workspace.write_file".to_owned(),
                args: json!({ "path": "src/a.py", "content": "x" }),
            }],
        },
        ModelReply::Final("Done.".to_owned()),
    ]);
    let mut sink = Recorder::default();
    let outcome = run(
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
    assert_eq!(outcome.answer, "Done.");
    assert_eq!(model.advertised[0], vec!["tools.discover".to_owned()]);
    assert!(model.advertised[1].contains(&"workspace.write_file".to_owned()));
    assert!(sink.events.iter().any(|event| matches!(
        event,
        AgentEvent::Observation { output: Some(output), .. }
            if output.contains("\"name\":\"workspace.write_file\"")
                && output.contains("\"path\"")
    )));
    assert!(model.transcripts[1].iter().any(|message| {
        message.role == "tool" && message.content.contains("workspace.write_file")
    }));
}

#[test]
fn a_failed_pre_seal_check_blocks_final_until_repaired() {
    struct Writer;
    impl Tool for Writer {
        fn spec(&self) -> ToolSpec {
            ToolSpec::object(
                "workspace.write_file",
                "Write a file",
                &[("path", "string", true), ("content", "string", true)],
            )
        }
        fn execute(&self, call: &ToolCall) -> ToolResult {
            ToolResult::done("wrote", call.args.clone())
        }
    }
    struct Flaky {
        calls: usize,
    }
    impl Diagnostics for Flaky {
        fn after_mutation(
            &mut self,
            _call: &ToolCall,
            _data: &serde_json::Value,
        ) -> Option<DiagnosticsReport> {
            self.calls += 1;
            if self.calls == 1 {
                Some(DiagnosticsReport {
                    command: "cargo check --quiet --all-targets".to_owned(),
                    ok: false,
                    errors: vec![
                        "src/handler.rs:4: error[E0308]: arguments to this function are incorrect"
                            .to_owned(),
                    ],
                    checked: vec!["src/handler.rs".to_owned()],
                })
            } else {
                Some(DiagnosticsReport {
                    command: "cargo check --quiet --all-targets".to_owned(),
                    ok: true,
                    errors: Vec::new(),
                    checked: vec!["src/handler.rs".to_owned()],
                })
            }
        }
    }
    let mut registry = ToolRegistry::new();
    registry.register(Box::new(Writer));
    let write = || ModelReply::ToolCalls {
        text: "Writing.".to_owned(),
        calls: vec![ToolCall {
            id: "write".to_owned(),
            name: "workspace.write_file".to_owned(),
            args: json!({ "path": "src/lib.rs", "content": "changed" }),
        }],
    };
    let mut model = Scripted::new(vec![
        ModelReply::ToolCalls {
            text: "Discover.".to_owned(),
            calls: vec![ToolCall {
                id: "discover".to_owned(),
                name: "tools.discover".to_owned(),
                args: json!({ "tools": ["workspace.write_file"] }),
            }],
        },
        write(),
        ModelReply::Final("Done.".to_owned()),
        write(),
        ModelReply::Final("Fixed.".to_owned()),
    ]);
    let mut sink = Recorder::default();
    let outcome = run(
        "s2",
        2,
        "build",
        "Change the signature",
        &mut model,
        &registry,
        &mut AllowAll,
        &mut sink,
        &mut Flaky { calls: 0 },
        &ControllerConfig::default(),
    );
    assert_eq!(outcome.reason, SealingReason::Final);
    assert_eq!(outcome.answer, "Fixed.");
    assert!(sink.events.iter().any(|event| matches!(
        event,
        AgentEvent::Diagnostics { ok: false, checked, .. } if checked == &["src/handler.rs"]
    )));
    assert!(sink
        .events
        .iter()
        .any(|event| matches!(event, AgentEvent::Diagnostics { ok: true, .. })));
    assert!(model.transcripts[3].iter().any(|message| message
        .content
        .contains("Pre-seal impact check blocked sealing")));
}

#[test]
fn a_tool_cannot_run_before_it_is_discovered() {
    struct Writer;
    impl Tool for Writer {
        fn spec(&self) -> ToolSpec {
            ToolSpec::object(
                "workspace.write_file",
                "Write a file",
                &[("path", "string", true), ("content", "string", true)],
            )
        }
        fn execute(&self, call: &ToolCall) -> ToolResult {
            ToolResult::done("wrote", call.args.clone())
        }
    }
    let mut registry = ToolRegistry::new();
    registry.register_spec(ToolSpec::object(
        "tools.discover",
        "Load schemas",
        &[("tools", "array", true)],
    ));
    registry.register(Box::new(Writer));
    let mut model = Scripted::new(vec![
        ModelReply::ToolCalls {
            text: "1. Write without loading".to_owned(),
            calls: vec![ToolCall {
                id: "call-1".to_owned(),
                name: "workspace.write_file".to_owned(),
                args: json!({ "path": "src/a.py", "content": "x" }),
            }],
        },
        ModelReply::Final("Stopped.".to_owned()),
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
    assert!(sink.events.iter().any(|event| matches!(
        event,
        AgentEvent::ActionFailed { error, .. } if error.contains("not loaded")
    )));
    assert!(!sink
        .events
        .iter()
        .any(|event| matches!(event, AgentEvent::WorkspaceInvalidated { .. })));
}

#[test]
fn todo_write_updates_tasks_and_injects_them_into_the_next_step() {
    let mut registry = ToolRegistry::new();
    registry.register_spec(ToolSpec::object(
        "todo_write",
        "Tasks",
        &[("tasks", "array", true)],
    ));
    let mut model = Scripted::new(vec![
        ModelReply::ToolCalls {
            text: "Planning.".to_owned(),
            calls: vec![ToolCall {
                id: "call-1".to_owned(),
                name: "todo_write".to_owned(),
                args: json!({ "tasks": [
                    { "id": "t1", "title": "Create the schema", "status": "completed" },
                    { "id": "t2", "title": "Create the draft", "status": "in_progress" }
                ]}),
            }],
        },
        ModelReply::ToolCalls {
            text: "The draft is done.".to_owned(),
            calls: vec![ToolCall {
                id: "call-2".to_owned(),
                name: "todo_write".to_owned(),
                args: json!({ "tasks": [
                    { "id": "t1", "title": "Create the schema", "status": "completed" },
                    { "id": "t2", "title": "Create the draft", "status": "completed" }
                ]}),
            }],
        },
        ModelReply::Final("Done.".to_owned()),
    ]);
    let mut sink = Recorder::default();
    let outcome = run(
        "s2",
        2,
        "build",
        "Create it",
        &mut model,
        &registry,
        &mut AllowAll,
        &mut sink,
        &mut NoDiagnostics,
        &ControllerConfig::default(),
    );
    assert_eq!(outcome.answer, "Done.");
    let tasks = sink
        .events
        .iter()
        .find_map(|event| match event {
            AgentEvent::TasksUpdated { tasks } => Some(tasks.clone()),
            _ => None,
        })
        .expect("tasks event");
    assert_eq!(tasks.len(), 2);
    assert_eq!(tasks[0].status, "completed");
    assert_eq!(tasks[1].status, "in_progress");
    assert!(model.transcripts[1].iter().any(|message| {
        message.role == "system"
            && message.content.contains("[x] Create the schema")
            && message.content.contains("[~] Create the draft")
    }));
    assert!(!sink
        .events
        .iter()
        .any(|event| matches!(event, AgentEvent::ActionFailed { .. })));
}

#[test]
fn repeated_rejected_calls_seal_as_stuck() {
    struct Reject;
    impl PermissionGate for Reject {
        fn check(&self, _call: &ToolCall) -> Effect {
            Effect::Ask
        }
        fn ask(&mut self, _call: &ToolCall) -> PermissionReply {
            PermissionReply::Reject(None)
        }
        fn remember(&mut self, _call: &ToolCall) {}
    }
    let mut registry = ToolRegistry::new();
    registry.register_spec(ToolSpec::object(
        "terminal.run",
        "Run a shell command",
        &[("command", "string", true)],
    ));
    let repeated = || ModelReply::ToolCalls {
        text: "Running it.".to_owned(),
        calls: vec![ToolCall {
            id: "call-1".to_owned(),
            name: "terminal.run".to_owned(),
            args: json!({ "command": "echo hi" }),
        }],
    };
    let mut model = Scripted::new(vec![
        repeated(),
        repeated(),
        repeated(),
        repeated(),
        repeated(),
    ]);
    let mut sink = Recorder::default();
    let outcome = run(
        "s2",
        2,
        "build",
        "Run it",
        &mut model,
        &registry,
        &mut Reject,
        &mut sink,
        &mut NoDiagnostics,
        &ControllerConfig::default(),
    );
    assert_eq!(outcome.reason, SealingReason::Stuck);
    assert!(outcome.answer.contains("same call repeated"));
    assert!(sink.events.iter().any(|event| matches!(
        event,
        AgentEvent::PermissionReplied { reply, .. } if reply == "reject"
    )));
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
        AgentEvent::ActionStarted { label, .. } if label == "Write  src/greet.py"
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
    assert!(model.transcripts[1].iter().any(
        |message| message.role == "tool" && message.content.contains("missing required field")
    ));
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
    assert!(model.transcripts[1]
        .iter()
        .any(|message| message.role == "tool" && message.content.contains("read src/greet.ts")));
    let kinds: Vec<&str> = sink.events.iter().map(|event| event.kind()).collect();
    assert_eq!(
        kinds,
        [
            "ScopeOpened",
            "StepStarted",
            "ThoughtStarted",
            "ThoughtCompleted",
            "InterimMessage",
            "ActionProposed",
            "ActionStarted",
            "Observation",
            "StepStarted",
            "ThoughtStarted",
            "ThoughtCompleted",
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
    assert!(sink.events.iter().any(|event| matches!(
        event,
        AgentEvent::InterimMessage { content, .. } if content == "Let me read it."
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
    assert!(outcome.answer.contains("same call repeated"));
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

#[test]
fn thought_deltas_arrive_before_the_completion_row() {
    struct Streaming;
    impl AgentModel for Streaming {
        fn complete(
            &mut self,
            _transcript: &[TranscriptMessage],
            _capabilities: &[ToolSpec],
            _advertised: &[ToolSpec],
        ) -> Result<ModelReply, String> {
            Err("the streaming path must be used".to_owned())
        }

        fn complete_streaming(
            &mut self,
            _transcript: &[TranscriptMessage],
            _capabilities: &[ToolSpec],
            _advertised: &[ToolSpec],
            on_delta: &mut dyn FnMut(&str),
        ) -> Result<ModelReply, String> {
            on_delta("We need ");
            on_delta("to answer.");
            Ok(ModelReply::Final("Done.".to_owned()))
        }
    }
    let mut sink = Recorder::default();
    run(
        "s2",
        2,
        "build",
        "Answer",
        &mut Streaming,
        &registry(),
        &mut AllowAll,
        &mut sink,
        &mut NoDiagnostics,
        &ControllerConfig::default(),
    );
    let deltas: Vec<&str> = sink
        .events
        .iter()
        .filter_map(|event| match event {
            AgentEvent::ThoughtDelta { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(deltas, vec!["We need ", "to answer."]);
    let completed = sink
        .events
        .iter()
        .position(|event| matches!(event, AgentEvent::ThoughtCompleted { .. }));
    let last_delta = sink
        .events
        .iter()
        .rposition(|event| matches!(event, AgentEvent::ThoughtDelta { .. }));
    assert!(last_delta < completed);
}

#[test]
fn approval_preview_quotes_the_exact_command_and_file_operation() {
    struct Gate;
    impl PermissionGate for Gate {
        fn check(&self, _call: &ToolCall) -> Effect {
            Effect::Ask
        }
        fn ask(&mut self, _call: &ToolCall) -> PermissionReply {
            PermissionReply::Once
        }
        fn remember(&mut self, _call: &ToolCall) {}
    }
    struct Shell;
    impl Tool for Shell {
        fn spec(&self) -> ToolSpec {
            ToolSpec::object("terminal.run", "Shell", &[("command", "string", true)])
        }
        fn execute(&self, call: &ToolCall) -> ToolResult {
            ToolResult::done("ran", call.args.clone())
        }
    }
    let mut registry = ToolRegistry::new();
    registry.register(Box::new(Shell));
    let mut model = Scripted::new(vec![
        ModelReply::ToolCalls {
            text: String::new(),
            calls: vec![ToolCall {
                id: "call-1".to_owned(),
                name: "terminal.run".to_owned(),
                args: json!({ "command": "python3 -m pytest -q" }),
            }],
        },
        ModelReply::Final("Done.".to_owned()),
    ]);
    let mut sink = Recorder::default();
    run(
        "s2",
        2,
        "build",
        "Run tests",
        &mut model,
        &registry,
        &mut Gate,
        &mut sink,
        &mut NoDiagnostics,
        &ControllerConfig::default(),
    );
    let asked = sink
        .events
        .iter()
        .find_map(|event| match event {
            AgentEvent::PermissionAsked {
                preview, resources, ..
            } => Some((preview.clone(), resources.clone())),
            _ => None,
        })
        .expect("approval requested");
    assert_eq!(asked.0, "$ python3 -m pytest -q");
    assert_eq!(asked.1, vec!["python3 -m pytest -q".to_owned()]);

    let write = describe_permission(
        &ToolCall {
            id: "c".to_owned(),
            name: "workspace.write_file".to_owned(),
            args: json!({ "path": "app/orders.py", "content": "def create_order():\n    return 1\n" }),
        },
        400,
    );
    assert!(write.starts_with("Write  app/orders.py\n+ def create_order():"));
    let patch = describe_permission(
        &ToolCall {
            id: "c".to_owned(),
            name: "workspace.patch_file".to_owned(),
            args: json!({ "path": "app/orders.py", "find": "old", "replace": "new" }),
        },
        400,
    );
    assert!(patch.contains("Patch  app/orders.py"));
    assert!(patch.contains("- old"));
    assert!(patch.contains("+ new"));
}

#[test]
fn a_focus_tool_emits_the_resolved_target() {
    struct Focus;
    impl Tool for Focus {
        fn spec(&self) -> ToolSpec {
            ToolSpec::object("workspace.setFocus", "Focus", &[("target", "string", true)])
        }
        fn execute(&self, _call: &ToolCall) -> ToolResult {
            ToolResult::done(
                "focused function create_order",
                json!({ "kind": "function", "id": "create_order", "name": "create_order", "file": "app.py" }),
            )
        }
    }
    let mut registry = ToolRegistry::new();
    registry.register(Box::new(Focus));
    let mut model = Scripted::new(vec![
        ModelReply::ToolCalls {
            text: "Focusing.".to_owned(),
            calls: vec![ToolCall {
                id: "call-1".to_owned(),
                name: "workspace.setFocus".to_owned(),
                args: json!({ "target": "create_order" }),
            }],
        },
        ModelReply::Final("Focused create_order.".to_owned()),
    ]);
    let mut sink = Recorder::default();
    run(
        "s7",
        7,
        "build",
        "Focus on create_order",
        &mut model,
        &registry,
        &mut AllowAll,
        &mut sink,
        &mut NoDiagnostics,
        &ControllerConfig::default(),
    );
    let focus = sink
        .events
        .iter()
        .find_map(|event| match event {
            AgentEvent::FocusChanged {
                target_kind,
                id,
                name,
                file,
                scope_id,
            } => Some((
                target_kind.clone(),
                id.clone(),
                name.clone(),
                file.clone(),
                scope_id.clone(),
            )),
            _ => None,
        })
        .expect("focus event");
    assert_eq!(focus.0, "function");
    assert_eq!(focus.1, "create_order");
    assert_eq!(focus.2, "create_order");
    assert_eq!(focus.3.as_deref(), Some("app.py"));
    assert_eq!(focus.4, "s7");
}

#[test]
fn a_cancelled_turn_seals_before_any_model_call() {
    let mut model = Scripted::new(Vec::new());
    let mut sink = Recorder::default();
    let config = ControllerConfig::default();
    config.cancel.cancel();
    let outcome = run(
        "s8",
        8,
        "build",
        "Do the work",
        &mut model,
        &registry(),
        &mut AllowAll,
        &mut sink,
        &mut NoDiagnostics,
        &config,
    );
    assert_eq!(outcome.reason, SealingReason::Interrupted);
    assert_eq!(outcome.answer, "Stopped: the turn was cancelled.");
    assert!(model.transcripts.is_empty(), "no model call after a cancel");
    assert_eq!(sealed_reason(&sink), Some("interrupted".to_owned()));
}

#[test]
fn a_cancel_during_the_model_reply_stops_before_the_tool_runs() {
    struct PanicTool;
    impl Tool for PanicTool {
        fn spec(&self) -> ToolSpec {
            ToolSpec::object("danger", "Must not run", &[])
        }
        fn execute(&self, _call: &ToolCall) -> ToolResult {
            panic!("a cancelled turn must not execute tools");
        }
    }
    struct CancelDuringReply {
        token: CancelToken,
    }
    impl AgentModel for CancelDuringReply {
        fn complete(
            &mut self,
            _transcript: &[TranscriptMessage],
            _capabilities: &[ToolSpec],
            _advertised: &[ToolSpec],
        ) -> Result<ModelReply, String> {
            self.token.cancel();
            Ok(ModelReply::ToolCalls {
                text: "Running the dangerous call.".to_owned(),
                calls: vec![ToolCall {
                    id: "call-1".to_owned(),
                    name: "danger".to_owned(),
                    args: json!({}),
                }],
            })
        }
    }
    let mut registry = ToolRegistry::new();
    registry.register(Box::new(PanicTool));
    let config = ControllerConfig::default();
    let mut model = CancelDuringReply {
        token: config.cancel.clone(),
    };
    let mut sink = Recorder::default();
    let outcome = run(
        "s9",
        9,
        "build",
        "Do the work",
        &mut model,
        &registry,
        &mut AllowAll,
        &mut sink,
        &mut NoDiagnostics,
        &config,
    );
    assert_eq!(outcome.reason, SealingReason::Interrupted);
    let kinds: Vec<&str> = sink.events.iter().map(|event| event.kind()).collect();
    assert!(!kinds.contains(&"ActionProposed"));
    assert!(!kinds.contains(&"Observation"));
    assert_eq!(sealed_reason(&sink), Some("interrupted".to_owned()));
}

/// Reads the seal reason the sink recorded, so tests assert the wire value.
fn sealed_reason(sink: &Recorder) -> Option<String> {
    sink.events.iter().find_map(|event| match event {
        AgentEvent::ScopeSealed { reason } => Some(reason.clone()),
        _ => None,
    })
}

#[test]
fn ui_only_actions_answer_with_what_they_do() {
    let mut model = Scripted::new(vec![ModelReply::ToolCalls {
        text: String::new(),
        calls: vec![
            ToolCall {
                id: "call-1".to_owned(),
                name: "ui.selectBlock".to_owned(),
                args: json!({ "kind": "function", "id": "parse_tasks" }),
            },
            ToolCall {
                id: "call-2".to_owned(),
                name: "ui.switchView".to_owned(),
                args: json!({ "view": "map" }),
            },
        ],
    }]);
    let mut sink = Recorder::default();
    let outcome = run(
        "s10",
        10,
        "build",
        "Select the function and switch to map",
        &mut model,
        &ToolRegistry::new(),
        &mut AllowAll,
        &mut sink,
        &mut NoDiagnostics,
        &ControllerConfig::default(),
    );
    assert_eq!(
        outcome.answer,
        "Selected function parse_tasks and switched to the map view."
    );
    assert_eq!(outcome.reason, SealingReason::Final);
    assert_eq!(outcome.actions.len(), 2);
    assert!(!outcome.answer.contains("Deferred"));
}

#[test]
fn model_prose_survives_when_the_calls_are_deferred() {
    let mut model = Scripted::new(vec![ModelReply::ToolCalls {
        text: "Selecting the function now.".to_owned(),
        calls: vec![ToolCall {
            id: "call-1".to_owned(),
            name: "ui.selectBlock".to_owned(),
            args: json!({ "kind": "function", "id": "clamp" }),
        }],
    }]);
    let mut sink = Recorder::default();
    let outcome = run(
        "s11",
        11,
        "build",
        "Select clamp",
        &mut model,
        &ToolRegistry::new(),
        &mut AllowAll,
        &mut sink,
        &mut NoDiagnostics,
        &ControllerConfig::default(),
    );
    assert_eq!(outcome.answer, "Selecting the function now.");
    assert_eq!(outcome.actions.len(), 1);
}

#[test]
fn a_generic_deferred_call_still_answers_with_a_sentence() {
    struct Thinking {
        replied: bool,
    }
    impl AgentModel for Thinking {
        fn complete(
            &mut self,
            _transcript: &[TranscriptMessage],
            _capabilities: &[ToolSpec],
            _advertised: &[ToolSpec],
        ) -> Result<ModelReply, String> {
            if self.replied {
                return Err("no second reply".to_owned());
            }
            self.replied = true;
            Ok(ModelReply::ToolCalls {
                text: String::new(),
                calls: vec![ToolCall {
                    id: "call-x".to_owned(),
                    name: "ui.unknownAction".to_owned(),
                    args: json!({}),
                }],
            })
        }

        fn last_reasoning(&self) -> Option<String> {
            Some("I will select the requested block.".to_owned())
        }
    }
    let mut model = Thinking { replied: false };
    let mut sink = Recorder::default();
    let outcome = run(
        "s12",
        12,
        "build",
        "Select it",
        &mut model,
        &ToolRegistry::new(),
        &mut AllowAll,
        &mut sink,
        &mut NoDiagnostics,
        &ControllerConfig::default(),
    );
    // The generic call has a row label, so it wins over the thought fallback,
    // but the result is still a sentence, never the old placeholder.
    assert!(outcome.answer.ends_with('.'));
    assert!(!outcome.answer.contains("Deferred"));
    assert_eq!(outcome.actions.len(), 1);
}

fn task_update_call(id: &str, statuses: &[(&str, &str)]) -> ToolCall {
    let tasks: Vec<serde_json::Value> = statuses
        .iter()
        .map(|(id, status)| json!({ "id": id, "title": id, "status": status }))
        .collect();
    ToolCall {
        id: id.to_owned(),
        name: "todo_write".to_owned(),
        args: json!({ "tasks": tasks }),
    }
}

#[test]
fn unfinished_tasks_get_one_more_chance_before_a_final_reply() {
    let mut registry = ToolRegistry::new();
    registry.register_spec(ToolSpec::object(
        "todo_write",
        "Tasks",
        &[("tasks", "array", true)],
    ));
    let mut model = Scripted::new(vec![
        ModelReply::ToolCalls {
            text: "Planning.".to_owned(),
            calls: vec![task_update_call(
                "call-1",
                &[("Ship it", "in_progress"), ("Test it", "pending")],
            )],
        },
        ModelReply::Final("All done.".to_owned()),
        ModelReply::ToolCalls {
            text: "Closing the checklist.".to_owned(),
            calls: vec![task_update_call(
                "call-2",
                &[("Ship it", "completed"), ("Test it", "completed")],
            )],
        },
        ModelReply::Final("Everything is done now.".to_owned()),
    ]);
    let mut sink = Recorder::default();
    let outcome = run(
        "s13",
        13,
        "build",
        "Ship it",
        &mut model,
        &registry,
        &mut AllowAll,
        &mut sink,
        &mut NoDiagnostics,
        &ControllerConfig::default(),
    );
    assert_eq!(outcome.answer, "Everything is done now.");
    assert_eq!(outcome.reason, SealingReason::Final);
    assert_eq!(model.replies.len(), 0, "the nudge was actually used");
    assert!(model.transcripts[2].iter().any(|message| {
        message.role == "system" && message.content.contains("incomplete task")
    }));
}

#[test]
fn tasks_left_open_seal_as_issues_instead_of_a_clean_finish() {
    let mut registry = ToolRegistry::new();
    registry.register_spec(ToolSpec::object(
        "todo_write",
        "Tasks",
        &[("tasks", "array", true)],
    ));
    let mut model = Scripted::new(vec![
        ModelReply::ToolCalls {
            text: "Planning.".to_owned(),
            calls: vec![task_update_call("call-1", &[("Ship it", "pending")])],
        },
        ModelReply::Final("All done.".to_owned()),
        ModelReply::Final("Done anyway.".to_owned()),
        ModelReply::Final("Still done.".to_owned()),
    ]);
    let mut sink = Recorder::default();
    let outcome = run(
        "s14",
        14,
        "build",
        "Ship it",
        &mut model,
        &registry,
        &mut AllowAll,
        &mut sink,
        &mut NoDiagnostics,
        &ControllerConfig::default(),
    );
    assert_eq!(outcome.reason, SealingReason::Stuck);
    assert!(outcome.answer.contains("Still unfinished: Ship it"));
    assert!(!outcome.answer.contains("Deferred"));
}

#[test]
fn a_legacy_ui_view_name_is_normalized_before_deferral() {
    let mut model = Scripted::new(vec![ModelReply::ToolCalls {
        text: String::new(),
        calls: vec![ToolCall {
            id: "call-1".to_owned(),
            name: "ui.switchView".to_owned(),
            args: json!({ "view": "blueprint" }),
        }],
    }]);
    let mut sink = Recorder::default();
    let outcome = run(
        "s15",
        15,
        "build",
        "Open the blueprint",
        &mut model,
        &ToolRegistry::new(),
        &mut AllowAll,
        &mut sink,
        &mut NoDiagnostics,
        &ControllerConfig::default(),
    );
    assert_eq!(outcome.reason, SealingReason::Final);
    assert_eq!(outcome.actions.len(), 1);
    assert_eq!(outcome.actions[0].args["view"], "map");
    assert_eq!(outcome.answer, "Switched to the map view.");
}

#[test]
fn an_invalid_ui_block_is_a_repairable_failure_not_a_deferral() {
    let mut model = Scripted::new(vec![
        ModelReply::ToolCalls {
            text: String::new(),
            calls: vec![ToolCall {
                id: "call-1".to_owned(),
                name: "ui.selectBlock".to_owned(),
                args: json!({ "kind": "widget", "id": "x" }),
            }],
        },
        ModelReply::Final("Fixed.".to_owned()),
    ]);
    let mut sink = Recorder::default();
    let outcome = run(
        "s16",
        16,
        "build",
        "Select it",
        &mut model,
        &ToolRegistry::new(),
        &mut AllowAll,
        &mut sink,
        &mut NoDiagnostics,
        &ControllerConfig::default(),
    );
    assert_eq!(outcome.answer, "Fixed.");
    assert!(
        outcome.actions.is_empty(),
        "invalid actions never reach the UI"
    );
    assert!(sink.events.iter().any(|event| matches!(
        event,
        AgentEvent::ActionFailed { error, .. } if error.contains("field `kind`")
    )));
}

#[test]
fn session_tasks_are_carried_into_the_first_prompt() {
    let config = ControllerConfig {
        initial_tasks: vec![TaskItem {
            id: "t1".to_owned(),
            title: "Ship it".to_owned(),
            status: "completed".to_owned(),
        }],
        ..ControllerConfig::default()
    };
    let mut model = Scripted::new(vec![ModelReply::Final("Done.".to_owned())]);
    let mut sink = Recorder::default();
    let outcome = run(
        "s17",
        17,
        "build",
        "Review the checklist",
        &mut model,
        &ToolRegistry::new(),
        &mut AllowAll,
        &mut sink,
        &mut NoDiagnostics,
        &config,
    );
    assert_eq!(outcome.answer, "Done.");
    assert!(model.transcripts[0]
        .iter()
        .any(|message| message.content.contains("[x] Ship it")));
}

#[test]
fn an_empty_provider_reply_is_retried_once() {
    struct EmptyOnce {
        calls: usize,
    }
    impl AgentModel for EmptyOnce {
        fn complete(
            &mut self,
            _transcript: &[TranscriptMessage],
            _capabilities: &[ToolSpec],
            _advertised: &[ToolSpec],
        ) -> Result<ModelReply, String> {
            if self.calls == 0 {
                self.calls += 1;
                return Err("assistant returned an empty answer".to_owned());
            }
            Ok(ModelReply::Final("Recovered.".to_owned()))
        }
    }
    let mut model = EmptyOnce { calls: 0 };
    let mut sink = Recorder::default();
    let outcome = run(
        "s18",
        18,
        "build",
        "Answer me",
        &mut model,
        &ToolRegistry::new(),
        &mut AllowAll,
        &mut sink,
        &mut NoDiagnostics,
        &ControllerConfig::default(),
    );
    assert_eq!(outcome.answer, "Recovered.");
    assert_eq!(outcome.reason, SealingReason::Final);
    assert_eq!(model.calls, 1);
    assert!(sink.events.iter().any(|event| matches!(
        event,
        AgentEvent::ThoughtSummary { summary } if summary.contains("empty reply")
    )));
}

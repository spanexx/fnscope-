//! Controller unit tests.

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

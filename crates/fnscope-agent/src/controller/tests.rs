//! Controller unit tests.

use super::*;
use crate::diagnostics::NoDiagnostics;
use crate::permission::{AllowAll, Effect, PermissionReply};
use crate::tool::DiscoverHandler;
use crate::tools::{Tool, ToolResult, ToolSpec};
use serde_json::json;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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

/// `(summary, output)` for every successful observation, in emission order.
fn observations(sink: &Recorder) -> Vec<(String, String)> {
    sink.events
        .iter()
        .filter_map(|event| match event {
            AgentEvent::Observation {
                summary,
                output: Some(output),
                ..
            } => Some((summary.clone(), output.clone())),
            _ => None,
        })
        .collect()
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
fn discover_reports_already_loaded_names_without_resending_schemas() {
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
    let discover = |id: &str| ToolCall {
        id: id.to_owned(),
        name: "tools.discover".to_owned(),
        args: json!({ "tools": ["workspace.write_file"] }),
    };
    let mut model = Scripted::new(vec![
        ModelReply::ToolCalls {
            text: "Load the writer.".to_owned(),
            calls: vec![discover("call-1")],
        },
        ModelReply::ToolCalls {
            text: "Load it again.".to_owned(),
            calls: vec![discover("call-2")],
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
    let observed = observations(&sink);
    assert_eq!(observed.len(), 2);
    let second: Value = serde_json::from_str(&observed[1].1).expect("second payload");
    assert_eq!(second["tools"], json!([]));
    assert_eq!(second["alreadyLoaded"], json!(["workspace.write_file"]));
    assert!(
        observed[1]
            .0
            .contains("already loaded: workspace.write_file"),
        "{}",
        observed[1].0
    );
    assert!(observed[1].0.contains("call them directly"));
    assert!(
        !observed[1].1.contains("\"parameters\""),
        "the schema must not be resent: {}",
        observed[1].1
    );
    let last = &model.advertised[2];
    assert_eq!(
        last.iter()
            .filter(|name| name.as_str() == "workspace.write_file")
            .count(),
        1,
        "{last:?}"
    );
}

#[test]
fn discover_partitions_new_and_already_loaded_in_one_call() {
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
    let specs = registry.specs();
    assert!(registry.register_executor("tools.discover", Box::new(DiscoverHandler::new(specs)),));
    let mut model = Scripted::new(vec![
        ModelReply::ToolCalls {
            text: "Load both.".to_owned(),
            calls: vec![ToolCall {
                id: "call-1".to_owned(),
                name: "tools.discover".to_owned(),
                args: json!({ "tools": ["workspace.write_file", "tools.discover"] }),
            }],
        },
        ModelReply::ToolCalls {
            text: "Load the writer again.".to_owned(),
            calls: vec![ToolCall {
                id: "call-2".to_owned(),
                name: "tools.discover".to_owned(),
                args: json!({ "tools": ["workspace.write_file"] }),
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
    let observed = observations(&sink);
    assert_eq!(observed.len(), 2);
    let first: Value = serde_json::from_str(&observed[0].1).expect("first payload");
    assert_eq!(first["tools"].as_array().map(|tools| tools.len()), Some(1));
    assert_eq!(first["tools"][0]["name"], "workspace.write_file");
    assert_eq!(first["alreadyLoaded"], json!(["tools.discover"]));
    assert!(
        observed[0]
            .0
            .contains("loaded 1 new tool schema(s); already loaded: tools.discover"),
        "{}",
        observed[0].0
    );
    let second: Value = serde_json::from_str(&observed[1].1).expect("second payload");
    assert_eq!(second["tools"], json!([]));
    assert_eq!(second["alreadyLoaded"], json!(["workspace.write_file"]));
    assert!(
        observed[1]
            .0
            .contains("already loaded: workspace.write_file - call them directly"),
        "{}",
        observed[1].0
    );
    let last = &model.advertised[2];
    for name in ["tools.discover", "workspace.write_file"] {
        assert_eq!(
            last.iter()
                .filter(|advertised| advertised.as_str() == name)
                .count(),
            1,
            "{name} must be advertised once: {last:?}"
        );
    }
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
    assert!(sink.events.iter().any(|event| matches!(
        event,
        AgentEvent::ActionProposed { args: Some(args), .. }
            if args["path"] == "src/greet.ts"
    )));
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
    let full_text = sink.events.iter().find_map(|event| match event {
        AgentEvent::ThoughtCompleted { full_text, .. } => full_text.clone(),
        _ => None,
    });
    assert_eq!(full_text.as_deref(), Some("We need to answer."));
}

#[test]
fn oversized_observations_spill_under_the_controller_scope_and_expose_the_path() {
    struct Huge;
    impl Tool for Huge {
        fn spec(&self) -> ToolSpec {
            ToolSpec::object("huge", "Huge output", &[])
        }
        fn execute(&self, _call: &ToolCall) -> ToolResult {
            ToolResult::done("produced lots", json!({ "text": "x".repeat(30_000) }))
        }
    }
    let mut registry = ToolRegistry::new();
    registry.register(Box::new(Huge));
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let scope_id = format!("spill-controller-{stamp}");
    let mut model = Scripted::new(vec![
        ModelReply::ToolCalls {
            text: "Running huge.".to_owned(),
            calls: vec![ToolCall {
                id: "call-huge".to_owned(),
                name: "huge".to_owned(),
                args: json!({}),
            }],
        },
        ModelReply::Final("Done.".to_owned()),
    ]);
    let mut sink = Recorder::default();
    run(
        &scope_id,
        1,
        "build",
        "Run huge",
        &mut model,
        &registry,
        &mut AllowAll,
        &mut sink,
        &mut NoDiagnostics,
        &ControllerConfig::default(),
    );
    let output = sink
        .events
        .iter()
        .find_map(|event| match event {
            AgentEvent::Observation { output, .. } => output.clone(),
            _ => None,
        })
        .expect("observation output");
    assert!(output.contains("\"truncated\":true"), "{output}");
    let spill_path = crate::spill::scope_dir(&scope_id).join("call-huge.json");
    assert!(spill_path.is_file(), "spill file missing at {spill_path:?}");
    assert!(output.contains("spillPath"));
    assert_eq!(
        std::fs::read_to_string(&spill_path)
            .expect("spill")
            .chars()
            .count(),
        output
            .split("\"fullChars\":")
            .nth(1)
            .and_then(|rest| rest.split(',').next())
            .and_then(|value| value.parse::<usize>().ok())
            .expect("fullChars")
    );
    let _ = crate::spill::remove_scope_dir(&scope_id);
}

#[test]
fn non_streaming_reasoning_is_preserved_verbatim_in_thought_completed() {
    struct Reasoning;
    impl AgentModel for Reasoning {
        fn complete(
            &mut self,
            _transcript: &[TranscriptMessage],
            _capabilities: &[ToolSpec],
            _advertised: &[ToolSpec],
        ) -> Result<ModelReply, String> {
            Ok(ModelReply::Final("Done.".to_owned()))
        }

        fn last_reasoning(&self) -> Option<String> {
            Some("First line of reasoning\nSecond line kept verbatim".to_owned())
        }
    }
    let mut sink = Recorder::default();
    run(
        "s2",
        2,
        "build",
        "Answer",
        &mut Reasoning,
        &registry(),
        &mut AllowAll,
        &mut sink,
        &mut NoDiagnostics,
        &ControllerConfig::default(),
    );
    let completed = sink.events.iter().find_map(|event| match event {
        AgentEvent::ThoughtCompleted {
            summary, full_text, ..
        } => Some((summary.clone(), full_text.clone())),
        _ => None,
    });
    let (summary, full_text) = completed.expect("thought completed");
    assert_eq!(summary, "First line of reasoning Second line kept verbatim");
    assert_eq!(
        full_text.as_deref(),
        Some("First line of reasoning\nSecond line kept verbatim")
    );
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
    assert_eq!(outcome.reason, SealingReason::Cancelled);
    let kinds: Vec<&str> = sink.events.iter().map(|event| event.kind()).collect();
    assert!(!kinds.contains(&"ActionProposed"));
    assert!(!kinds.contains(&"Observation"));
    assert_eq!(sealed_reason(&sink), Some("cancelled".to_owned()));
}

/// Reads the seal reason the sink recorded, so tests assert the wire value.
fn sealed_reason(sink: &Recorder) -> Option<String> {
    sink.events.iter().find_map(|event| match event {
        AgentEvent::ScopeSealed { reason } => Some(reason.clone()),
        _ => None,
    })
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
        AgentEvent::ThoughtCompleted { summary, .. } if summary.contains("empty reply")
    )));
}

#[test]
fn empty_provider_replies_retry_three_times_then_seal_an_error() {
    struct AlwaysEmpty {
        calls: usize,
    }
    impl AgentModel for AlwaysEmpty {
        fn complete(
            &mut self,
            _transcript: &[TranscriptMessage],
            _capabilities: &[ToolSpec],
            _advertised: &[ToolSpec],
        ) -> Result<ModelReply, String> {
            self.calls += 1;
            Err("assistant returned an empty answer".to_owned())
        }
    }
    let mut model = AlwaysEmpty { calls: 0 };
    let mut sink = Recorder::default();
    let outcome = run(
        "s19",
        19,
        "build",
        "Answer me",
        &mut model,
        &ToolRegistry::new(),
        &mut AllowAll,
        &mut sink,
        &mut NoDiagnostics,
        &ControllerConfig::default(),
    );
    assert_eq!(outcome.reason, SealingReason::Error);
    // The first attempt plus three bounded retries, then an honest error seal.
    assert_eq!(model.calls, 4);
}

#[test]
fn a_length_truncated_empty_reply_seals_without_a_retry() {
    struct Truncated {
        calls: usize,
    }
    impl AgentModel for Truncated {
        fn complete(
            &mut self,
            _transcript: &[TranscriptMessage],
            _capabilities: &[ToolSpec],
            _advertised: &[ToolSpec],
        ) -> Result<ModelReply, String> {
            self.calls += 1;
            Err("assistant returned an empty answer (stream finish_reason: length; completion_tokens 4096, reasoning_tokens 4000)".to_owned())
        }
    }
    let mut model = Truncated { calls: 0 };
    let mut sink = Recorder::default();
    let outcome = run(
        "s20",
        20,
        "build",
        "Answer me",
        &mut model,
        &ToolRegistry::new(),
        &mut AllowAll,
        &mut sink,
        &mut NoDiagnostics,
        &ControllerConfig::default(),
    );
    assert_eq!(model.calls, 1, "a length cutoff must not be retried");
    assert_eq!(outcome.reason, SealingReason::Error);
    assert!(outcome.answer.contains("finish_reason: length"));
    assert!(sink.events.iter().any(|event| matches!(
        event,
        AgentEvent::ActionFailed { error, retryable, .. }
            if error.contains("finish_reason: length") && !retryable
    )));
}

#[test]
fn a_cancelled_turn_seals_cancelled_without_an_invented_answer() {
    let registry = registry();
    let mut model = Scripted::new(vec![ModelReply::Final("never".to_owned())]);
    let mut sink = Recorder::default();
    let cancel = CancelToken::new();
    cancel.cancel();
    let outcome = run(
        "s1",
        1,
        "build",
        "Stop",
        &mut model,
        &registry,
        &mut AllowAll,
        &mut sink,
        &mut NoDiagnostics,
        &ControllerConfig {
            cancel,
            ..ControllerConfig::default()
        },
    );
    assert_eq!(outcome.reason, SealingReason::Cancelled);
    assert_eq!(outcome.answer, "");
    assert!(matches!(
        sink.events.last(),
        Some(AgentEvent::ScopeSealed { reason }) if reason == "cancelled"
    ));
}

#[test]
fn max_steps_seals_step_limit_without_overwriting_prose() {
    let registry = registry();
    let mut model = Scripted::new(vec![
        ModelReply::ToolCalls {
            text: "Working on it.".to_owned(),
            calls: vec![call("call-1", "read_file", "src/a.ts")],
        },
        ModelReply::ToolCalls {
            text: "Still working.".to_owned(),
            calls: vec![call("call-2", "read_file", "src/b.ts")],
        },
    ]);
    let mut sink = Recorder::default();
    let outcome = run(
        "s1",
        1,
        "build",
        "Read",
        &mut model,
        &registry,
        &mut AllowAll,
        &mut sink,
        &mut NoDiagnostics,
        &ControllerConfig {
            max_steps: 2,
            ..ControllerConfig::default()
        },
    );
    assert_eq!(outcome.reason, SealingReason::StepLimit);
    assert_eq!(outcome.answer, "Still working.");
    assert!(matches!(
        sink.events.last(),
        Some(AgentEvent::ScopeSealed { reason }) if reason == "step_limit"
    ));
}

#[test]
fn an_open_todo_nudges_twice_then_keeps_the_exact_final_reply() {
    let registry = registry();
    let mut model = Scripted::new(vec![
        ModelReply::ToolCalls {
            text: "Planning.".to_owned(),
            calls: vec![ToolCall {
                id: "call-1".to_owned(),
                name: "todo_write".to_owned(),
                args: json!({ "tasks": [
                    { "id": "t1", "title": "Unfinished", "status": "in_progress" }
                ]}),
            }],
        },
        ModelReply::Final("First claim.".to_owned()),
        ModelReply::Final("Second claim.".to_owned()),
        ModelReply::Final("The exact final summary.".to_owned()),
    ]);
    let mut sink = Recorder::default();
    let outcome = run(
        "s1",
        1,
        "build",
        "Do it",
        &mut model,
        &registry,
        &mut AllowAll,
        &mut sink,
        &mut NoDiagnostics,
        &ControllerConfig::default(),
    );
    assert_eq!(outcome.reason, SealingReason::Final);
    assert_eq!(outcome.answer, "The exact final summary.");
    let nudges = sink
        .events
        .iter()
        .filter(|event| {
            matches!(
                event,
                AgentEvent::ThoughtSummary { summary } if summary.contains("Still unfinished")
            )
        })
        .count();
    assert_eq!(nudges, 2, "the nudge is bounded and stops after two");
    assert!(model
        .transcripts
        .iter()
        .flatten()
        .any(|message| message.content.contains("Do not finish yet")));
}

#[test]
fn a_completed_task_list_does_not_nudge_a_final_reply() {
    let registry = registry();
    let mut model = Scripted::new(vec![
        ModelReply::ToolCalls {
            text: "Planning.".to_owned(),
            calls: vec![ToolCall {
                id: "call-1".to_owned(),
                name: "todo_write".to_owned(),
                args: json!({ "tasks": [
                    { "id": "t1", "title": "Finished", "status": "completed" }
                ]}),
            }],
        },
        ModelReply::Final("Done.".to_owned()),
    ]);
    let mut sink = Recorder::default();
    let outcome = run(
        "s1",
        1,
        "build",
        "Do it",
        &mut model,
        &registry,
        &mut AllowAll,
        &mut sink,
        &mut NoDiagnostics,
        &ControllerConfig::default(),
    );
    assert_eq!(outcome.reason, SealingReason::Final);
    assert_eq!(outcome.answer, "Done.");
    assert!(!sink.events.iter().any(|event| matches!(
        event,
        AgentEvent::ThoughtSummary { summary } if summary.contains("Still unfinished")
    )));
}

#[test]
fn a_duplicate_call_returns_a_visible_observation_not_a_seal() {
    let registry = registry();
    let repeat = || ModelReply::ToolCalls {
        text: "Checking.".to_owned(),
        calls: vec![call("call-x", "read_file", "src/a.ts")],
    };
    let mut model = Scripted::new(vec![
        repeat(),
        repeat(),
        repeat(),
        ModelReply::Final("Read it.".to_owned()),
    ]);
    let mut sink = Recorder::default();
    let outcome = run(
        "s1",
        1,
        "build",
        "Read",
        &mut model,
        &registry,
        &mut AllowAll,
        &mut sink,
        &mut NoDiagnostics,
        &ControllerConfig::default(),
    );
    assert_eq!(outcome.reason, SealingReason::Final);
    assert_eq!(outcome.answer, "Read it.");
    assert!(model.transcripts.iter().flatten().any(|message| {
        message
            .content
            .contains("Duplicate tool call with identical arguments")
    }));
    assert!(sink.events.iter().any(|event| matches!(
        event,
        AgentEvent::Observation {
            call_id,
            ok: false,
            summary,
            ..
        } if call_id == "call-x" && summary.contains("Duplicate tool call")
    )));
    assert!(!sink.events.iter().any(|event| matches!(
        event,
        AgentEvent::ScopeSealed { reason } if reason != "final"
    )));
}

#[test]
fn continued_repetition_only_ends_at_the_step_limit() {
    let registry = registry();
    let repeat = || ModelReply::ToolCalls {
        text: "Checking again.".to_owned(),
        calls: vec![call("call-x", "read_file", "src/a.ts")],
    };
    let mut model = Scripted::new(vec![repeat(), repeat(), repeat(), repeat(), repeat()]);
    let mut sink = Recorder::default();
    let outcome = run(
        "s1",
        1,
        "build",
        "Read",
        &mut model,
        &registry,
        &mut AllowAll,
        &mut sink,
        &mut NoDiagnostics,
        &ControllerConfig {
            max_steps: 5,
            ..ControllerConfig::default()
        },
    );
    assert_eq!(outcome.reason, SealingReason::StepLimit);
    let duplicates = sink
        .events
        .iter()
        .filter(|event| {
            matches!(
                event,
                AgentEvent::Observation {
                    ok: false,
                    summary,
                    ..
                } if summary.contains("Duplicate tool call")
            )
        })
        .count();
    assert_eq!(duplicates, 3, "calls 3, 4 and 5 are synthetic failures");
    assert!(!sink.events.iter().any(|event| matches!(
        event,
        AgentEvent::ScopeSealed { reason } if reason != "step_limit"
    )));
}

#[test]
fn a_tool_call_step_replays_as_paired_assistant_and_tool_messages() {
    let mut model = Scripted::new(vec![
        ModelReply::ToolCalls {
            text: "Reading.".to_owned(),
            calls: vec![call("call-1", "read_file", "src/greet.ts")],
        },
        ModelReply::Final("Done.".to_owned()),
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
    assert_eq!(outcome.answer, "Done.");
    let transcript = &model.transcripts[1];
    let assistants: Vec<&TranscriptMessage> = transcript
        .iter()
        .filter(|message| message.role == "assistant")
        .collect();
    assert_eq!(assistants.len(), 1, "one assistant message per tool step");
    assert_eq!(assistants[0].content, "Reading.");
    assert_eq!(assistants[0].tool_calls.len(), 1);
    assert_eq!(assistants[0].tool_calls[0].id, "call-1");
    assert_eq!(assistants[0].tool_calls[0].name, "read_file");
    let tools: Vec<&TranscriptMessage> = transcript
        .iter()
        .filter(|message| message.role == "tool")
        .collect();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].tool_call_id.as_deref(), Some("call-1"));
    assert_eq!(tools[0].tool_name.as_deref(), Some("read_file"));
}

/// Shared counters for one scripted batch: overlap, completion order and log.
#[derive(Default)]
struct Probe {
    active: AtomicUsize,
    peak: AtomicUsize,
    finished: Mutex<Vec<String>>,
    log: Mutex<Vec<String>>,
}

impl Probe {
    fn enter(&self) {
        let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
        self.peak.fetch_max(active, Ordering::SeqCst);
    }

    fn leave(&self) {
        self.active.fetch_sub(1, Ordering::SeqCst);
    }

    fn peak(&self) -> usize {
        self.peak.load(Ordering::SeqCst)
    }

    fn log(&self, line: String) {
        self.log.lock().unwrap().push(line);
    }

    fn lines(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }

    fn finish(&self, id: &str) {
        self.finished.lock().unwrap().push(id.to_owned());
    }

    fn finished(&self) -> Vec<String> {
        self.finished.lock().unwrap().clone()
    }
}

/// Read-only fake: sleeps inside `execute` so overlap is observable.
struct ProbeRead {
    name: &'static str,
    sleep: Duration,
    probe: Arc<Probe>,
    cancel: Option<CancelToken>,
}

impl Tool for ProbeRead {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(self.name, "probe read", &[("path", "string", true)])
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        self.probe.enter();
        self.probe.log(format!("read:start:{}", call.id));
        std::thread::sleep(self.sleep);
        self.probe.log(format!("read:end:{}", call.id));
        self.probe.leave();
        self.probe.finish(&call.id);
        if let Some(token) = &self.cancel {
            token.cancel();
        }
        ToolResult::done(format!("read {}", call.id), json!({ "id": call.id }))
    }
}

/// State-mutating fake used as the barrier between two reads.
struct ProbeFocus {
    probe: Arc<Probe>,
}

impl Tool for ProbeFocus {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "workspace.setFocus",
            "probe focus",
            &[("target", "string", false)],
        )
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        assert_eq!(
            self.probe.active.load(Ordering::SeqCst),
            0,
            "a mutating call must never overlap a read"
        );
        self.probe.log(format!("focus:start:{}", call.id));
        std::thread::sleep(Duration::from_millis(60));
        self.probe.log(format!("focus:end:{}", call.id));
        self.probe.finish(&call.id);
        ToolResult::done("focused", json!({ "kind": "function", "id": "f" }))
    }
}

fn probe_call(id: &str, name: &str, path: &str) -> ToolCall {
    ToolCall {
        id: id.to_owned(),
        name: name.to_owned(),
        args: json!({ "path": path }),
    }
}

/// One tool step followed by a final reply, returning the outcome and events.
fn run_calls(
    registry: &ToolRegistry,
    calls: Vec<ToolCall>,
    gate: &mut dyn PermissionGate,
    config: &ControllerConfig,
) -> (ControllerOutcome, Recorder) {
    let mut model = Scripted::new(vec![
        ModelReply::ToolCalls {
            text: String::new(),
            calls,
        },
        ModelReply::Final("Done.".to_owned()),
    ]);
    let mut sink = Recorder::default();
    let outcome = run(
        "s-parallel",
        1,
        "build",
        "Run the batch",
        &mut model,
        registry,
        gate,
        &mut sink,
        &mut NoDiagnostics,
        config,
    );
    (outcome, sink)
}

fn observation_ids(sink: &Recorder) -> Vec<String> {
    sink.events
        .iter()
        .filter_map(|event| match event {
            AgentEvent::Observation { call_id, .. } => Some(call_id.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn read_only_calls_in_one_step_overlap() {
    let probe = Arc::new(Probe::default());
    let mut registry = ToolRegistry::new();
    for name in ["workspace.read_file", "workspace.list_dir"] {
        registry.register(Box::new(ProbeRead {
            name,
            sleep: Duration::from_millis(150),
            probe: Arc::clone(&probe),
            cancel: None,
        }));
    }
    let started = Instant::now();
    let (outcome, sink) = run_calls(
        &registry,
        vec![
            probe_call("call-1", "workspace.read_file", "src/a.rs"),
            probe_call("call-2", "workspace.list_dir", "src"),
        ],
        &mut AllowAll,
        &ControllerConfig::default(),
    );
    let elapsed = started.elapsed();
    assert_eq!(outcome.reason, SealingReason::Final);
    assert_eq!(observation_ids(&sink).len(), 2);
    assert_eq!(probe.peak(), 2, "the two reads must be active together");
    assert!(
        elapsed < Duration::from_millis(280),
        "expected overlap, took {elapsed:?} for a 300ms serial sum"
    );
}

#[test]
fn a_mutating_call_is_a_barrier() {
    let probe = Arc::new(Probe::default());
    let mut registry = ToolRegistry::new();
    registry.register(Box::new(ProbeRead {
        name: "workspace.read_file",
        sleep: Duration::from_millis(80),
        probe: Arc::clone(&probe),
        cancel: None,
    }));
    registry.register(Box::new(ProbeFocus {
        probe: Arc::clone(&probe),
    }));
    registry.register(Box::new(ProbeRead {
        name: "workspace.list_dir",
        sleep: Duration::from_millis(80),
        probe: Arc::clone(&probe),
        cancel: None,
    }));
    let (outcome, _sink) = run_calls(
        &registry,
        vec![
            probe_call("call-1", "workspace.read_file", "src/a.rs"),
            ToolCall {
                id: "call-2".to_owned(),
                name: "workspace.setFocus".to_owned(),
                args: json!({ "target": "f" }),
            },
            probe_call("call-3", "workspace.list_dir", "src"),
        ],
        &mut AllowAll,
        &ControllerConfig::default(),
    );
    assert_eq!(outcome.reason, SealingReason::Final);
    assert_eq!(probe.peak(), 1, "the mutation is a barrier");
    assert_eq!(
        probe.lines(),
        vec![
            "read:start:call-1",
            "read:end:call-1",
            "focus:start:call-2",
            "focus:end:call-2",
            "read:start:call-3",
            "read:end:call-3",
        ]
    );
}

#[test]
fn observations_keep_provider_call_order() {
    let probe = Arc::new(Probe::default());
    let mut registry = ToolRegistry::new();
    for (name, sleep) in [
        ("workspace.read_file", 120),
        ("workspace.list_dir", 20),
        ("workspace.getFunction", 60),
    ] {
        registry.register(Box::new(ProbeRead {
            name,
            sleep: Duration::from_millis(sleep),
            probe: Arc::clone(&probe),
            cancel: None,
        }));
    }
    let (outcome, sink) = run_calls(
        &registry,
        vec![
            probe_call("call-1", "workspace.read_file", "src/a.rs"),
            probe_call("call-2", "workspace.list_dir", "src"),
            probe_call("call-3", "workspace.getFunction", "fn-a"),
        ],
        &mut AllowAll,
        &ControllerConfig::default(),
    );
    assert_eq!(outcome.reason, SealingReason::Final);
    assert_eq!(
        observation_ids(&sink),
        vec![
            "call-1".to_owned(),
            "call-2".to_owned(),
            "call-3".to_owned()
        ]
    );
    if std::thread::available_parallelism()
        .map(|count| count.get())
        .unwrap_or(1)
        > 1
    {
        assert_ne!(
            probe.finished(),
            vec!["call-1", "call-2", "call-3"],
            "handlers must finish out of order for the order assertion to matter"
        );
    }
}

#[test]
fn cancelled_batch_joins_started_calls() {
    let cancel = CancelToken::new();
    let probe = Arc::new(Probe::default());
    let mut registry = ToolRegistry::new();
    registry.register(Box::new(ProbeRead {
        name: "workspace.read_file",
        sleep: Duration::from_millis(100),
        probe: Arc::clone(&probe),
        cancel: None,
    }));
    registry.register(Box::new(ProbeRead {
        name: "workspace.list_dir",
        sleep: Duration::from_millis(20),
        probe: Arc::clone(&probe),
        cancel: Some(cancel.clone()),
    }));
    registry.register(Box::new(ProbeFocus {
        probe: Arc::clone(&probe),
    }));
    let config = ControllerConfig {
        cancel: cancel.clone(),
        ..ControllerConfig::default()
    };
    let (outcome, sink) = run_calls(
        &registry,
        vec![
            probe_call("call-1", "workspace.read_file", "src/a.rs"),
            probe_call("call-2", "workspace.list_dir", "src"),
            ToolCall {
                id: "call-3".to_owned(),
                name: "workspace.setFocus".to_owned(),
                args: json!({ "target": "f" }),
            },
        ],
        &mut AllowAll,
        &config,
    );
    assert_eq!(outcome.reason, SealingReason::Cancelled);
    assert_eq!(
        observation_ids(&sink),
        vec!["call-1".to_owned(), "call-2".to_owned()]
    );
    let finished = probe.finished();
    assert!(finished.contains(&"call-1".to_owned()));
    assert!(finished.contains(&"call-2".to_owned()));
    assert!(
        !finished.contains(&"call-3".to_owned()),
        "the unstarted call must not run"
    );
    assert!(matches!(
        sink.events.last(),
        Some(AgentEvent::ScopeSealed { reason }) if reason == "cancelled"
    ));
}

#[test]
fn ask_permission_calls_stay_serial() {
    struct AlwaysAsk;
    impl PermissionGate for AlwaysAsk {
        fn check(&self, _call: &ToolCall) -> Effect {
            Effect::Ask
        }
        fn ask(&mut self, _call: &ToolCall) -> PermissionReply {
            PermissionReply::Once
        }
        fn remember(&mut self, _call: &ToolCall) {}
    }
    let probe = Arc::new(Probe::default());
    let mut registry = ToolRegistry::new();
    registry.register(Box::new(ProbeRead {
        name: "workspace.read_file",
        sleep: Duration::from_millis(40),
        probe: Arc::clone(&probe),
        cancel: None,
    }));
    let (outcome, sink) = run_calls(
        &registry,
        vec![
            probe_call("call-1", "workspace.read_file", "src/a.rs"),
            probe_call("call-2", "workspace.read_file", "src/b.rs"),
        ],
        &mut AlwaysAsk,
        &ControllerConfig::default(),
    );
    assert_eq!(outcome.reason, SealingReason::Final);
    assert_eq!(probe.peak(), 1, "a prompt keeps the call serial");
    let asked = sink
        .events
        .iter()
        .filter(|event| matches!(event, AgentEvent::PermissionAsked { .. }))
        .count();
    assert_eq!(asked, 2);
}

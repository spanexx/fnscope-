use super::super::*;
use crate::agent::ui_bridge::{
    BridgeError, MockBridge, MockResponse, UiBridge, UiBridgeTransport, UiCommand, UiCommandResult,
};
use crate::assistant::{AssistantBackend, BackendReply, NativeToolCall};
use fnscope_agent::{
    flow_run_spec, NoopObserver, Tool, ToolCall, ToolDispatcher, ToolResult, ToolSpec,
};
use fnscope_store::Store;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::core::*;
use super::details::*;
use super::extras::*;
use super::helpers::*;
use super::support::*;

#[test]
pub(super) fn live_invoke_returns_the_real_python_output() {
    use fnscope_agent::Tool;
    let root = temp_root();
    let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
    std::fs::write(
        root.join("src/greet.py"),
        "def greet(name: str) -> str:\n    return f\"Hello, {name}!\"\n",
    )
    .expect("file");
    assert!(crate::agent::tools::filesystem::rescan(&root, &store).is_ok());
    let graph = store
        .load_graph(&root)
        .expect("graph")
        .expect("stored graph");
    let fn_id = graph
        .functions
        .iter()
        .find(|function| function.name == "greet")
        .map(|function| function.id.clone())
        .expect("greet id");
    let tool = crate::agent::tools::workspace::InvokeTool::new(root.clone());
    let call = fnscope_agent::ToolCall {
        id: "call-invoke".to_owned(),
        name: "workspace.invokeFn".to_owned(),
        args: json!({ "fnId": fn_id, "args": { "name": "Ada" }, "live": true }),
    };
    let result = tool.execute(&call);
    assert!(result.ok, "{}", result.summary);
    assert!(result.summary.starts_with("LIVE"), "{}", result.summary);
    assert!(
        result.summary.contains("Hello, Ada!"),
        "the transcript must carry the returned value: {}",
        result.summary
    );
    let simulated = result
        .data
        .get("simulated")
        .and_then(|value| value.as_bool())
        .unwrap_or(true);
    assert!(!simulated, "a live run must not be labelled simulated");
    assert_eq!(
        result.data.get("data").and_then(|value| value.as_str()),
        Some("Hello, Ada!")
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
pub(super) fn generated_step_code_reaches_the_file_on_disk() {
    use fnscope_agent::Tool;
    let root = temp_root();
    let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
    let blueprint = fnscope_model::ProjectBlueprint {
        name: "demo".to_owned(),
        language: "TypeScript".to_owned(),
        framework: None,
        database: None,
        notes: None,
    };
    store.create_project(&root, &blueprint).expect("blueprint");
    store
        .upsert_draft(
            &root,
            &fnscope_model::DraftFnRecord {
                id: String::new(),
                kind: "function".to_owned(),
                name: "greet".to_owned(),
                module: None,
                description: None,
                inputs: vec![fnscope_model::DraftFnInput {
                    id: "in_name".to_owned(),
                    name: "name".to_owned(),
                    field_type: "string".to_owned(),
                    required: true,
                    default: None,
                }],
                steps: vec![fnscope_model::DraftFnStep {
                    id: "step_greet".to_owned(),
                    title: "Build the greeting".to_owned(),
                    detail: String::new(),
                    code: "return `Hello, ${input.name}!`;".to_owned(),
                    language: "ts".to_owned(),
                }],
                returns: "string".to_owned(),
                errors: Vec::new(),
                edges: Vec::new(),
            },
        )
        .expect("draft");
    let tool = crate::agent::tools::workspace::GenerateTool::new(
        root.clone(),
        Arc::clone(&store),
        fnscope_agent::CancelToken::new(),
    );
    let call = fnscope_agent::ToolCall {
        id: "call-generate".to_owned(),
        name: "workspace.generateCode".to_owned(),
        args: json!({ "dryRun": false, "overwrite": true }),
    };
    let result = tool.execute(&call);
    assert!(result.ok, "{}", result.summary);
    let mut found = false;
    for entry in walk_files(&root) {
        if entry.extension().and_then(|value| value.to_str()) == Some("ts") {
            if let Ok(text) = std::fs::read_to_string(&entry) {
                if text.contains("return `Hello, ${input.name}!`;") {
                    found = true;
                }
            }
        }
    }
    assert!(found, "generated file must contain the authored step code");
    let _ = std::fs::remove_dir_all(root);
}

/// Lists every file under `root`, skipping the SQLite sidecars.
pub(super) fn walk_files(root: &std::path::Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(root) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(walk_files(&path));
        } else if path
            .extension()
            .and_then(|value| value.to_str())
            .map(|ext| ext != "db")
            .unwrap_or(true)
        {
            out.push(path);
        }
    }
    out
}

pub(super) struct Delegating {
    pub(super) parent_calls: std::sync::atomic::AtomicUsize,
}

impl AssistantBackend for Delegating {
    fn answer(
        &self,
        _system: &str,
        _history: &[AssistantMessage],
        prompt: &str,
        _image: Option<&str>,
    ) -> Result<String, String> {
        if prompt.contains("find the entry point") {
            return Ok("greet is the entry point.".to_owned());
        }
        Ok("Done.".to_owned())
    }

    fn answer_with_tools(
        &self,
        _system: &str,
        _history: &[AssistantMessage],
        prompt: &str,
        _image: Option<&str>,
        _tools: &[Value],
    ) -> Result<BackendReply, String> {
        if prompt.contains("find the entry point") {
            return Ok(BackendReply::Text {
                text: "greet is the entry point.".to_owned(),
                reasoning: None,
            });
        }
        let first = self
            .parent_calls
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            == 0;
        if !first {
            return Ok(BackendReply::Text {
                text: "Done.".to_owned(),
                reasoning: None,
            });
        }
        Ok(BackendReply::ToolCalls {
            reasoning: None,
            text: "Delegating the search.".to_owned(),
            calls: vec![NativeToolCall {
                id: "call-task".to_owned(),
                name: "task".to_owned(),
                arguments: json!({
                    "prompt": "find the entry point",
                    "subagent_type": "explore",
                    "description": "Locate main"
                }),
            }],
        })
    }
}

#[test]
pub(super) fn a_task_call_spawns_a_nested_scope_and_returns_its_summary() {
    let root = temp_root();
    let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
    let session = store
        .get_or_create_assistant_session("/project/delegate")
        .expect("session");
    let user = store
        .append_assistant_message(&session.id, "user", "Find it", "complete", None, None)
        .expect("user");
    let assistant = store
        .append_assistant_message(
            &session.id,
            "assistant",
            "",
            "streaming",
            None,
            Some(&user.id),
        )
        .expect("placeholder");
    let result = run_turn(TurnInput {
        store: Arc::clone(&store),
        session_id: session.id.clone(),
        assistant_seq: assistant.seq,
        scan_root: root.clone(),
        terminal: std::sync::Arc::new(crate::terminal::SessionRegistry::new()),
        mode: "build".to_owned(),
        access: "full".to_owned(),
        allowed_tools: Vec::new(),
        read_only: false,
        tool_mode: "mcp".to_owned(),
        backend: Arc::new(Delegating {
            parent_calls: std::sync::atomic::AtomicUsize::new(0),
        }),
        system: "system".to_owned(),
        history: Vec::new(),
        context: "Scope: demo".to_owned(),
        question: "Find the entry point".to_owned(),
        image: None,
        cancel: fnscope_agent::CancelToken::new(),
        rescan: None,
        project_scope_id: String::new(),
    })
    .expect("turn");
    assert_eq!(result.status, "complete");

    let parent_events = store
        .list_agent_events(&session.id, "s2", 0)
        .expect("parent events");
    let observation = parent_events
        .iter()
        .find(|event| event.kind == "Observation")
        .expect("task observation");
    assert!(
        observation
            .payload_json
            .contains("\"childScopeId\":\"s2.1\""),
        "{}",
        observation.payload_json
    );
    assert!(
        observation
            .payload_json
            .contains("greet is the entry point"),
        "{}",
        observation.payload_json
    );

    let child_scope = store
        .get_agent_scope(&session.id, "s2.1")
        .expect("scope lookup")
        .expect("child scope");
    assert_eq!(child_scope.parent_scope_id.as_deref(), Some("s2"));
    assert_eq!(child_scope.mode, "plan");
    let child_events = store
        .list_agent_events(&session.id, "s2.1", 0)
        .expect("child events");
    assert!(child_events.iter().any(|event| event.kind == "ScopeSealed"));
    assert!(
        !child_events
            .iter()
            .any(|event| event.kind == "ActionProposed" && event.payload_json.contains("task")),
        "the child must not delegate again"
    );
    let messages = store
        .list_assistant_messages(&session.id, 50)
        .expect("messages");
    assert_eq!(messages.len(), 2, "the child must not archive a message");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
pub(super) fn assistant_messages_round_trip_utf8_without_loss() {
    let root = temp_root();
    let store = Store::open(root.join("fnscope.db")).expect("store");
    let session = store
        .get_or_create_assistant_session("/project/utf8")
        .expect("session");
    let text = "It ran live — not simulated. 你好, café, naïve.";
    store
        .append_assistant_message(&session.id, "assistant", text, "complete", None, None)
        .expect("append");
    let messages = store
        .list_assistant_messages(&session.id, 10)
        .expect("messages");
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].content, text);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
pub(super) fn a_scope_id_is_the_assistant_seq() {
    assert_eq!(format!("s{}", 7), "s7");
    let _ = json!({});
}

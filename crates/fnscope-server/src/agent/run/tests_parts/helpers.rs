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
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::core::*;
use super::details::*;
use super::extras::*;
use super::runtime::*;
use super::support::*;

#[test]
pub(super) fn native_tool_calls_for_blueprint_are_validated_and_executed_without_a_fence() {
    struct Native {
        calls: std::sync::atomic::AtomicUsize,
    }
    impl AssistantBackend for Native {
        fn answer(
            &self,
            _system: &str,
            _history: &[AssistantMessage],
            _prompt: &str,
            _image: Option<&str>,
        ) -> Result<String, String> {
            Err("native path should be used".to_owned())
        }

        fn answer_with_tools(
            &self,
            _system: &str,
            _history: &[AssistantMessage],
            _prompt: &str,
            _image: Option<&str>,
            _tools: &[Value],
        ) -> Result<BackendReply, String> {
            let phase = self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if phase == 0 {
                return Ok(BackendReply::ToolCalls {
                    reasoning: None,
                    text:
                        "1. Load the blueprint tools\n2. Create the schema and draft\n3. Generate"
                            .to_owned(),
                    calls: vec![NativeToolCall {
                        id: "call-discover".to_owned(),
                        name: "tools.discover".to_owned(),
                        arguments: json!({ "tools": [
                            "blueprint.upsertSchema",
                            "blueprint.upsertDraft",
                            "workspace.generateCode"
                        ]}),
                    }],
                });
            }
            if phase > 1 {
                return Ok(BackendReply::Text {
                    text: "Done.".to_owned(),
                    reasoning: None,
                });
            }
            Ok(BackendReply::ToolCalls {
                reasoning: None,
                text: "Creating the schema, draft and code.".to_owned(),
                calls: vec![
                    NativeToolCall {
                        id: "call-schema".to_owned(),
                        name: "blueprint.upsertSchema".to_owned(),
                        arguments: json!({
                            "schema": {
                                "name": "User",
                                "fields": [
                                    { "name": "id", "fieldType": "string", "required": true },
                                    { "name": "name", "fieldType": "string", "required": true },
                                    { "name": "email", "fieldType": "string", "required": true }
                                ]
                            }
                        }),
                    },
                    NativeToolCall {
                        id: "call-draft".to_owned(),
                        name: "blueprint.upsertDraft".to_owned(),
                        arguments: json!({
                            "draft": {
                                "name": "greet",
                                "kind": "function",
                                "inputs": [{ "name": "name", "fieldType": "string", "required": true }],
                                "steps": [{ "title": "Build the greeting" }],
                                "returns": "string",
                                "errors": [],
                                "edges": []
                            }
                        }),
                    },
                    NativeToolCall {
                        id: "call-code".to_owned(),
                        name: "workspace.generateCode".to_owned(),
                        arguments: json!({ "dryRun": false }),
                    },
                ],
            })
        }
    }

    let root = temp_root();
    let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
    store
        .create_project(
            &root,
            &fnscope_model::ProjectBlueprint {
                name: "demo".to_owned(),
                language: "TypeScript".to_owned(),
                framework: None,
                database: None,
                notes: None,
            },
        )
        .expect("project");
    let session = store
        .get_or_create_assistant_session("/project/native")
        .expect("session");
    let user = store
        .append_assistant_message(&session.id, "user", "Build it", "complete", None, None)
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
        backend: Arc::new(Native {
            calls: std::sync::atomic::AtomicUsize::new(0),
        }),
        system: "system".to_owned(),
        history: Vec::new(),
        context: "Scope: demo".to_owned(),
        question: "Create a User schema and greet function".to_owned(),
        image: None,
        cancel: fnscope_agent::CancelToken::new(),
        rescan: None,
        project_scope_id: String::new(),
    })
    .expect("turn");
    assert_eq!(result.status, "complete");
    let schemas = store.list_schemas(&root).expect("schemas");
    assert!(schemas.iter().any(|schema| schema.name == "User"));
    let drafts = store.list_drafts(&root).expect("drafts");
    assert!(drafts.iter().any(|draft| draft.name == "greet"));
    let search =
        crate::agent::tools::graph::SearchFunctionsTool::new(root.clone(), Arc::clone(&store))
            .execute(&fnscope_agent::ToolCall {
                id: "call-search".to_owned(),
                name: "workspace.searchFunctions".to_owned(),
                args: json!({ "query": "greet" }),
            });
    assert!(search.ok, "{}", search.summary);
    assert!(
        search.data["functions"]
            .as_array()
            .is_some_and(|items| !items.is_empty()),
        "generated greet must be searchable: {}",
        search.data
    );
    let events = store
        .list_agent_events(&session.id, "s2", 0)
        .expect("events");
    assert_eq!(
        events
            .iter()
            .filter(|event| event.kind == "ActionProposed")
            .count(),
        4
    );
    assert!(events.iter().any(|event| event.kind == "ActionStarted"));
    assert!(!events.iter().any(|event| {
        event.kind == "ActionFailed" && event.payload_json.contains("blueprint.upsert")
    }));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
pub(super) fn limited_access_without_a_live_ui_fails_closed_without_persisting_a_prompt() {
    let _lock = crate::agent::stream::test_sse_lock();
    let root = temp_root();
    let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
    let session = store
        .get_or_create_assistant_session("/project/limited")
        .expect("session");
    assert!(!crate::agent::stream::has_live_sse_client(&session.id));
    let user = store
        .append_assistant_message(&session.id, "user", "Write a file", "complete", None, None)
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
    let backend = Arc::new(Scripted {
        replies: Mutex::new(vec![
            ScriptedReply::Calls(
                "Loading the tool.".to_owned(),
                vec![NativeToolCall {
                    id: "call-discover".to_owned(),
                    name: "tools.discover".to_owned(),
                    arguments: json!({ "tools": ["workspace.write_file"] }),
                }],
            ),
            ScriptedReply::Calls(
                "Writing.".to_owned(),
                vec![NativeToolCall {
                    id: "call-limited-write".to_owned(),
                    name: "workspace.write_file".to_owned(),
                    arguments: json!({ "path": "src/blocked.ts", "content": "x" }),
                }],
            ),
            ScriptedReply::Text("The write was not approved.".to_owned()),
        ]),
    });
    let started = std::time::Instant::now();
    let result = run_turn(TurnInput {
        store: Arc::clone(&store),
        session_id: session.id.clone(),
        assistant_seq: assistant.seq,
        scan_root: root.clone(),
        terminal: std::sync::Arc::new(crate::terminal::SessionRegistry::new()),
        mode: "build".to_owned(),
        access: "limited".to_owned(),
        allowed_tools: Vec::new(),
        read_only: false,
        tool_mode: "mcp".to_owned(),
        backend,
        system: "system".to_owned(),
        history: Vec::new(),
        context: "Scope: demo".to_owned(),
        question: "Write src/blocked.ts".to_owned(),
        image: None,
        cancel: fnscope_agent::CancelToken::new(),
        rescan: None,
        project_scope_id: String::new(),
    })
    .expect("turn");
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "fail closed must not wait for the 600s approval timeout"
    );
    assert_eq!(result.status, "complete");
    assert_eq!(result.reason, "final");
    assert_eq!(result.answer, "The write was not approved.");
    assert!(!root.join("src/blocked.ts").exists());

    let events = store
        .list_agent_events(&session.id, "s2", 0)
        .expect("events");
    assert!(
        events.iter().any(|event| {
            event.kind == "ActionFailed"
                && event
                    .payload_json
                    .contains("approval requires an attached UI stream")
        }),
        "{}",
        events
            .iter()
            .map(|event| format!("{} {}", event.kind, event.payload_json))
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert!(
        events
            .iter()
            .all(|event| event.kind != "PermissionAsked" && event.kind != "PermissionReplied"),
        "an unanswerable prompt must not be persisted: {}",
        events
            .iter()
            .map(|event| format!("{} {}", event.kind, event.payload_json))
            .collect::<Vec<_>>()
            .join("\n")
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
pub(super) fn plan_mode_denies_a_server_mutation() {
    let root = temp_root();
    let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
    let session = store
        .get_or_create_assistant_session("/project/plan")
        .expect("session");
    let user = store
        .append_assistant_message(&session.id, "user", "Delete", "complete", None, None)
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
    let backend = Arc::new(Scripted {
        replies: Mutex::new(vec![
            ScriptedReply::Calls(
                "Loading the tool.".to_owned(),
                vec![NativeToolCall {
                    id: "call-discover".to_owned(),
                    name: "tools.discover".to_owned(),
                    arguments: json!({ "tools": ["blueprint.deleteSchema"] }),
                }],
            ),
            ScriptedReply::Calls(
                "Deleting.".to_owned(),
                vec![NativeToolCall {
                    id: "call-delete".to_owned(),
                    name: "blueprint.deleteSchema".to_owned(),
                    arguments: json!({ "schemaId": "s1" }),
                }],
            ),
            ScriptedReply::Text("I did not delete it in plan mode.".to_owned()),
        ]),
    });
    let result = run_turn(TurnInput {
        store: Arc::clone(&store),
        session_id: session.id.clone(),
        assistant_seq: assistant.seq,
        scan_root: root.clone(),
        terminal: std::sync::Arc::new(crate::terminal::SessionRegistry::new()),
        mode: "plan".to_owned(),
        access: "full".to_owned(),
        allowed_tools: Vec::new(),
        read_only: false,
        tool_mode: "mcp".to_owned(),
        backend,
        system: "system".to_owned(),
        history: Vec::new(),
        context: "Scope: demo".to_owned(),
        question: "Delete the schema".to_owned(),
        image: None,
        cancel: fnscope_agent::CancelToken::new(),
        rescan: None,
        project_scope_id: String::new(),
    })
    .expect("turn");
    assert_eq!(result.answer, "I did not delete it in plan mode.");
    let events = store
        .list_agent_events(&session.id, "s2", 0)
        .expect("events");
    assert!(
        events.iter().any(|event| {
            event.kind == "ActionFailed" && event.payload_json.contains("permission denied")
        }),
        "{}",
        events
            .iter()
            .map(|event| format!("{} {}", event.kind, event.payload_json))
            .collect::<Vec<_>>()
            .join("\n")
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
pub(super) fn write_file_then_rescan_sees_the_new_function() {
    use fnscope_agent::Tool;
    let root = temp_root();
    let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
    let tool = WriteFileTool::new(root.clone(), Arc::clone(&store));
    let call = fnscope_agent::ToolCall {
        id: "call-write".to_owned(),
        name: "workspace.write_file".to_owned(),
        args: json!({
            "path": "src/greet.py",
            "content": "def greet(name):\n    return f\"Hello, {name}!\"\n"
        }),
    };
    let result = tool.execute(&call);
    assert!(result.ok, "{}", result.summary);
    assert!(result.summary.contains("rescanned"), "{}", result.summary);
    let graph = store
        .load_graph(&root)
        .expect("graph")
        .expect("stored graph");
    assert!(
        graph
            .functions
            .iter()
            .any(|function| function.name == "greet"),
        "rescan must see greet"
    );
    let _ = std::fs::remove_dir_all(root);
}

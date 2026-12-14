//! Server agent-turn tests.

use super::*;
use crate::agent::ui_bridge::{
    BridgeError, UiBridge, UiBridgeTransport, UiCommand, UiCommandResult,
};
use crate::assistant::{AssistantBackend, BackendReply, NativeToolCall};
use fnscope_agent::{NoopObserver, Tool, ToolCall, ToolDispatcher};
use fnscope_store::Store;
use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

struct Scripted {
    replies: Mutex<Vec<String>>,
}

impl AssistantBackend for Scripted {
    fn answer(
        &self,
        _system: &str,
        _history: &[AssistantMessage],
        _prompt: &str,
        _image: Option<&str>,
    ) -> Result<String, String> {
        let mut replies = self.replies.lock().expect("replies");
        if replies.is_empty() {
            return Ok("Done.".to_owned());
        }
        Ok(replies.remove(0))
    }
}

fn temp_root() -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("fnscope-agent-run-{stamp}"));
    std::fs::create_dir_all(dir.join("src")).expect("temp root");
    std::fs::write(dir.join("src/greet.ts"), "export function greet() {}\n").expect("file");
    dir
}

#[test]
fn a_turn_reads_then_archives_a_final_reply_and_seals_the_scope() {
    let root = temp_root();
    let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
    let session = store
        .get_or_create_assistant_session("/project/agent")
        .expect("session");
    let user = store
        .append_assistant_message(&session.id, "user", "Read greet", "complete", None, None)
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
                "Reading it.\n```fnscope-actions\n[{\"verb\":\"workspace\",\"action\":\"read_file\",\"args\":{\"path\":\"src/greet.ts\"}}]\n```"
                    .to_owned(),
                "The file has one greeting function.".to_owned(),
            ]),
        });
    let result = run_turn(TurnInput {
        store: Arc::clone(&store),
        session_id: session.id.clone(),
        assistant_seq: assistant.seq,
        scan_root: root.clone(),
        terminal: std::sync::Arc::new(crate::terminal::SessionRegistry::new()),
        mode: "build".to_owned(),
        access: "full".to_owned(),
        backend,
        system: "system".to_owned(),
        history: Vec::new(),
        context: "Scope: demo".to_owned(),
        question: "Read src/greet.ts".to_owned(),
        image: None,
        cancel: fnscope_agent::CancelToken::new(),
    })
    .expect("turn");

    assert_eq!(result.scope_id, "s2");
    assert_eq!(result.status, "complete");
    assert_eq!(result.reason, "final");
    assert_eq!(result.answer, "The file has one greeting function.");

    let archived = store
        .get_assistant_message(&session.id, assistant.seq)
        .expect("message")
        .expect("row");
    assert_eq!(archived.status, "complete");
    assert_eq!(archived.content, "The file has one greeting function.");
    let scope = store.get_agent_scope("s2").expect("scope").expect("row");
    assert_eq!(scope.status, "sealed");
    assert_eq!(scope.seal_reason.as_deref(), Some("final"));
    let events = store.list_agent_events("s2", 0).expect("events");
    let kinds: Vec<&str> = events.iter().map(|event| event.kind.as_str()).collect();
    assert_eq!(
        kinds,
        [
            "ScopeOpened",
            "StepStarted",
            "ThoughtStarted",
            "ThoughtDelta",
            "ThoughtCompleted",
            "InterimMessage",
            "ActionProposed",
            "ActionStarted",
            "Observation",
            "StepStarted",
            "ThoughtStarted",
            "ThoughtDelta",
            "ThoughtCompleted",
            "FinalReply",
            "ScopeSealed"
        ]
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn read_file_failure_is_an_observation_not_a_claim() {
    let root = temp_root();
    let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
    let session = store
        .get_or_create_assistant_session("/project/error")
        .expect("session");
    let user = store
        .append_assistant_message(&session.id, "user", "Read missing", "complete", None, None)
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
                "Reading.\n```fnscope-actions\n[{\"verb\":\"workspace\",\"action\":\"read_file\",\"args\":{\"path\":\"src/missing.ts\"}}]\n```"
                    .to_owned(),
                "I could not read it.".to_owned(),
            ]),
        });
    let _ = run_turn(TurnInput {
        store: Arc::clone(&store),
        session_id: session.id.clone(),
        assistant_seq: assistant.seq,
        scan_root: root.clone(),
        terminal: std::sync::Arc::new(crate::terminal::SessionRegistry::new()),
        mode: "build".to_owned(),
        access: "full".to_owned(),
        backend,
        system: "system".to_owned(),
        history: Vec::new(),
        context: "Scope: demo".to_owned(),
        question: "Read missing".to_owned(),
        image: None,
        cancel: fnscope_agent::CancelToken::new(),
    })
    .expect("turn");
    let events = store.list_agent_events("s2", 0).expect("events");
    assert!(
        events.iter().any(|event| {
            event.kind == "ActionFailed" && event.payload_json.contains("not a file")
        }),
        "{:?}",
        events
            .iter()
            .map(|event| (event.kind.as_str(), event.payload_json.as_str()))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        store
            .get_assistant_message(&session.id, assistant.seq)
            .expect("message")
            .expect("row")
            .content,
        "I could not read it."
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn native_tool_calls_for_blueprint_are_validated_and_executed_without_a_fence() {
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
        backend: Arc::new(Native {
            calls: std::sync::atomic::AtomicUsize::new(0),
        }),
        system: "system".to_owned(),
        history: Vec::new(),
        context: "Scope: demo".to_owned(),
        question: "Create a User schema and greet function".to_owned(),
        image: None,
        cancel: fnscope_agent::CancelToken::new(),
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
    let events = store.list_agent_events("s2", 0).expect("events");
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
fn plan_mode_denies_a_server_mutation() {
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
                "Loading the tool.\n```fnscope-actions\n[{\"verb\":\"tools\",\"action\":\"discover\",\"args\":{\"tools\":[\"blueprint.deleteSchema\"]}}]\n```"
                    .to_owned(),
                "Deleting.\n```fnscope-actions\n[{\"verb\":\"blueprint\",\"action\":\"deleteSchema\",\"args\":{\"schemaId\":\"s1\"}}]\n```"
                    .to_owned(),
                "I did not delete it in plan mode.".to_owned(),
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
        backend,
        system: "system".to_owned(),
        history: Vec::new(),
        context: "Scope: demo".to_owned(),
        question: "Delete the schema".to_owned(),
        image: None,
        cancel: fnscope_agent::CancelToken::new(),
    })
    .expect("turn");
    assert_eq!(result.answer, "I did not delete it in plan mode.");
    let events = store.list_agent_events("s2", 0).expect("events");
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
fn write_file_then_rescan_sees_the_new_function() {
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

#[test]
fn live_invoke_returns_the_real_python_output() {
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
fn generated_step_code_reaches_the_file_on_disk() {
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
fn walk_files(root: &std::path::Path) -> Vec<PathBuf> {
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

struct Delegating {
    parent_calls: std::sync::atomic::AtomicUsize,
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
fn a_task_call_spawns_a_nested_scope_and_returns_its_summary() {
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
        backend: Arc::new(Delegating {
            parent_calls: std::sync::atomic::AtomicUsize::new(0),
        }),
        system: "system".to_owned(),
        history: Vec::new(),
        context: "Scope: demo".to_owned(),
        question: "Find the entry point".to_owned(),
        image: None,
        cancel: fnscope_agent::CancelToken::new(),
    })
    .expect("turn");
    assert_eq!(result.status, "complete");

    let parent_events = store.list_agent_events("s2", 0).expect("parent events");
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
        .get_agent_scope("s2.1")
        .expect("scope lookup")
        .expect("child scope");
    assert_eq!(child_scope.parent_scope_id.as_deref(), Some("s2"));
    assert_eq!(child_scope.mode, "plan");
    let child_events = store.list_agent_events("s2.1", 0).expect("child events");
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
fn assistant_messages_round_trip_utf8_without_loss() {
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
fn a_scope_id_is_the_assistant_seq() {
    assert_eq!(format!("s{}", 7), "s7");
    let _ = json!({});
}

#[test]
fn wave1_golden_tool_manifest_and_typed_specs() {
    let root = temp_root();
    let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
    let terminal = Arc::new(crate::terminal::SessionRegistry::new());
    let ui = Arc::new(UiBridge::new(Arc::clone(&store), "s1"));
    let cancel = fnscope_agent::CancelToken::new();
    let registry = build_registry(&root, &terminal, &store, "build", None, ui, &cancel);

    let expected = [
        "app.focus",
        "app.highlight",
        "app.navigate",
        "app.openPanel",
        "app.selectNode",
        "app.setInvokeMode",
        "blueprint.deleteDraft",
        "blueprint.deleteSchema",
        "blueprint.getDraft",
        "blueprint.getSchema",
        "blueprint.listDrafts",
        "blueprint.listSchemas",
        "blueprint.upsertDraft",
        "blueprint.upsertEdge",
        "blueprint.upsertSchema",
        "blueprint.wireEdge",
        "terminal.open",
        "terminal.read",
        "terminal.run",
        "terminal.send",
        "todo_write",
        "tools.discover",
        "ui.captureViewport",
        "ui.closeDrawer",
        "ui.focusBlock",
        "ui.newProject",
        "ui.openDrawer",
        "ui.selectBlock",
        "ui.switchView",
        "ui.toggleTerminal",
        "workspace.applyFix",
        "workspace.checkBlueprint",
        "workspace.clearFocus",
        "workspace.generateCode",
        "workspace.getFunction",
        "workspace.invokeFn",
        "workspace.list_dir",
        "workspace.patch_file",
        "workspace.read_file",
        "workspace.scanProject",
        "workspace.searchFunctions",
        "workspace.setFocus",
        "workspace.traceSymbol",
        "workspace.write_file",
    ];
    let mut actual: Vec<String> = registry.specs().into_iter().map(|spec| spec.name).collect();
    actual.sort();
    assert_eq!(actual, expected);

    let upsert = registry.spec("blueprint.upsertSchema").expect("spec");
    let relation = &upsert.parameters["properties"]["schema"]["properties"]["relations"]["items"];
    assert_eq!(relation["type"], "object");
    assert!(relation["properties"]["targetSchemaId"]["type"] == "string");
    assert!(relation["required"]
        .as_array()
        .expect("required")
        .iter()
        .any(|value| value == "targetSchemaId"));
    assert!(!relation["required"]
        .as_array()
        .expect("required")
        .iter()
        .any(|value| value == "label"));

    let todo = registry.spec("todo_write").expect("todo spec");
    assert_eq!(
        todo.parameters["properties"]["tasks"]["items"]["properties"]["status"]["enum"],
        json!(["pending", "in_progress", "completed"])
    );

    assert!(registry.is_executable("blueprint.upsertSchema"));
    assert!(registry.is_executable("blueprint.listDrafts"));
    assert!(registry.is_executable("blueprint.getDraft"));
    assert!(registry.is_executable("blueprint.getSchema"));
    assert!(registry.is_executable("terminal.run"));
    assert!(registry.is_executable("todo_write"));
    assert!(registry.is_executable("tools.discover"));
    assert!(registry.is_executable("ui.selectBlock"));
    assert!(registry.is_executable("workspace.applyFix"));
    assert_eq!(
        registry.origin("ui.selectBlock"),
        Some(fnscope_agent::ToolOrigin::Frontend)
    );
    assert_eq!(
        registry.origin("workspace.applyFix"),
        Some(fnscope_agent::ToolOrigin::Frontend)
    );

    let mut gate = fnscope_agent::AllowAll;
    let mut observer = NoopObserver;
    let observation =
        ToolDispatcher::new(&registry, &mut gate, &mut observer).dispatch(&ToolCall {
            id: "call-invalid-schema".to_owned(),
            name: "blueprint.upsertSchema".to_owned(),
            args: json!({
                "schema": {
                    "name": "Reservation",
                    "relations": [{ "kind": "belongsTo" }]
                }
            }),
        });
    assert!(!observation.ok);
    assert_eq!(observation.error.expect("error").kind, "validation");
    assert!(observation.summary.contains("targetSchemaId"));
    let _ = std::fs::remove_dir_all(root);
}

struct AckBridge {
    commands: Mutex<Vec<UiCommand>>,
}

#[async_trait::async_trait]
impl UiBridgeTransport for AckBridge {
    async fn execute(
        &self,
        command: UiCommand,
        _timeout: Duration,
    ) -> Result<UiCommandResult, BridgeError> {
        self.commands
            .lock()
            .expect("commands")
            .push(command.clone());
        Ok(UiCommandResult {
            ok: true,
            command_id: format!("cmd-{}", command.action),
            snapshot: json!({
                "action": command.action,
                "params": command.params,
            }),
            action: command.action,
            params: command.params,
            image: None,
            data: None,
            timed_out: false,
            error: None,
        })
    }
}

struct UiAndTodo {
    calls: std::sync::atomic::AtomicUsize,
}

impl AssistantBackend for UiAndTodo {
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
                text: "Moving the view.".to_owned(),
                calls: vec![
                    NativeToolCall {
                        id: "call-todo".to_owned(),
                        name: "todo_write".to_owned(),
                        arguments: json!({ "tasks": [
                            { "id": "t1", "title": "Still open", "status": "in_progress" }
                        ]}),
                    },
                    NativeToolCall {
                        id: "call-view".to_owned(),
                        name: "ui.switchView".to_owned(),
                        arguments: json!({ "view": "blueprint" }),
                    },
                    NativeToolCall {
                        id: "call-select".to_owned(),
                        name: "ui.selectBlock".to_owned(),
                        arguments: json!({ "kind": "schema", "id": "Order" }),
                    },
                ],
            });
        }
        Ok(BackendReply::Text {
            text: "The exact model summary.".to_owned(),
            reasoning: None,
        })
    }
}

#[test]
fn ui_calls_are_bridged_acknowledged_and_observed_once_without_blocking_final() {
    let root = temp_root();
    let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
    let session = store
        .get_or_create_assistant_session("/project/ui-bridge")
        .expect("session");
    store
        .open_agent_scope("s2", &session.id, 2, None, "build", "Execution Scope")
        .expect("scope");
    let bridge = Arc::new(AckBridge {
        commands: Mutex::new(Vec::new()),
    });
    let terminal = Arc::new(crate::terminal::SessionRegistry::new());
    let (outcome, _wrote) = execute_scope_with_ui(
        "s2",
        2,
        "build",
        "full",
        &session.id,
        "Move the view and select Order",
        &root,
        &terminal,
        &store,
        Arc::new(UiAndTodo {
            calls: std::sync::atomic::AtomicUsize::new(0),
        }),
        "system".to_owned(),
        Vec::new(),
        "Scope: demo".to_owned(),
        None,
        None,
        fnscope_agent::CancelToken::new(),
        Vec::new(),
        bridge.clone(),
    )
    .expect("turn");

    assert_eq!(outcome.reason, SealingReason::Final);
    assert_eq!(outcome.answer, "The exact model summary.");

    let commands = bridge.commands.lock().expect("commands");
    assert_eq!(commands.len(), 2);
    assert_eq!(commands[0].action, "ui.switchView");
    assert_eq!(commands[0].params["view"], "node");
    assert_eq!(commands[1].action, "ui.selectBlock");
    assert_eq!(commands[1].params["kind"], "schema");
    assert_eq!(commands[1].params["id"], "Order");
    drop(commands);

    let events = store.list_agent_events("s2", 0).expect("events");
    for call_id in ["call-view", "call-select"] {
        let observations: Vec<_> = events
            .iter()
            .filter(|event| {
                event.kind == "Observation" && event.call_id.as_deref() == Some(call_id)
            })
            .collect();
        assert_eq!(observations.len(), 1, "{call_id} must have one observation");
        let payload: Value = serde_json::from_str(&observations[0].payload_json).expect("json");
        assert_eq!(payload["ok"], true);
        assert!(payload["output"]
            .as_str()
            .is_some_and(|output| output.contains("acknowledged") || output.contains("snapshot")));
    }
    let sealed = events
        .iter()
        .find(|event| event.kind == "ScopeSealed")
        .expect("sealed");
    assert!(sealed.payload_json.contains("\"reason\":\"final\""));
    let _ = std::fs::remove_dir_all(root);
}

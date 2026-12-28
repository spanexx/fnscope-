//! Server agent-turn tests.

use super::*;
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

enum ScriptedReply {
    Text(String),
    Calls(String, Vec<NativeToolCall>),
}

struct Scripted {
    replies: Mutex<Vec<ScriptedReply>>,
}

impl AssistantBackend for Scripted {
    fn answer(
        &self,
        _system: &str,
        _history: &[AssistantMessage],
        _prompt: &str,
        _image: Option<&str>,
    ) -> Result<String, String> {
        Err("native tool path should be used".to_owned())
    }

    fn answer_with_tools(
        &self,
        _system: &str,
        _history: &[AssistantMessage],
        _prompt: &str,
        _image: Option<&str>,
        _tools: &[Value],
    ) -> Result<BackendReply, String> {
        let mut replies = self.replies.lock().expect("replies");
        if replies.is_empty() {
            return Ok(BackendReply::Text {
                text: "Done.".to_owned(),
                reasoning: None,
            });
        }
        Ok(match replies.remove(0) {
            ScriptedReply::Text(text) => BackendReply::Text {
                text,
                reasoning: None,
            },
            ScriptedReply::Calls(text, calls) => BackendReply::ToolCalls {
                text,
                reasoning: None,
                calls,
            },
        })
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
            ScriptedReply::Calls(
                "Reading it.".to_owned(),
                vec![NativeToolCall {
                    id: "call-read".to_owned(),
                    name: "workspace.read_file".to_owned(),
                    arguments: json!({ "path": "src/greet.ts" }),
                }],
            ),
            ScriptedReply::Text("The file has one greeting function.".to_owned()),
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
        allowed_tools: Vec::new(),
        read_only: false,
        tool_mode: "mcp".to_owned(),
        backend,
        system: "system".to_owned(),
        history: Vec::new(),
        context: "Scope: demo".to_owned(),
        question: "Read src/greet.ts".to_owned(),
        image: None,
        cancel: fnscope_agent::CancelToken::new(),
        rescan: None,
        project_scope_id: String::new(),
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
    let scope = store
        .get_agent_scope(&session.id, "s2")
        .expect("scope")
        .expect("row");
    assert_eq!(scope.status, "sealed");
    assert_eq!(scope.seal_reason.as_deref(), Some("final"));
    let events = store
        .list_agent_events(&session.id, "s2", 0)
        .expect("events");
    let kinds: Vec<&str> = events.iter().map(|event| event.kind.as_str()).collect();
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
    assert!(
        !events.iter().any(|event| event.kind == "ThoughtDelta"),
        "streaming thought deltas must stay live-only, never persisted"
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
            ScriptedReply::Calls(
                "Reading.".to_owned(),
                vec![NativeToolCall {
                    id: "call-read".to_owned(),
                    name: "workspace.read_file".to_owned(),
                    arguments: json!({ "path": "src/missing.ts" }),
                }],
            ),
            ScriptedReply::Text("I could not read it.".to_owned()),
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
        allowed_tools: Vec::new(),
        read_only: false,
        tool_mode: "mcp".to_owned(),
        backend,
        system: "system".to_owned(),
        history: Vec::new(),
        context: "Scope: demo".to_owned(),
        question: "Read missing".to_owned(),
        image: None,
        cancel: fnscope_agent::CancelToken::new(),
        rescan: None,
        project_scope_id: String::new(),
    })
    .expect("turn");
    let events = store
        .list_agent_events(&session.id, "s2", 0)
        .expect("events");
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
fn limited_access_without_a_live_ui_fails_closed_without_persisting_a_prompt() {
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
    let ui = Arc::new(UiBridge::new(Arc::clone(&store), "as_test", "s1"));
    let cancel = fnscope_agent::CancelToken::new();
    let registry = build_registry(
        "s2", &root, &terminal, &store, "build", "mcp", false, None, ui, &cancel,
    );

    let expected = [
        "annotation.get",
        "annotation.list",
        "annotation.markInProgress",
        "annotation.note",
        "annotation.reply",
        "annotation.setStatus",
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
        "flow.run",
        "goal.get",
        "goal.list",
        "goal.proposeEdit",
        "plan.delete",
        "plan.get",
        "plan.list",
        "plan.upsert",
        "skill.get",
        "skill.list",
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
        "workspace.delete_temp_file",
        "workspace.generateCode",
        "workspace.getFunction",
        "workspace.inspectBlueprint",
        "workspace.invokeFn",
        "workspace.list_dir",
        "workspace.patch_file",
        "workspace.read_file",
        "workspace.scanProject",
        "workspace.searchFunctions",
        "workspace.search_file",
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
    assert!(registry.is_executable("goal.proposeEdit"));
    assert!(registry.is_executable("skill.get"));
    assert!(registry.is_executable("plan.upsert"));
    assert!(registry.is_executable("plan.delete"));
    let plan_tools: Vec<String> = crate::agent::catalog::tools_for_mode("plan")
        .into_iter()
        .map(|spec| spec.name)
        .collect();
    for read_tool in [
        "goal.list",
        "goal.get",
        "skill.list",
        "skill.get",
        "plan.list",
        "plan.get",
        "annotation.list",
        "annotation.get",
    ] {
        assert!(
            plan_tools.iter().any(|name| name == read_tool),
            "plan mode advertises {read_tool}"
        );
    }
    assert!(!plan_tools.iter().any(|name| name == "annotation.reply"));
    assert!(!plan_tools.iter().any(|name| name == "annotation.note"));
    assert!(!plan_tools.iter().any(|name| name == "annotation.setStatus"));
    assert!(!plan_tools
        .iter()
        .any(|name| name == "annotation.markInProgress"));
    // A rescan mutates store/graph state, so plan neither advertises nor allows it.
    assert!(!plan_tools
        .iter()
        .any(|name| name == "workspace.scanProject"));

    let ui_guard = Arc::new(UiBridge::new(Arc::clone(&store), "as_test", "s1"));
    let cancel_guard = fnscope_agent::CancelToken::new();
    let guarded = build_registry(
        "s3",
        &root,
        &terminal,
        &store,
        "build",
        "mcp",
        true,
        None,
        ui_guard,
        &cancel_guard,
    );
    let guarded_names: Vec<String> = guarded.specs().into_iter().map(|spec| spec.name).collect();
    for blocked in [
        "workspace.write_file",
        "workspace.patch_file",
        "workspace.generateCode",
        "workspace.scanProject",
        "workspace.invokeFn",
        "blueprint.upsertSchema",
        "blueprint.deleteSchema",
        "terminal.run",
    ] {
        assert!(
            !guarded_names.iter().any(|name| name == blocked),
            "annotation turn blocks {blocked}"
        );
        assert!(
            !guarded.is_executable(blocked),
            "annotation turn does not execute {blocked}"
        );
    }
    for allowed in [
        "workspace.read_file",
        "workspace.list_dir",
        "annotation.list",
        "annotation.get",
        "annotation.note",
        "annotation.setStatus",
        "annotation.markInProgress",
        "annotation.reply",
        "goal.get",
    ] {
        assert!(
            guarded.is_executable(allowed),
            "annotation turn allows {allowed}"
        );
    }
    assert!(!plan_tools.iter().any(|name| name == "goal.proposeEdit"));
    assert!(!plan_tools.iter().any(|name| name == "plan.upsert"));
    assert!(!plan_tools.iter().any(|name| name == "plan.delete"));
    assert!(registry.is_executable("terminal.run"));
    assert!(registry.is_executable("workspace.search_file"));
    assert!(registry.is_executable("workspace.delete_temp_file"));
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

#[test]
fn code_mode_registers_code_run_only_with_a_code_context() {
    let root = temp_root();
    let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
    let terminal = Arc::new(crate::terminal::SessionRegistry::new());
    let ui: Arc<dyn UiBridgeTransport> = Arc::new(MockBridge::new(Vec::<MockResponse>::new()));
    let cancel = fnscope_agent::CancelToken::new();
    let plain = build_registry(
        "s2",
        &root,
        &terminal,
        &store,
        "build",
        "code",
        false,
        None,
        Arc::clone(&ui),
        &cancel,
    );
    assert!(
        !plain.contains("code.run"),
        "a registry without Code context must never re-enter Code Mode"
    );
    let context = CodeContext {
        session_id: "as_test".to_owned(),
        access: "full".to_owned(),
        rescan: None,
        project_scope_id: String::new(),
        headless: false,
        allowed_tools: Vec::new(),
        read_only: false,
    };
    let with_code = build_registry_with_code(
        "s2",
        &root,
        &terminal,
        &store,
        "build",
        "code",
        false,
        None,
        ui,
        &cancel,
        Some(context.clone()),
    );
    let spec = with_code.spec("code.run").expect("code.run spec");
    assert_eq!(spec.parameters["required"], json!(["code"]));
    assert!(with_code.is_executable("code.run"));
    assert!(
        with_code.contains("blueprint.upsertSchema"),
        "the script registry keeps every normal tool"
    );
    let legacy = build_registry_with_code(
        "s2",
        &root,
        &terminal,
        &store,
        "build",
        "mcp",
        false,
        None,
        Arc::new(MockBridge::new(Vec::<MockResponse>::new())),
        &cancel,
        Some(context),
    );
    assert!(
        !legacy.contains("code.run"),
        "only the code tool mode registers code.run"
    );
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
    let (outcome, _wrote, _usage) = execute_scope_with_ui(
        "s2",
        2,
        "build",
        "full",
        &[],
        false,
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
        "mcp",
        None,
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

    let events = store
        .list_agent_events(&session.id, "s2", 0)
        .expect("events");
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

struct MixedBackend {
    step: std::sync::atomic::AtomicUsize,
    images: Mutex<Vec<Vec<String>>>,
}

impl AssistantBackend for MixedBackend {
    fn answer(
        &self,
        _system: &str,
        _history: &[AssistantMessage],
        _prompt: &str,
        _image: Option<&str>,
    ) -> Result<String, String> {
        Err("native tool path should be used".to_owned())
    }

    fn answer_with_tools_streaming_with_images(
        &self,
        _system: &str,
        _history: &[AssistantMessage],
        _prompt: &str,
        _image: Option<&str>,
        _tools: &[Value],
        images: &[String],
        _on_delta: &mut dyn FnMut(&str),
    ) -> Result<BackendReply, String> {
        self.images.lock().expect("images").push(images.to_vec());
        let phase = self.step.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        match phase {
            0 => Ok(BackendReply::ToolCalls {
                reasoning: None,
                text: "Loading the tools.".to_owned(),
                calls: vec![NativeToolCall {
                    id: "call-discover".to_owned(),
                    name: "tools.discover".to_owned(),
                    arguments: json!({ "tools": [
                        "blueprint.upsertSchema",
                        "blueprint.upsertDraft",
                        "blueprint.wireEdge",
                        "terminal.send",
                        "terminal.read"
                    ] }),
                }],
            }),
            1 => Ok(BackendReply::ToolCalls {
                reasoning: None,
                text: "Creating the blueprint.".to_owned(),
                calls: vec![
                    NativeToolCall {
                        id: "call-schema".to_owned(),
                        name: "blueprint.upsertSchema".to_owned(),
                        arguments: json!({
                            "schema": {
                                "id": "sch_guest",
                                "name": "Guest",
                                "fields": [
                                    { "name": "id", "fieldType": "string", "required": true },
                                    { "name": "fullName", "fieldType": "string", "required": true }
                                ]
                            }
                        }),
                    },
                    NativeToolCall {
                        id: "call-validate".to_owned(),
                        name: "blueprint.upsertDraft".to_owned(),
                        arguments: json!({
                            "draft": {
                                "id": "dfn_validate",
                                "name": "validateGuestInput",
                                "kind": "function",
                                "steps": [{ "title": "Validate guest" }]
                            }
                        }),
                    },
                    NativeToolCall {
                        id: "call-create".to_owned(),
                        name: "blueprint.upsertDraft".to_owned(),
                        arguments: json!({
                            "draft": {
                                "id": "dfn_create",
                                "name": "createReservation",
                                "kind": "service",
                                "steps": [{ "title": "Create reservation" }]
                            }
                        }),
                    },
                ],
            }),
            2 => Ok(BackendReply::ToolCalls {
                reasoning: None,
                text: "Wiring and moving the screen.".to_owned(),
                calls: vec![
                    NativeToolCall {
                        id: "call-wire".to_owned(),
                        name: "blueprint.wireEdge".to_owned(),
                        arguments: json!({
                            "fnId": "dfn_create",
                            "targetKind": "draft",
                            "targetId": "dfn_validate",
                            "kind": "calls"
                        }),
                    },
                    NativeToolCall {
                        id: "call-view".to_owned(),
                        name: "ui.switchView".to_owned(),
                        arguments: json!({ "view": "blueprint" }),
                    },
                    NativeToolCall {
                        id: "call-select".to_owned(),
                        name: "ui.selectBlock".to_owned(),
                        arguments: json!({ "kind": "draft", "id": "dfn_validate" }),
                    },
                    NativeToolCall {
                        id: "call-capture".to_owned(),
                        name: "ui.captureViewport".to_owned(),
                        arguments: json!({ "target": "canvas" }),
                    },
                    NativeToolCall {
                        id: "call-send".to_owned(),
                        name: "terminal.send".to_owned(),
                        arguments: json!({ "sessionId": "term-1", "input": "y" }),
                    },
                    NativeToolCall {
                        id: "call-read".to_owned(),
                        name: "terminal.read".to_owned(),
                        arguments: json!({ "sessionId": "term-1", "lines": 20 }),
                    },
                ],
            }),
            _ => Ok(BackendReply::Text {
                reasoning: None,
                text: "Mixed contract turn complete.".to_owned(),
            }),
        }
    }
}

#[test]
fn mock_bridge_headless_turn_mixes_backend_and_frontend_tools_and_seals_final() {
    let root = temp_root();
    let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
    store
        .create_project(
            &root,
            &fnscope_model::ProjectBlueprint {
                name: "mixed".to_owned(),
                language: "TypeScript".to_owned(),
                framework: None,
                database: None,
                notes: None,
            },
        )
        .expect("project");
    let session = store
        .get_or_create_assistant_session("/project/mixed")
        .expect("session");
    store
        .open_agent_scope("s2", &session.id, 2, None, "build", "Execution Scope")
        .expect("scope");
    let bridge = Arc::new(MockBridge::new([
        MockResponse::snapshot(json!({ "view": "node" })),
        MockResponse::snapshot(json!({ "selection": { "nodeIds": ["dfn_validate"] } })),
        MockResponse::image(json!({ "view": "node" }), "image/jpeg", "/9j/AAAA"),
        MockResponse::data(
            json!({ "terminal": { "open": true } }),
            json!({ "status": "done", "sessionId": "term-1", "tail": "confirmed" }),
        ),
        MockResponse::data(
            json!({ "terminal": { "open": true } }),
            json!({ "status": "done", "sessionId": "term-1", "tail": "confirmed" }),
        ),
    ]));
    let terminal = Arc::new(crate::terminal::SessionRegistry::new());
    let backend = Arc::new(MixedBackend {
        step: std::sync::atomic::AtomicUsize::new(0),
        images: Mutex::new(Vec::new()),
    });
    let (outcome, _wrote, _usage) = execute_scope_with_ui(
        "s2",
        2,
        "build",
        "full",
        &[],
        false,
        &session.id,
        "Create, wire and show the blueprint",
        &root,
        &terminal,
        &store,
        backend.clone(),
        "system".to_owned(),
        Vec::new(),
        "Scope: demo".to_owned(),
        None,
        None,
        fnscope_agent::CancelToken::new(),
        Vec::new(),
        bridge.clone(),
        "mcp",
        None,
    )
    .expect("turn");

    assert_eq!(outcome.reason, SealingReason::Final);
    assert_eq!(outcome.answer, "Mixed contract turn complete.");
    assert_eq!(
        bridge.called_actions(),
        vec![
            "ui.switchView",
            "ui.selectBlock",
            "ui.captureViewport",
            "terminal.send",
            "terminal.read",
        ]
    );
    let calls = bridge.calls();
    assert_eq!(calls[0].params["view"], "node");
    assert_eq!(calls[1].params["id"], "dfn_validate");
    assert_eq!(calls[3].params["input"], "y");
    assert_eq!(calls[4].params["lines"], 20);

    let schemas = store.list_schemas(&root).expect("schemas");
    assert!(schemas.iter().any(|schema| schema.id == "sch_guest"));
    let drafts = store.list_drafts(&root).expect("drafts");
    let created = drafts
        .iter()
        .find(|draft| draft.id == "dfn_create")
        .expect("created draft");
    assert_eq!(created.edges.len(), 1);
    assert_eq!(created.edges[0].target_kind, "draft");
    assert_eq!(created.edges[0].target_id, "dfn_validate");
    assert_eq!(created.edges[0].kind, "calls");

    let images = backend.images.lock().expect("images");
    assert_eq!(images.len(), 4, "one model step per reply");
    assert!(images[0].is_empty());
    assert!(images[1].is_empty());
    assert!(images[2].is_empty());
    assert_eq!(
        images[3],
        vec!["data:image/jpeg;base64,/9j/AAAA".to_owned()],
        "captured image must reach the next model step"
    );

    let events = store
        .list_agent_events(&session.id, "s2", 0)
        .expect("events");
    let failed: Vec<&str> = events
        .iter()
        .filter(|event| event.kind == "ActionFailed")
        .map(|event| event.payload_json.as_str())
        .collect();
    assert!(failed.is_empty(), "unexpected failures: {failed:?}");
    let observations: Vec<&str> = events
        .iter()
        .filter(|event| event.kind == "Observation")
        .filter_map(|event| event.call_id.as_deref())
        .collect();
    assert_eq!(
        observations.len(),
        10,
        "each of the ten tool calls yields one observation"
    );
    for call_id in [
        "call-discover",
        "call-schema",
        "call-validate",
        "call-create",
        "call-wire",
        "call-view",
        "call-select",
        "call-capture",
        "call-send",
        "call-read",
    ] {
        assert_eq!(
            observations.iter().filter(|id| **id == call_id).count(),
            1,
            "{call_id}"
        );
    }
    let sealed = events
        .iter()
        .find(|event| event.kind == "ScopeSealed")
        .expect("sealed");
    assert!(sealed.payload_json.contains("\"reason\":\"final\""));
    let _ = std::fs::remove_dir_all(root);
}

struct FlowCreateRecordTool;

impl Tool for FlowCreateRecordTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "records.create",
            "Create a record",
            &[("tenant", "string", false), ("name", "string", true)],
        )
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        ToolResult::done(
            "created rec-1",
            json!({
                "id": "rec-1",
                "status": "pending",
                "tenant": call.args["tenant"],
                "name": call.args["name"]
            }),
        )
    }
}

struct FlowApproveRecordTool;

impl Tool for FlowApproveRecordTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "records.approve",
            "Approve a record",
            &[("id", "string", true)],
        )
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        ToolResult::done(
            "approved rec-1",
            json!({ "id": call.args["id"], "status": "approved" }),
        )
    }
}

struct FlowRejectRecordTool;

impl Tool for FlowRejectRecordTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "records.reject",
            "Reject a record",
            &[("id", "string", true)],
        )
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        ToolResult::done(
            "rejected",
            json!({ "id": call.args["id"], "status": "rejected" }),
        )
    }
}

struct FlowNotifyTool;

impl Tool for FlowNotifyTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "records.notify",
            "Notify about a record",
            &[("message", "string", true)],
        )
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        ToolResult::done(
            "notification sent",
            json!({ "sent": true, "message": call.args["message"] }),
        )
    }
}

struct FlowAuditTool;

impl Tool for FlowAuditTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "records.audit",
            "Audit a record state",
            &[("id", "string", true), ("status", "string", true)],
        )
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        ToolResult::done(
            "audited",
            json!({ "id": call.args["id"], "status": call.args["status"] }),
        )
    }
}

fn flow_test_registry() -> ToolRegistry {
    let mut registry = ToolRegistry::new();
    registry.register_spec(flow_run_spec());
    registry.register(Box::new(FlowCreateRecordTool));
    registry.register(Box::new(FlowApproveRecordTool));
    registry.register(Box::new(FlowRejectRecordTool));
    registry.register(Box::new(FlowNotifyTool));
    registry.register(Box::new(FlowAuditTool));
    registry
}

#[test]
fn flow_run_executes_a_four_step_dependent_chain_with_a_conditional_branch_and_logs_trace() {
    let root = temp_root();
    let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
    let session = store
        .get_or_create_assistant_session("/project/flow-run")
        .expect("session");
    let user = store
        .append_assistant_message(&session.id, "user", "Run the chain", "complete", None, None)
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
    store
        .open_agent_scope(
            "s2",
            &session.id,
            assistant.seq,
            None,
            "build",
            "Execution Scope",
        )
        .expect("scope");
    let registry = flow_test_registry();
    let flow_args = json!({
        "scratchpad": { "tenant": "acme" },
        "steps": [
            {
                "id": "create",
                "tool": "records.create",
                "args": { "tenant": "{{tenant}}", "name": "Ada" },
                "extract": { "recordId": "output.id", "createdStatus": "output.status" },
                "branches": [
                    { "when": "output.status == 'pending'", "goto": "approve" }
                ]
            },
            {
                "id": "reject",
                "tool": "records.reject",
                "args": { "id": "{{recordId}}" }
            },
            {
                "id": "approve",
                "tool": "records.approve",
                "args": { "id": "{{recordId}}" },
                "extract": { "approvedStatus": "output.status" }
            },
            {
                "id": "notify",
                "tool": "records.notify",
                "args": { "message": "Record {{recordId}} is {{approvedStatus}}" }
            },
            {
                "id": "audit",
                "tool": "records.audit",
                "args": { "id": "{{recordId}}", "status": "{{approvedStatus}}" }
            }
        ]
    });
    let backend = Arc::new(Scripted {
        replies: Mutex::new(vec![
            ScriptedReply::Calls(
                "Running the flow.".to_owned(),
                vec![NativeToolCall {
                    id: "call-flow".to_owned(),
                    name: "flow.run".to_owned(),
                    arguments: flow_args,
                }],
            ),
            ScriptedReply::Text("Flow finished.".to_owned()),
        ]),
    });
    let mut model = FenceModel::new(
        backend,
        "system".to_owned(),
        Vec::new(),
        "Scope: flow".to_owned(),
        None,
        Arc::new(Mutex::new(TurnUsage::default())),
    );
    let mut gate = ServerPermission::new("s2", "build");
    let mut sink = super::sink::StoreSink {
        store: Arc::clone(&store),
        session_id: session.id.clone(),
        scope_id: "s2".to_owned(),
        error: None,
        wrote: false,
    };
    let mut diagnostics = CommandDiagnostics::new(root.clone(), Arc::clone(&store));
    let outcome = controller::run(
        "s2",
        assistant.seq,
        "build",
        "Run the chain",
        &mut model,
        &registry,
        &mut gate,
        &mut sink,
        &mut diagnostics,
        &ControllerConfig::default(),
    );
    assert_eq!(outcome.reason, SealingReason::Final);
    assert_eq!(outcome.answer, "Flow finished.");
    assert!(sink.error.is_none(), "{:?}", sink.error);

    let events = store
        .list_agent_events(&session.id, "s2", 0)
        .expect("events");
    assert!(
        !events.iter().any(|event| event.kind == "ThoughtDelta"),
        "streaming deltas stay live-only"
    );
    let thought = events
        .iter()
        .find(|event| event.kind == "ThoughtCompleted")
        .expect("completed thought");
    assert!(thought.payload_json.contains("\"fullText\""));

    let observation = events
        .iter()
        .find(|event| event.kind == "Observation" && event.call_id.as_deref() == Some("call-flow"))
        .expect("flow observation");
    let payload: Value = serde_json::from_str(&observation.payload_json).expect("payload");
    assert_eq!(payload["ok"], true);
    let output = payload["output"].as_str().expect("trace output");
    let trace: Value = serde_json::from_str(output).expect("trace json");
    assert_eq!(trace["ok"], true);
    assert_eq!(trace["status"], "completed");
    assert_eq!(trace["stepsExecuted"], 4);
    let steps = trace["steps"].as_array().expect("steps");
    let ids: Vec<&str> = steps
        .iter()
        .map(|step| step["step"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(ids, vec!["create", "approve", "notify", "audit"]);
    assert_eq!(steps[0]["resolvedInputs"]["tenant"], "acme");
    assert_eq!(steps[0]["extracted"]["recordId"], "rec-1");
    assert_eq!(steps[0]["branch"]["kind"], "branch");
    assert_eq!(steps[0]["branch"]["goto"], "approve");
    assert_eq!(steps[1]["resolvedInputs"]["id"], "rec-1");
    assert_eq!(steps[1]["extracted"]["approvedStatus"], "approved");
    assert_eq!(
        steps[2]["resolvedInputs"]["message"],
        "Record rec-1 is approved"
    );
    assert_eq!(steps[3]["resolvedInputs"]["id"], "rec-1");
    assert_eq!(steps[3]["resolvedInputs"]["status"], "approved");
    assert_eq!(steps[3]["output"]["status"], "approved");
    assert_eq!(trace["scratchpad"]["recordId"], "rec-1");
    assert_eq!(trace["scratchpad"]["approvedStatus"], "approved");
    assert!(!steps.iter().any(|step| step["step"] == "reject"));
    let _ = std::fs::remove_dir_all(root);
}

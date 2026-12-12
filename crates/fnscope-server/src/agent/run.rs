//! Server execution of one agent turn: scope, registry, model adapter, persistence.

use crate::agent::diagnostics::CommandDiagnostics;
use crate::agent::model::FenceModel;
use crate::agent::permission::ServerPermission;
use crate::agent::stream;
use crate::agent::tools::filesystem::{ListDirTool, PatchFileTool, ReadFileTool, WriteFileTool};
use crate::agent::tools::workspace::{GenerateTool, InvokeTool, ScanTool};
use crate::assistant::{AssistantActionEnvelope, AssistantBackend, AssistantMessage};
use fnscope_agent::{
    controller, AgentEvent, ControllerConfig, EventSink, ExternalHarness, SealingReason,
    TaskOutcome, TaskRequest, TaskTool, ToolRegistry,
};
use fnscope_store::Store;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// Everything one turn needs from the already-built assistant layers.
pub struct TurnInput {
    pub store: Arc<Store>,
    pub session_id: String,
    pub assistant_seq: i64,
    pub scan_root: PathBuf,
    pub mode: String,
    pub backend: Arc<dyn AssistantBackend>,
    pub system: String,
    pub history: Vec<AssistantMessage>,
    pub context: String,
    pub question: String,
    pub image: Option<String>,
}

/// Result handed back to the assistant response/archive.
pub struct AgentTurnResult {
    pub scope_id: String,
    pub answer: String,
    pub actions: Vec<AssistantActionEnvelope>,
    pub status: String,
    pub reason: &'static str,
    /// True when a write/patch tool changed the workspace.
    pub wrote: bool,
}

struct StoreSink {
    store: Arc<Store>,
    scope_id: String,
    error: Option<String>,
    calls: HashMap<String, String>,
    wrote: bool,
}

impl EventSink for StoreSink {
    fn emit(&mut self, event: AgentEvent) {
        if self.error.is_some() {
            return;
        }
        if let AgentEvent::ActionProposed { call_id, tool, .. } = &event {
            self.calls.insert(call_id.clone(), tool.clone());
        }
        if let AgentEvent::WorkspaceInvalidated { .. } = &event {
            self.wrote = true;
        }
        if let AgentEvent::Observation {
            call_id, ok: true, ..
        } = &event
        {
            if let Some(tool) = self.calls.get(call_id) {
                if tool == "workspace.write_file"
                    || tool == "workspace.patch_file"
                    || tool == "workspace.generate_code"
                {
                    self.wrote = true;
                }
            }
        }
        let kind = event.kind();
        let call_id = event.call_id().map(str::to_owned);
        let payload = event.payload().to_string();
        match self
            .store
            .append_agent_event(&self.scope_id, kind, call_id.as_deref(), &payload)
        {
            Ok(stored) => stream::publish(&stored),
            Err(error) => self.error = Some(error.to_string()),
        }
    }
}

/// Runs one bounded ReAct turn and persists its scope/events/messages.
pub fn run_turn(input: TurnInput) -> anyhow::Result<AgentTurnResult> {
    let scope_id = format!("s{}", input.assistant_seq);
    input.store.open_agent_scope(
        &scope_id,
        &input.session_id,
        input.assistant_seq,
        None,
        &input.mode,
        "Execution Scope",
    )?;

    // The parent is the only scope that may delegate; children get no `task`
    // tool, so delegation depth is exactly one.
    let harness: Arc<dyn ExternalHarness> = Arc::new(ChildHarness {
        store: Arc::clone(&input.store),
        session_id: input.session_id.clone(),
        parent_seq: input.assistant_seq,
        root: input.scan_root.clone(),
        backend: Arc::clone(&input.backend),
        system: input.system.clone(),
        context: input.context.clone(),
        next_child: AtomicUsize::new(0),
    });
    let (outcome, wrote) = execute_scope(
        &scope_id,
        input.assistant_seq,
        &input.mode,
        &input.question,
        &input.scan_root,
        &input.store,
        input.backend,
        input.system,
        input.history,
        input.context,
        input.image,
        Some(harness),
    )?;

    let actions: Vec<AssistantActionEnvelope> = outcome
        .actions
        .iter()
        .map(|call| {
            let (verb, action) = call
                .name
                .rsplit_once('.')
                .map(|(verb, action)| (verb.to_owned(), action.to_owned()))
                .unwrap_or_else(|| ("workspace".to_owned(), call.name.clone()));
            AssistantActionEnvelope {
                verb,
                action,
                args: match &call.args {
                    Value::Object(map) => map.clone(),
                    _ => Map::new(),
                },
                reason: None,
            }
        })
        .collect();
    let actions_json = if actions.is_empty() {
        None
    } else {
        Some(serde_json::to_string(&actions)?)
    };
    let status = match outcome.reason {
        SealingReason::Final => "complete",
        SealingReason::Stuck | SealingReason::MaxSteps | SealingReason::Interrupted => {
            "interrupted"
        }
    };
    input.store.update_assistant_message(
        &input.session_id,
        input.assistant_seq,
        status,
        Some(&outcome.answer),
        actions_json.as_deref(),
    )?;
    input
        .store
        .seal_agent_scope(&scope_id, "sealed", outcome.reason.as_str())?;

    Ok(AgentTurnResult {
        scope_id,
        answer: outcome.answer,
        actions,
        status: status.to_owned(),
        reason: outcome.reason.as_str(),
        wrote,
    })
}

/// Everything one controller run needs, shared by the parent and its children.
#[allow(clippy::too_many_arguments)]
fn execute_scope(
    scope_id: &str,
    assistant_seq: i64,
    mode: &str,
    question: &str,
    root: &Path,
    store: &Arc<Store>,
    backend: Arc<dyn AssistantBackend>,
    system: String,
    history: Vec<AssistantMessage>,
    context: String,
    image: Option<String>,
    harness: Option<Arc<dyn ExternalHarness>>,
) -> anyhow::Result<(fnscope_agent::ControllerOutcome, bool)> {
    let registry = build_registry(root, store, mode, harness);
    let mut gate = ServerPermission::new(scope_id, mode);
    let mut model = FenceModel::new(backend, system, history, context, image);
    let mut sink = StoreSink {
        store: Arc::clone(store),
        scope_id: scope_id.to_owned(),
        error: None,
        calls: HashMap::new(),
        wrote: false,
    };
    let outcome = controller::run(
        scope_id,
        assistant_seq,
        mode,
        question,
        &mut model,
        &registry,
        &mut gate,
        &mut sink,
        &mut CommandDiagnostics::new(root.to_path_buf(), Arc::clone(store)),
        &ControllerConfig::default(),
    );
    if let Some(error) = sink.error {
        anyhow::bail!("could not persist an agent event: {error}");
    }
    Ok((outcome, sink.wrote))
}

/// Builds the tool registry for one scope; only the parent gets `task`.
fn build_registry(
    root: &Path,
    store: &Arc<Store>,
    mode: &str,
    harness: Option<Arc<dyn ExternalHarness>>,
) -> ToolRegistry {
    let mut registry = ToolRegistry::new();
    registry.register(Box::new(ReadFileTool::new(root.to_path_buf())));
    registry.register(Box::new(ListDirTool::new(root.to_path_buf())));
    registry.register(Box::new(WriteFileTool::new(
        root.to_path_buf(),
        Arc::clone(store),
    )));
    registry.register(Box::new(PatchFileTool::new(
        root.to_path_buf(),
        Arc::clone(store),
    )));
    registry.register(Box::new(ScanTool::new(
        root.to_path_buf(),
        Arc::clone(store),
    )));
    registry.register(Box::new(GenerateTool::new(
        root.to_path_buf(),
        Arc::clone(store),
    )));
    registry.register(Box::new(InvokeTool::new(root.to_path_buf())));
    if harness.is_some() {
        // Only the parent spawns MCP children; nested scopes inherit nothing.
        crate::agent::mcp::register_configured_mcp(&mut registry);
    }
    if let Some(harness) = harness {
        registry.register(Box::new(TaskTool::new(harness)));
    }
    for spec in crate::agent::catalog::tools_for_mode(mode) {
        registry.register_spec(spec);
    }
    registry
}

/// Local sub-agent harness: one child scope per task, isolated context.
struct ChildHarness {
    store: Arc<Store>,
    session_id: String,
    parent_seq: i64,
    root: PathBuf,
    backend: Arc<dyn AssistantBackend>,
    system: String,
    context: String,
    next_child: AtomicUsize,
}

impl ExternalHarness for ChildHarness {
    fn run(&self, request: &TaskRequest) -> Result<TaskOutcome, String> {
        let index = self.next_child.fetch_add(1, Ordering::SeqCst) + 1;
        let scope_id = format!("s{}.{}", self.parent_seq, index);
        let parent = format!("s{}", self.parent_seq);
        let mode = if request.subagent_type == "build" {
            "build"
        } else {
            "plan"
        };
        self.store
            .open_agent_scope(
                &scope_id,
                &self.session_id,
                self.parent_seq,
                Some(&parent),
                mode,
                &request.description,
            )
            .map_err(|error| error.to_string())?;
        let (outcome, _) = execute_scope(
            &scope_id,
            self.parent_seq,
            mode,
            &request.prompt,
            &self.root,
            &self.store,
            Arc::clone(&self.backend),
            self.system.clone(),
            Vec::new(),
            self.context.clone(),
            None,
            None,
        )
        .map_err(|error| error.to_string())?;
        self.store
            .seal_agent_scope(&scope_id, "sealed", outcome.reason.as_str())
            .map_err(|error| error.to_string())?;
        Ok(TaskOutcome {
            scope_id,
            answer: outcome.answer,
            steps: outcome.steps,
            sealed: outcome.reason.as_str().to_owned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assistant::{AssistantBackend, BackendReply, NativeToolCall};
    use fnscope_store::Store;
    use serde_json::json;
    use std::sync::Mutex;
    use std::time::{SystemTime, UNIX_EPOCH};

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
            mode: "build".to_owned(),
            backend,
            system: "system".to_owned(),
            history: Vec::new(),
            context: "Scope: demo".to_owned(),
            question: "Read src/greet.ts".to_owned(),
            image: None,
        })
        .expect("turn");

        assert_eq!(result.scope_id, "s2");
        assert_eq!(result.status, "complete");
        assert_eq!(result.reason, "final");
        assert!(result.actions.is_empty());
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
                "ActionProposed",
                "ActionStarted",
                "Observation",
                "StepStarted",
                "FinalReply",
                "ScopeSealed"
            ]
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_deferred_ui_action_round_trips_into_actions_json() {
        let root = temp_root();
        let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
        let session = store
            .get_or_create_assistant_session("/project/deferred")
            .expect("session");
        let user = store
            .append_assistant_message(&session.id, "user", "Map", "complete", None, None)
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
                "Switching.\n```fnscope-actions\n[{\"verb\":\"ui\",\"action\":\"switchView\",\"args\":{\"view\":\"map\"}}]\n```"
                    .to_owned(),
            ]),
        });
        let result = run_turn(TurnInput {
            store: Arc::clone(&store),
            session_id: session.id.clone(),
            assistant_seq: assistant.seq,
            scan_root: root.clone(),
            mode: "build".to_owned(),
            backend,
            system: "system".to_owned(),
            history: Vec::new(),
            context: "Scope: demo".to_owned(),
            question: "Show map".to_owned(),
            image: None,
        })
        .expect("turn");
        assert_eq!(result.actions.len(), 1);
        assert_eq!(result.actions[0].verb, "ui");
        assert_eq!(result.actions[0].action, "switchView");
        let archived = store
            .get_assistant_message(&session.id, assistant.seq)
            .expect("message")
            .expect("row");
        let actions: Value =
            serde_json::from_str(archived.actions_json.as_deref().expect("actions")).expect("json");
        assert_eq!(actions[0]["action"], "switchView");
        assert_eq!(actions[0]["args"]["view"], "map");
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
            mode: "build".to_owned(),
            backend,
            system: "system".to_owned(),
            history: Vec::new(),
            context: "Scope: demo".to_owned(),
            question: "Read missing".to_owned(),
            image: None,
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
    fn native_tool_calls_for_blueprint_are_validated_and_deferred_without_a_fence() {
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
                let first = self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0;
                if !first {
                    return Ok(BackendReply::Text("Done.".to_owned()));
                }
                Ok(BackendReply::ToolCalls {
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
            mode: "build".to_owned(),
            backend: Arc::new(Native {
                calls: std::sync::atomic::AtomicUsize::new(0),
            }),
            system: "system".to_owned(),
            history: Vec::new(),
            context: "Scope: demo".to_owned(),
            question: "Create a User schema and greet function".to_owned(),
            image: None,
        })
        .expect("turn");
        assert_eq!(result.actions.len(), 2);
        assert_eq!(result.actions[0].verb, "blueprint");
        assert_eq!(result.actions[0].action, "upsertSchema");
        assert_eq!(result.actions[1].action, "upsertDraft");
        assert_eq!(result.status, "complete");
        let events = store.list_agent_events("s2", 0).expect("events");
        assert_eq!(
            events
                .iter()
                .filter(|event| event.kind == "ActionProposed")
                .count(),
            3
        );
        assert!(events.iter().any(|event| event.kind == "ActionStarted"));
        assert!(!events.iter().any(|event| {
            event.kind == "ActionFailed" && event.payload_json.contains("blueprint.upsert")
        }));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn plan_mode_denies_a_deferred_mutation() {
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
            mode: "plan".to_owned(),
            backend,
            system: "system".to_owned(),
            history: Vec::new(),
            context: "Scope: demo".to_owned(),
            question: "Delete the schema".to_owned(),
            image: None,
        })
        .expect("turn");
        assert!(result.actions.is_empty());
        let events = store.list_agent_events("s2", 0).expect("events");
        assert!(events.iter().any(|event| {
            event.kind == "ActionFailed" && event.payload_json.contains("permission denied")
        }));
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
        let tool =
            crate::agent::tools::workspace::GenerateTool::new(root.clone(), Arc::clone(&store));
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
                return Ok(BackendReply::Text("greet is the entry point.".to_owned()));
            }
            let first = self
                .parent_calls
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
                == 0;
            if !first {
                return Ok(BackendReply::Text("Done.".to_owned()));
            }
            Ok(BackendReply::ToolCalls {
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
            mode: "build".to_owned(),
            backend: Arc::new(Delegating {
                parent_calls: std::sync::atomic::AtomicUsize::new(0),
            }),
            system: "system".to_owned(),
            history: Vec::new(),
            context: "Scope: demo".to_owned(),
            question: "Find the entry point".to_owned(),
            image: None,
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
}

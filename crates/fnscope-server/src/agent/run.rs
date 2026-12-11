//! Server execution of one agent turn: scope, registry, model adapter, persistence.

use crate::agent::model::FenceModel;
use crate::agent::permission::ServerPermission;
use crate::agent::stream;
use crate::agent::tools::filesystem::{ListDirTool, ReadFileTool};
use crate::assistant::{AssistantActionEnvelope, AssistantBackend, AssistantMessage};
use fnscope_agent::{
    controller, AgentEvent, ControllerConfig, EventSink, SealingReason, ToolRegistry,
};
use fnscope_store::Store;
use serde_json::{Map, Value};
use std::path::PathBuf;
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
}

struct StoreSink {
    store: Arc<Store>,
    scope_id: String,
    error: Option<String>,
}

impl EventSink for StoreSink {
    fn emit(&mut self, event: AgentEvent) {
        if self.error.is_some() {
            return;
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

    let mut registry = ToolRegistry::new();
    registry.register(Box::new(ReadFileTool::new(input.scan_root.clone())));
    registry.register(Box::new(ListDirTool::new(input.scan_root)));
    for spec in crate::agent::catalog::tools_for_mode(&input.mode) {
        registry.register_spec(spec);
    }
    let mut gate = ServerPermission::new(&scope_id, &input.mode);
    let mut model = FenceModel::new(
        input.backend,
        input.system,
        input.history,
        input.context,
        input.image,
    );
    let mut sink = StoreSink {
        store: Arc::clone(&input.store),
        scope_id: scope_id.clone(),
        error: None,
    };
    let outcome = controller::run(
        &scope_id,
        input.assistant_seq,
        &input.mode,
        &input.question,
        &mut model,
        &registry,
        &mut gate,
        &mut sink,
        &ControllerConfig::default(),
    );
    if let Some(error) = sink.error {
        anyhow::bail!("could not persist an agent event: {error}");
    }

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
    })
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
        struct Native;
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
            backend: Arc::new(Native),
            system: "system".to_owned(),
            history: Vec::new(),
            context: "Scope: demo".to_owned(),
            question: "Create a User schema and greet function".to_owned(),
            image: None,
        })
        .expect("turn");
        assert_eq!(result.actions.len(), 3);
        assert_eq!(result.actions[0].verb, "blueprint");
        assert_eq!(result.actions[0].action, "upsertSchema");
        assert_eq!(result.actions[2].action, "generateCode");
        assert_eq!(result.status, "complete");
        let events = store.list_agent_events("s2", 0).expect("events");
        assert_eq!(
            events
                .iter()
                .filter(|event| event.kind == "ActionProposed")
                .count(),
            3
        );
        assert!(!events.iter().any(|event| event.kind == "ActionFailed"));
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
    fn a_scope_id_is_the_assistant_seq() {
        assert_eq!(format!("s{}", 7), "s7");
        let _ = json!({});
    }
}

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

use super::details::*;
use super::extras::*;
use super::helpers::*;
use super::runtime::*;
use super::support::*;

pub(super) enum ScriptedReply {
    Text(String),
    Calls(String, Vec<NativeToolCall>),
}

pub(super) struct Scripted {
    pub(super) replies: Mutex<Vec<ScriptedReply>>,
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

pub(super) fn temp_root() -> PathBuf {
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
pub(super) fn a_turn_reads_then_archives_a_final_reply_and_seals_the_scope() {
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
pub(super) fn read_file_failure_is_an_observation_not_a_claim() {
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

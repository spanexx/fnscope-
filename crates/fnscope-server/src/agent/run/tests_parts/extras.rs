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
use super::helpers::*;
use super::runtime::*;
use super::support::*;

#[test]
pub(super) fn ui_calls_are_bridged_acknowledged_and_observed_once_without_blocking_final() {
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

pub(super) struct MixedBackend {
    pub(super) step: std::sync::atomic::AtomicUsize,
    pub(super) images: Mutex<Vec<Vec<String>>>,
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
pub(super) fn mock_bridge_headless_turn_mixes_backend_and_frontend_tools_and_seals_final() {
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

pub(super) struct FlowCreateRecordTool;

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

pub(super) struct FlowApproveRecordTool;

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

pub(super) struct FlowRejectRecordTool;

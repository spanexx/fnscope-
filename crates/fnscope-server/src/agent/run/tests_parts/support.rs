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
use super::helpers::*;
use super::runtime::*;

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

pub(super) struct FlowNotifyTool;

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

pub(super) struct FlowAuditTool;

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

pub(super) fn flow_test_registry() -> ToolRegistry {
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
pub(super) fn flow_run_executes_a_four_step_dependent_chain_with_a_conditional_branch_and_logs_trace(
) {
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
    let mut sink = super::super::sink::StoreSink {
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

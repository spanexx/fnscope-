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
use super::extras::*;
use super::helpers::*;
use super::runtime::*;
use super::support::*;

#[test]
pub(super) fn wave1_golden_tool_manifest_and_typed_specs() {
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
        "api.deleteAuth",
        "api.deleteEndpoint",
        "api.deleteScenario",
        "api.listWorkbench",
        "api.loadTest",
        "api.runScenario",
        "api.runStep",
        "api.sendRequest",
        "api.upsertAuth",
        "api.upsertEndpoint",
        "api.upsertScenario",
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
        "change.get",
        "change.list",
        "change.preview",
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
        "strategy.get",
        "strategy.list",
        "strategy.select",
        "terminal.close",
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
pub(super) fn code_mode_registers_code_run_only_with_a_code_context() {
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
        None,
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
        None,
    );
    assert!(
        !legacy.contains("code.run"),
        "only the code tool mode registers code.run"
    );
    let _ = std::fs::remove_dir_all(root);
}

pub(super) struct AckBridge {
    pub(super) commands: Mutex<Vec<UiCommand>>,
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

pub(super) struct UiAndTodo {
    pub(super) calls: std::sync::atomic::AtomicUsize,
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

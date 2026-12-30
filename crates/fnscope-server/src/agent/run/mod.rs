//! Server execution of one agent turn: scope, registry, model adapter, persistence.
//! Loop wiring lives here; the sink, harness and tests live in sibling modules.

mod child;
mod sink;

#[cfg(test)]
mod tests;

use child::ChildHarness;
use sink::StoreSink;

use crate::agent::code_mode::{CodeContext, CodeEntryGate, CodeTool};
use crate::agent::diagnostics::CommandDiagnostics;
use crate::agent::model::FenceModel;
use crate::agent::permission::ServerPermission;
use crate::agent::stream;
use crate::agent::tools::api_workbench;
use crate::agent::tools::app::frontend_tools;
use crate::agent::tools::blueprint::{
    CheckBlueprintTool, DeleteDraftTool, DeleteSchemaTool, EdgeTool, GetDraftTool, GetSchemaTool,
    InspectBlueprintTool, ListDraftsTool, ListSchemasTool, UpsertDraftTool, UpsertSchemaTool,
};
use crate::agent::tools::filesystem::{
    DeleteTempFileTool, ListDirTool, PatchFileTool, ReadFileTool, SearchFileTool, WriteFileTool,
};
use crate::agent::tools::focus::{ClearFocusTool, SetFocusTool};
use crate::agent::tools::graph::{GetFunctionTool, SearchFunctionsTool};
use crate::agent::tools::terminal::TerminalRunTool;
use crate::agent::tools::trace::TraceSymbolTool;
use crate::agent::tools::workspace::{GenerateTool, InvokeTool, ScanTool};
use crate::agent::ui_bridge::{SseUiBridge, UiBridgeTransport};
use crate::assistant::{AssistantBackend, AssistantMessage, AssistantUsage, TurnUsage};
use fnscope_agent::{
    controller, AgentEvent, ControllerConfig, DiscoverHandler, EventSink, ExternalHarness,
    SealingReason, TaskOutcome, TaskRequest, TaskTool, TodoWriteHandler, ToolHandler, ToolRegistry,
};
use fnscope_store::Store;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Everything one turn needs from the already-built assistant layers.
pub struct TurnInput {
    /// Shared store that owns the scope and messages.
    pub store: Arc<Store>,
    /// Assistant session this turn belongs to.
    pub session_id: String,
    /// Assistant message seq, also the `s<N>` scope number.
    pub assistant_seq: i64,
    /// Project root the tools are confined to.
    pub scan_root: PathBuf,
    /// Shared shell registry used by `terminal.run`.
    pub terminal: Arc<crate::terminal::SessionRegistry>,
    /// `plan` or `build`, applied to the tool policy.
    pub mode: String,
    /// `full` or `limited`, applied to the permission policy.
    pub access: String,
    /// Per-session tool allowlist; empty admits every catalog tool.
    pub allowed_tools: Vec<String>,
    /// Hard read-only flag: denies mutations and native shell/edit.
    pub read_only: bool,
    /// Effective tool interface: `mcp`, `cli`, `both` or `code`.
    pub tool_mode: String,
    /// Model backend shared with the archived layers.
    pub backend: Arc<dyn AssistantBackend>,
    /// System prompt built from the archived session.
    pub system: String,
    /// Prior turns sent to the model.
    pub history: Vec<AssistantMessage>,
    /// Rendered project context for this turn.
    pub context: String,
    /// Normalized user question.
    pub question: String,
    /// Optional viewport image for a vision model.
    pub image: Option<String>,
    /// Stop flag shared with the registry, so a stop request ends this turn.
    pub cancel: fnscope_agent::CancelToken,
    /// Coordinator that syncs external edits into the store before sealing.
    pub(crate) rescan: Option<Arc<crate::rescan::RescanCoordinator>>,
    /// Workspace scope id the rescan and change ledger belong to.
    pub project_scope_id: String,
}

/// Result handed back to the assistant response/archive.
pub struct AgentTurnResult {
    /// Durable scope id written to the response.
    pub scope_id: String,
    /// Final prose reply.
    pub answer: String,
    /// Final assistant message status.
    pub status: String,
    /// Sealing reason (`final`, `cancelled`, `step_limit`, `error`, `permission_denied`).
    pub reason: &'static str,
    /// True when a write/patch tool changed the workspace.
    pub wrote: bool,
    /// Engine-reported model for this turn, when captured.
    pub model: Option<String>,
    /// Token usage for this turn, when the engine reported it.
    pub usage: Option<AssistantUsage>,
    /// Wall time spent inside the turn in milliseconds.
    pub duration_ms: i64,
}

/// Runs one bounded ReAct turn and persists its scope, events and reply.
pub fn run_turn(input: TurnInput) -> anyhow::Result<AgentTurnResult> {
    run_turn_with_ui(input, None)
}

/// Runs one turn with an optional runtime-composed UI transport.
///
/// `None` keeps the default loopback SSE bridge; tests and the desktop shell
/// inject another `UiBridgeTransport` without touching handlers or the loop.
pub fn run_turn_with_ui(
    input: TurnInput,
    ui: Option<Arc<dyn UiBridgeTransport>>,
) -> anyhow::Result<AgentTurnResult> {
    let started = Instant::now();
    let scope_id = format!("s{}", input.assistant_seq);
    let ui = ui.unwrap_or_else(|| {
        Arc::new(SseUiBridge::new(
            Arc::clone(&input.store),
            input.session_id.clone(),
            scope_id.clone(),
        ))
    });
    input.store.open_agent_scope(
        &scope_id,
        &input.session_id,
        input.assistant_seq,
        None,
        &input.mode,
        "Execution Scope",
    )?;

    // The checklist is session state: carry the newest TasksUpdated forward so a
    // follow-up turn cannot restart at 0/N and lose completed items.
    let initial_tasks = input
        .store
        .latest_agent_tasks(&input.session_id)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
        .and_then(|value| value.get("tasks").cloned())
        .and_then(|tasks| serde_json::from_value::<Vec<fnscope_agent::TaskItem>>(tasks).ok())
        .unwrap_or_default();

    // Code Mode lends the host state its nested registry cannot rebuild from
    // the registry alone; every other mode leaves it absent.
    let code_context = (input.tool_mode == "code").then(|| CodeContext {
        session_id: input.session_id.clone(),
        access: input.access.clone(),
        rescan: input.rescan.clone(),
        project_scope_id: input.project_scope_id.clone(),
        headless: false,
        allowed_tools: input.allowed_tools.clone(),
        read_only: input.read_only,
    });
    // The parent is the only scope that may delegate; children get no `task`
    // tool, so delegation depth is exactly one.
    let harness: Arc<dyn ExternalHarness> = Arc::new(ChildHarness {
        store: Arc::clone(&input.store),
        session_id: input.session_id.clone(),
        parent_seq: input.assistant_seq,
        root: input.scan_root.clone(),
        terminal: Arc::clone(&input.terminal),
        backend: Arc::clone(&input.backend),
        system: input.system.clone(),
        access: input.access.clone(),
        context: input.context.clone(),
        next_child: AtomicUsize::new(0),
        cancel: input.cancel.clone(),
        ui: Arc::clone(&ui),
        rescan: input.rescan.clone(),
        project_scope_id: input.project_scope_id.clone(),
        allowed_tools: input.allowed_tools.clone(),
        read_only: input.read_only,
    });
    let (outcome, wrote, turn_usage) = execute_scope_with_ui(
        &scope_id,
        input.assistant_seq,
        &input.mode,
        &input.access,
        &input.allowed_tools,
        input.read_only,
        &input.session_id,
        &input.question,
        &input.scan_root,
        &input.terminal,
        &input.store,
        input.backend,
        input.system,
        input.history,
        input.context,
        input.image,
        Some(harness),
        input.cancel.clone(),
        initial_tasks,
        ui,
        &input.tool_mode,
        code_context,
    )?;

    // The bridge executes every tool inside the turn; nothing is archived for a
    // post-seal UI chip runner anymore. Historical rows may still carry actions.
    let status = match outcome.reason {
        SealingReason::Final => "complete",
        _ => "interrupted",
    };
    let duration_ms = started.elapsed().as_millis() as i64;
    // After a mutation, sync any file a tool changed without an invalidating path.
    if wrote {
        if let Some(rescan) = input.rescan.as_ref() {
            if !input.project_scope_id.is_empty() {
                let _ = rescan.rescan(&input.project_scope_id, "agent");
            }
        }
    }
    input.store.update_assistant_message(
        &input.session_id,
        input.assistant_seq,
        status,
        Some(&outcome.answer),
        None,
    )?;
    let usage_json = (!turn_usage.usage.is_empty())
        .then(|| serde_json::to_string(&turn_usage.usage).ok())
        .flatten();
    input.store.set_assistant_message_meta(
        &input.session_id,
        input.assistant_seq,
        turn_usage.model.as_deref(),
        usage_json.as_deref(),
        Some(duration_ms),
    )?;
    input.store.seal_agent_scope(
        &input.session_id,
        &scope_id,
        "sealed",
        outcome.reason.as_str(),
    )?;

    Ok(AgentTurnResult {
        scope_id,
        answer: outcome.answer,
        status: status.to_owned(),
        reason: outcome.reason.as_str(),
        wrote,
        model: turn_usage.model,
        usage: (!turn_usage.usage.is_empty()).then_some(turn_usage.usage),
        duration_ms,
    })
}

/// Everything one controller run needs, shared by the parent and its children.
#[allow(clippy::too_many_arguments)]
/// Runs one controller turn with an injected UI transport (tests or embedders).
#[allow(clippy::too_many_arguments)]
fn execute_scope_with_ui(
    scope_id: &str,
    assistant_seq: i64,
    mode: &str,
    access: &str,
    allowed_tools: &[String],
    read_only: bool,
    session_id: &str,
    question: &str,
    root: &Path,
    terminal: &Arc<crate::terminal::SessionRegistry>,
    store: &Arc<Store>,
    backend: Arc<dyn AssistantBackend>,
    system: String,
    history: Vec<AssistantMessage>,
    context: String,
    image: Option<String>,
    harness: Option<Arc<dyn ExternalHarness>>,
    cancel: fnscope_agent::CancelToken,
    initial_tasks: Vec<fnscope_agent::TaskItem>,
    ui: Arc<dyn UiBridgeTransport>,
    tool_mode: &str,
    code_context: Option<CodeContext>,
) -> anyhow::Result<(fnscope_agent::ControllerOutcome, bool, TurnUsage)> {
    let started = Instant::now();
    let annotation_turn =
        question.contains("@annotation") || context.contains("Annotation context (");
    let harness = harness.filter(|_| !annotation_turn);
    let registry = build_registry_with_code(
        scope_id,
        root,
        terminal,
        store,
        mode,
        tool_mode,
        annotation_turn,
        harness,
        ui,
        &cancel,
        code_context,
    );
    // `code.run` has no effect of its own, so it must start even in plan mode;
    // every other call, including flow steps re-entered through this gate,
    // still evaluates the real plan/access policy.
    let mut gate =
        ServerPermission::for_session(scope_id, mode, access, Arc::clone(store), session_id)
            .with_policy(allowed_tools, read_only);
    let mut code_entry;
    let gate: &mut dyn fnscope_agent::PermissionGate = if tool_mode == "code" {
        code_entry = CodeEntryGate::new(&mut gate);
        &mut code_entry
    } else {
        &mut gate
    };
    let usage = Arc::new(Mutex::new(TurnUsage::default()));
    let tracer = Arc::new(crate::agent::trace::Tracer::new(
        Arc::clone(store),
        session_id.to_owned(),
        scope_id.to_owned(),
        None,
    ));
    tracer.record(
        "turn.start",
        format!(
            "runtime=builtin mode={mode} access={access} tool_mode={tool_mode} project={} question_chars={}",
            root.display(),
            question.chars().count()
        ),
        Some(serde_json::json!({
            "runtime": "builtin",
            "mode": mode,
            "access": access,
            "toolMode": tool_mode,
            "source": "builtin",
            "assistantSeq": assistant_seq,
            "root": root.to_string_lossy(),
            "questionChars": question.chars().count(),
            "contextChars": context.chars().count(),
            "historyCount": history.len(),
            "image": image.is_some(),
        })),
    );
    #[rustfmt::skip]
    let mut model = FenceModel::new(backend, system, history, context, image, Arc::clone(&usage)).with_workspace_root(root.to_path_buf()).with_tracer(Arc::clone(&tracer)).with_cancel(cancel.clone());
    let mut sink = StoreSink {
        store: Arc::clone(store),
        session_id: session_id.to_owned(),
        scope_id: scope_id.to_owned(),
        error: None,
        wrote: false,
    };
    let outcome = controller::run(
        scope_id,
        assistant_seq,
        mode,
        question,
        &mut model,
        &registry,
        gate,
        &mut sink,
        &mut CommandDiagnostics::new(root.to_path_buf(), Arc::clone(store)),
        &ControllerConfig {
            cancel,
            initial_tasks,
            ..ControllerConfig::default()
        },
    );
    if let Some(error) = sink.error {
        anyhow::bail!("could not persist an agent event: {error}");
    }
    let turn_usage = usage
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    // Trace persistence is diagnostic: the tracer swallows store errors, so a
    // failed write never fails a turn that otherwise succeeded.
    let duration_ms = started.elapsed().as_millis() as u64;
    tracer.record(
        "turn.finish",
        format!(
            "reason={} steps={} model={} input_tokens={} output_tokens={} reasoning_tokens={} cached_tokens={} total_tokens={} duration_ms={duration_ms}",
            outcome.reason.as_str(),
            outcome.steps,
            turn_usage.model.as_deref().unwrap_or("unknown"),
            turn_usage.usage.input_tokens,
            turn_usage.usage.output_tokens,
            turn_usage.usage.reasoning_tokens,
            turn_usage.usage.cached_tokens,
            turn_usage.usage.total_tokens,
        ),
        Some(serde_json::json!({
            "reason": outcome.reason.as_str(),
            "steps": outcome.steps,
            "model": turn_usage.model.clone(),
            "inputTokens": turn_usage.usage.input_tokens,
            "outputTokens": turn_usage.usage.output_tokens,
            "reasoningTokens": turn_usage.usage.reasoning_tokens,
            "cachedTokens": turn_usage.usage.cached_tokens,
            "totalTokens": turn_usage.usage.total_tokens,
            "durationMs": duration_ms,
        })),
    );
    Ok((outcome, sink.wrote, turn_usage))
}

/// Builds the tool registry for one scope; only the parent gets `task`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_registry(
    scope_id: &str,
    root: &Path,
    terminal: &Arc<crate::terminal::SessionRegistry>,
    store: &Arc<Store>,
    mode: &str,
    tool_mode: &str,
    annotation_turn: bool,
    harness: Option<Arc<dyn ExternalHarness>>,
    ui: Arc<dyn UiBridgeTransport>,
    cancel: &fnscope_agent::CancelToken,
) -> ToolRegistry {
    build_registry_with_code(
        scope_id,
        root,
        terminal,
        store,
        mode,
        tool_mode,
        annotation_turn,
        harness,
        ui,
        cancel,
        None,
    )
}

/// Builds a registry, optionally adding the Code Mode entry.
///
/// `code` is `None` for every nested registry, which is what makes `code.run`
/// non-recursive. The outer Code Mode turn passes the host context it needs.
#[allow(clippy::too_many_arguments)]
fn build_registry_with_code(
    scope_id: &str,
    root: &Path,
    terminal: &Arc<crate::terminal::SessionRegistry>,
    store: &Arc<Store>,
    mode: &str,
    tool_mode: &str,
    annotation_turn: bool,
    harness: Option<Arc<dyn ExternalHarness>>,
    ui: Arc<dyn UiBridgeTransport>,
    cancel: &fnscope_agent::CancelToken,
    code: Option<CodeContext>,
) -> ToolRegistry {
    let mut registry = ToolRegistry::new();
    // Catalog first so its richer JSON Schemas win over the terse specs carried
    // by the executable adapters. Annotation turns advertise only the guarded set.
    let specs = if annotation_turn {
        crate::agent::catalog::tools_for_annotation_turn()
    } else {
        crate::agent::catalog::tools_for_mode(mode)
    };
    for spec in specs {
        registry.register_spec(spec);
    }
    registry.register(Box::new(
        ReadFileTool::new(root.to_path_buf()).with_store(Arc::clone(store)),
    ));
    registry.register(Box::new(
        SearchFileTool::new(root.to_path_buf()).with_store(Arc::clone(store)),
    ));
    registry.register(Box::new(DeleteTempFileTool::new()));
    registry.register(Box::new(ListDirTool::new(root.to_path_buf())));
    if !annotation_turn {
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
            cancel.clone(),
        )));
        registry.register(Box::new(GenerateTool::new(
            root.to_path_buf(),
            Arc::clone(store),
            cancel.clone(),
        )));
        registry.register(Box::new(InvokeTool::new(root.to_path_buf())));
        registry.register(Box::new(
            TerminalRunTool::new(root.to_path_buf(), Arc::clone(terminal)).with_scope(scope_id),
        ));
        registry.register(Box::new(UpsertSchemaTool::new(
            root.to_path_buf(),
            Arc::clone(store),
        )));
        registry.register(Box::new(UpsertDraftTool::new(
            root.to_path_buf(),
            Arc::clone(store),
        )));
        registry.register(Box::new(DeleteSchemaTool::new(
            root.to_path_buf(),
            Arc::clone(store),
        )));
        registry.register(Box::new(DeleteDraftTool::new(
            root.to_path_buf(),
            Arc::clone(store),
        )));
        registry.register(Box::new(EdgeTool::new(
            root.to_path_buf(),
            Arc::clone(store),
        )));
        registry.register(Box::new(EdgeTool::upsert_alias(
            root.to_path_buf(),
            Arc::clone(store),
        )));
        api_workbench::register(&mut registry, root.to_path_buf(), Arc::clone(store));
    }
    registry.register(Box::new(CheckBlueprintTool::new(
        root.to_path_buf(),
        Arc::clone(store),
    )));
    registry.register(Box::new(InspectBlueprintTool::new(
        root.to_path_buf(),
        Arc::clone(store),
    )));
    registry.register(Box::new(ListSchemasTool::new(
        root.to_path_buf(),
        Arc::clone(store),
    )));
    registry.register(Box::new(ListDraftsTool::new(
        root.to_path_buf(),
        Arc::clone(store),
    )));
    registry.register(Box::new(GetDraftTool::new(
        root.to_path_buf(),
        Arc::clone(store),
    )));
    registry.register(Box::new(GetSchemaTool::new(
        root.to_path_buf(),
        Arc::clone(store),
    )));
    for tool in
        crate::agent::tools::goal::goal_tools(root.to_path_buf(), Arc::clone(store), tool_mode)
    {
        registry.register(tool);
    }
    registry.register(Box::new(SearchFunctionsTool::new(
        root.to_path_buf(),
        Arc::clone(store),
    )));
    registry.register(Box::new(GetFunctionTool::new(
        root.to_path_buf(),
        Arc::clone(store),
    )));
    registry.register(Box::new(TraceSymbolTool::new(Arc::clone(store))));
    for handler in frontend_tools(Arc::clone(&ui), &registry.specs()) {
        let name = handler.spec().name;
        registry.register_frontend_executor(&name, Box::new(handler));
    }
    registry.register(Box::new(SetFocusTool::new(
        root.to_path_buf(),
        Arc::clone(store),
    )));
    registry.register(Box::new(ClearFocusTool));
    if harness.is_some() && !annotation_turn {
        // Only the parent spawns MCP children; nested scopes inherit nothing,
        // and annotation turns never delegate around the write guard.
        crate::agent::mcp::register_configured_mcp(&mut registry);
    }
    if let Some(harness) = harness.filter(|_| !annotation_turn) {
        registry.register(Box::new(TaskTool::new(harness)));
    }
    // Code Mode adds exactly one model-facing tool; its nested registry is
    // built without this context, so a script cannot re-enter Code Mode.
    if let Some(code) = code.filter(|_| tool_mode == "code" && !annotation_turn) {
        registry.register(Box::new(CodeTool::new(
            scope_id,
            root.to_path_buf(),
            Arc::clone(terminal),
            Arc::clone(store),
            mode,
            Arc::clone(&ui),
            cancel.clone(),
            code,
        )));
    }
    // Attach control-plane handlers after every spec exists; discovery must see
    // the one registry, never a second advertised catalog.
    if let Some(spec) = registry.spec("todo_write").cloned() {
        registry.register_handler(spec, Box::new(TodoWriteHandler));
    }
    if let Some(spec) = registry.spec("tools.discover").cloned() {
        let specs = registry.specs();
        registry.register_executor(&spec.name, Box::new(DiscoverHandler::new(specs)));
    }
    registry
}

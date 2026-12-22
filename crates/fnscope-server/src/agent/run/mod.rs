//! Server execution of one agent turn: scope, registry, model adapter, persistence.
//!
//! The loop wiring lives here; the event sink, the child harness and the tests
//! live in sibling modules.

mod child;
mod sink;

#[cfg(test)]
mod tests;

use child::ChildHarness;
use sink::StoreSink;

use crate::agent::diagnostics::CommandDiagnostics;
use crate::agent::model::FenceModel;
use crate::agent::permission::ServerPermission;
use crate::agent::runtime::{sync_workspace, WorkspaceSyncHandle};
use crate::agent::tools::app::frontend_tools;
use crate::agent::tools::blueprint::{
    CheckBlueprintTool, DeleteDraftTool, DeleteSchemaTool, EdgeTool, GetDraftTool, GetSchemaTool,
    ListDraftsTool, ListSchemasTool, UpsertDraftTool, UpsertSchemaTool,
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
use crate::agent::workspace_sync::WorkspaceSync;
use crate::assistant::{AssistantBackend, AssistantMessage, AssistantUsage, TurnUsage};
use fnscope_agent::{
    controller, AgentEvent, ControllerConfig, DiscoverHandler, EventSink, ExternalHarness,
    SealingReason, TaskOutcome, TaskRequest, TaskTool, TodoWriteHandler, ToolHandler, ToolRegistry,
    WorkspaceFlush,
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
    /// Coordinator that syncs tool and external edits into the store.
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

    // The parent is the only scope that may delegate; children get no `task`
    // tool, so delegation depth is exactly one.
    // One workspace gate per turn: the parent and every child share it, so a
    // burst of tool mutations costs one scan instead of one per tool.
    let workspace_sync = input
        .rescan
        .as_ref()
        .filter(|_| !input.project_scope_id.is_empty())
        .map(|rescan| {
            Arc::new(WorkspaceSync::new(
                Some(Arc::clone(rescan)),
                input.project_scope_id.clone(),
            ))
        });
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
        workspace_sync: workspace_sync.clone(),
    });
    let (outcome, wrote, turn_usage) = execute_scope_with_sync(
        &scope_id,
        input.assistant_seq,
        &input.mode,
        &input.access,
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
        workspace_sync.clone(),
    )?;

    // The bridge executes every tool inside the turn; nothing is archived for a
    // post-seal UI chip runner anymore. Historical rows may still carry actions.
    let status = match outcome.reason {
        SealingReason::Final => "complete",
        _ => "interrupted",
    };
    let duration_ms = started.elapsed().as_millis() as i64;
    // The controller flushes at batch boundaries; this final pass covers a
    // mutation that outlived its batch (cancel, model error) and is a no-op
    // when nothing is dirty, so a DB-only turn never walks the tree.
    if let Some(sync) = workspace_sync.as_ref() {
        let _ = sync_workspace(&WorkspaceSyncHandle::batched(Arc::clone(sync)), "agent");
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

/// Runs one controller turn with an injected UI transport (tests or embedders).
///
/// Kept as the workspace-less entry point so existing embedders and tests do
/// not need to know about the deferred scan gate.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn execute_scope_with_ui(
    scope_id: &str,
    assistant_seq: i64,
    mode: &str,
    access: &str,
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
) -> anyhow::Result<(fnscope_agent::ControllerOutcome, bool, TurnUsage)> {
    execute_scope_with_sync(
        scope_id,
        assistant_seq,
        mode,
        access,
        session_id,
        question,
        root,
        terminal,
        store,
        backend,
        system,
        history,
        context,
        image,
        harness,
        cancel,
        initial_tasks,
        ui,
        None,
    )
}

/// Everything one controller run needs, shared by the parent and its children.
///
/// `workspace_sync` is the turn's single scan owner; `None` keeps the
/// historical immediate-rescan behavior for tests, MCP and external harnesses.
#[allow(clippy::too_many_arguments)]
fn execute_scope_with_sync(
    scope_id: &str,
    assistant_seq: i64,
    mode: &str,
    access: &str,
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
    workspace_sync: Option<Arc<WorkspaceSync>>,
) -> anyhow::Result<(fnscope_agent::ControllerOutcome, bool, TurnUsage)> {
    let started = Instant::now();
    let annotation_turn =
        question.contains("@annotation") || context.contains("Annotation context (");
    let harness = harness.filter(|_| !annotation_turn);
    let registry = build_registry_with_sync(
        scope_id,
        root,
        terminal,
        store,
        mode,
        "mcp",
        annotation_turn,
        harness,
        ui,
        &cancel,
        workspace_sync.clone(),
    );
    let mut gate =
        ServerPermission::for_session(scope_id, mode, access, Arc::clone(store), session_id);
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
            "runtime=builtin mode={mode} access={access} project={} question_chars={}",
            root.display(),
            question.chars().count()
        ),
        Some(serde_json::json!({
            "runtime": "builtin",
            "mode": mode,
            "access": access,
            "source": "builtin",
            "assistantSeq": assistant_seq,
            "root": root.to_string_lossy(),
            "questionChars": question.chars().count(),
            "contextChars": context.chars().count(),
            "historyCount": history.len(),
            "image": image.is_some(),
        })),
    );
    let mut model = FenceModel::new(backend, system, history, context, image, Arc::clone(&usage))
        .with_tracer(Arc::clone(&tracer));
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
        &mut gate,
        &mut sink,
        &mut CommandDiagnostics::new(root.to_path_buf(), Arc::clone(store)),
        &ControllerConfig {
            cancel,
            initial_tasks,
            // The controller flushes the same gate the tools mark, so a batch
            // of mutations becomes one scan and reads see the fresh graph.
            workspace_flush: workspace_sync
                .as_ref()
                .map(|sync| -> Arc<dyn WorkspaceFlush> { sync.clone() }),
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
    build_registry_with_sync(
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

/// Builds the registry and hands the turn's workspace gate to tools that write.
///
/// `None` keeps the historical immediate rescan, which is what MCP, external
/// harnesses and tests rely on.
#[allow(clippy::too_many_arguments)]
fn build_registry_with_sync(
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
    workspace_sync: Option<Arc<WorkspaceSync>>,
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
        registry.register(Box::new(
            WriteFileTool::new(root.to_path_buf(), Arc::clone(store))
                .with_workspace_sync(workspace_sync.clone()),
        ));
        registry.register(Box::new(
            PatchFileTool::new(root.to_path_buf(), Arc::clone(store))
                .with_workspace_sync(workspace_sync.clone()),
        ));
        registry.register(Box::new(ScanTool::new(
            root.to_path_buf(),
            Arc::clone(store),
            cancel.clone(),
        )));
        registry.register(Box::new(
            GenerateTool::new(root.to_path_buf(), Arc::clone(store), cancel.clone())
                .with_workspace_sync(workspace_sync.clone()),
        ));
        registry.register(Box::new(
            InvokeTool::new(root.to_path_buf()).with_workspace_sync(workspace_sync),
        ));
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
    }
    registry.register(Box::new(CheckBlueprintTool::new(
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

//! Tool-registry assembly for one scope; kept separate so the run loop stays small.

use super::*;
use crate::agent::tools::terminal_close::TerminalCloseTool;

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
        None,
    )
}

/// Builds a registry with wait/question tools for a durable session.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_registry_with_orchestrator(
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
    orchestrator: Option<crate::agent::orchestrator_tools::OrchestratorTools>,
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
        orchestrator,
    )
}

/// Builds a registry, optionally adding the Code Mode entry.
///
/// `code` is `None` for every nested registry, which is what makes `code.run`
/// non-recursive. The outer Code Mode turn passes the host context it needs.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_registry_with_code(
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
    orchestrator: Option<crate::agent::orchestrator_tools::OrchestratorTools>,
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
            TerminalRunTool::new(root.to_path_buf(), Arc::clone(terminal))
                .with_scope(scope_id)
                .with_store(Arc::clone(store)),
        ));
        registry.register(Box::new(TerminalCloseTool::new(Arc::clone(terminal))));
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
    if let Some(ctx) = orchestrator.filter(|_| !annotation_turn) {
        crate::agent::orchestrator_tools::register(&mut registry, ctx.clone());
        crate::agent::subagents::register(&mut registry, ctx);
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

//! Builds the nested Code Mode registry with the durable session tools included.

use super::*;
use crate::agent::orchestrator_tools::OrchestratorTools;

/// Builds the nested registry: every normal tool plus waits/questions when allowed.
#[allow(clippy::too_many_arguments)]
pub(super) fn build_nested_registry(
    scope_id: &str,
    root: &Path,
    terminal: &Arc<crate::terminal::SessionRegistry>,
    store: &Arc<Store>,
    mode: &str,
    ui: &Arc<dyn UiBridgeTransport>,
    cancel: &CancelToken,
    context: &CodeContext,
) -> ToolRegistry {
    let orchestrator = (!context.read_only).then(|| {
        let turn_id = store
            .turn_for_scope(&context.session_id, scope_id)
            .ok()
            .flatten()
            .map(|turn| turn.id);
        OrchestratorTools {
            store: Arc::clone(store),
            project_scope_id: context.project_scope_id.clone(),
            session_id: context.session_id.clone(),
            turn_id,
            scope_id: scope_id.to_owned(),
            subagent: None,
        }
    });
    // MCP is the normal tool set here; Code Mode only changes what the model
    // may call directly, not the tools a script can drive.
    crate::agent::run::build_registry_with_orchestrator(
        scope_id,
        root,
        terminal,
        store,
        mode,
        "mcp",
        false,
        None,
        Arc::clone(ui),
        cancel,
        orchestrator,
    )
}

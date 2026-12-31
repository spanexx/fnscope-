//! Registry assembly for the MCP bridge, including waits/questions for live turns.

use super::mcp_bridge::McpContext;
use super::orchestrator_tools::OrchestratorTools;
use super::run;
use fnscope_agent::{CancelToken, ToolRegistry};
use std::sync::Arc;

impl McpContext {
    /// Builds the exact registry the built-in agent would use for this scope.
    pub(super) fn registry(&self) -> ToolRegistry {
        let cancel = CancelToken::new();
        let orchestrator = (!self.read_only).then(|| {
            let turn_id = self
                .store
                .turn_for_scope(&self.session_id, &self.tool_scope_id)
                .ok()
                .flatten()
                .map(|turn| turn.id);
            OrchestratorTools {
                store: Arc::clone(&self.store),
                project_scope_id: self.scope_id.clone(),
                session_id: self.session_id.clone(),
                turn_id,
                scope_id: self.tool_scope_id.clone(),
                subagent: None,
            }
        });
        run::build_registry_with_orchestrator(
            &self.tool_scope_id,
            &self.root,
            &self.terminal,
            &self.store,
            "build",
            &self.tool_mode,
            false,
            None,
            Arc::clone(&self.ui),
            &cancel,
            orchestrator,
        )
    }
}

use crate::assistant::{AssistantBackend, AssistantMessage, AssistantUsage};
use fnscope_store::Store;
use std::path::PathBuf;
use std::sync::Arc;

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

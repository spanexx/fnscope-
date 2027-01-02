//! Local sub-agent harness: one child scope per task.
//!
//! A child gets a fresh transcript, the task prompt and the policy implied by
//! its sub-agent type. It never receives the `task` tool, so depth is one.

use super::*;
use std::path::PathBuf;

/// Runs one delegated task in scope `s<parent>.<k>` with isolated context.
pub(super) struct ChildHarness {
    /// Shared store that owns both the parent and child scopes.
    pub(super) store: Arc<Store>,
    /// Assistant session the child scope belongs to.
    pub(super) session_id: String,
    /// Parent assistant sequence, used to build `s<parent>.<k>`.
    pub(super) parent_seq: i64,
    /// Project root the child may read and mutate.
    pub(super) root: PathBuf,
    /// Access level inherited from the parent turn.
    pub(super) access: String,
    /// Per-session tool allowlist inherited from the parent turn.
    pub(super) allowed_tools: Vec<String>,
    /// Hard read-only flag inherited from the parent turn.
    pub(super) read_only: bool,
    /// Shared shell registry for child commands.
    pub(super) terminal: Arc<crate::terminal::SessionRegistry>,
    /// Same model backend as the parent.
    pub(super) backend: Arc<dyn AssistantBackend>,
    /// System prompt inherited from the parent.
    pub(super) system: String,
    /// Project context inherited from the parent.
    pub(super) context: String,
    /// Monotonic child counter, one per delegated task.
    pub(super) next_child: AtomicUsize,
    /// Parent turn's stop flag; a cancelled parent stops its children too.
    pub(super) cancel: fnscope_agent::CancelToken,
    /// Same UI transport as the parent, so child frontend tools use the same runtime.
    pub(super) ui: Arc<dyn UiBridgeTransport>,
    /// Coordinator so child mutations sync the graph too.
    pub(super) rescan: Option<Arc<crate::rescan::RescanCoordinator>>,
    /// Workspace scope id shared with the parent turn.
    pub(super) project_scope_id: String,
}

impl ExternalHarness for ChildHarness {
    fn run(&self, request: &TaskRequest) -> Result<TaskOutcome, String> {
        let index = self.next_child.fetch_add(1, Ordering::SeqCst) + 1;
        let scope_id = format!("s{}.{}", self.parent_seq, index);
        let parent = format!("s{}", self.parent_seq);
        let mode = if request.subagent_type == "build" {
            "build"
        } else {
            "plan"
        };
        self.store
            .open_agent_scope(
                &scope_id,
                &self.session_id,
                self.parent_seq,
                Some(&parent),
                mode,
                &request.description,
            )
            .map_err(|error| error.to_string())?;
        let (outcome, wrote, _) = execute_scope_with_ui(
            &scope_id,
            self.parent_seq,
            mode,
            &self.access,
            &self.allowed_tools,
            self.read_only,
            &self.session_id,
            &request.prompt,
            &self.root,
            &self.terminal,
            &self.store,
            Arc::clone(&self.backend),
            self.system.clone(),
            Vec::new(),
            self.context.clone(),
            None,
            None,
            self.cancel.clone(),
            Vec::new(),
            Arc::clone(&self.ui),
            "mcp",
            None,
        )
        .map_err(|error| error.to_string())?;
        if wrote {
            if let Some(rescan) = self.rescan.as_ref() {
                let _ = rescan.rescan(&self.project_scope_id, "agent");
            }
        }
        self.store
            .seal_agent_scope(
                &self.session_id,
                &scope_id,
                "sealed",
                outcome.reason.as_str(),
            )
            .map_err(|error| error.to_string())?;
        Ok(TaskOutcome {
            scope_id,
            answer: outcome.answer,
            steps: outcome.steps,
            sealed: outcome.reason.as_str().to_owned(),
        })
    }
}

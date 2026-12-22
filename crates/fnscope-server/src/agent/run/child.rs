//! Local sub-agent harness: one child scope per task.
//!
//! A child gets a fresh transcript, the task prompt and the policy implied by
//! its sub-agent type. It never receives the `task` tool, so depth is one.

use super::*;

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
    /// Parent turn's single scan owner, shared so children never scan twice.
    pub(super) workspace_sync: Option<Arc<crate::agent::workspace_sync::WorkspaceSync>>,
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
        let (outcome, _wrote, _) = execute_scope_with_sync(
            &scope_id,
            self.parent_seq,
            mode,
            &self.access,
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
            self.workspace_sync.clone(),
        )
        .map_err(|error| error.to_string())?;
        // The controller flushed each batch; this covers a mutation left by a
        // cancelled or errored child and is a no-op when nothing is dirty.
        if let Some(sync) = self.workspace_sync.as_ref() {
            let _ = sync_workspace(&WorkspaceSyncHandle::batched(Arc::clone(sync)), "agent");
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

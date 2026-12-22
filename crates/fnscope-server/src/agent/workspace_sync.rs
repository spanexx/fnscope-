//! One owner for deferred workspace rescans.
//!
//! Tools used to rescan the whole project after every write while the turn
//! rescanned again at the end. This gate records what a tool changed and lets
//! the controller (or the agent loop) flush once per batch through the same
//! single-flight coordinator every other graph trigger uses.

use crate::rescan::RescanCoordinator;
use fnscope_agent::WorkspaceFlush;
use fnscope_store::GraphChangeSummary;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

/// The slice of the coordinator a sync needs; a seam so tests count flushes.
trait RescanTrigger: Send + Sync {
    /// Runs the full pipeline for one scope unless its tree is unchanged.
    fn rescan(&self, scope_id: &str, source: &str) -> Result<GraphChangeSummary, String>;
}

impl RescanTrigger for RescanCoordinator {
    fn rescan(&self, scope_id: &str, source: &str) -> Result<GraphChangeSummary, String> {
        RescanCoordinator::rescan(self, scope_id, source)
    }
}

/// Coerces the concrete coordinator into the seam's trait object.
fn as_trigger(coordinator: Arc<RescanCoordinator>) -> Arc<dyn RescanTrigger> {
    coordinator
}

/// Pending work: a pathless mutation (live invoke side effects) still needs a scan.
#[derive(Default)]
struct Dirty {
    /// True once any mutation was noted; gates the one coordinator call.
    pending: bool,
    /// Paths the batch touched, kept for diagnostics and future UI use.
    paths: BTreeSet<String>,
}

/// Batches graph invalidations for one workspace scope.
///
/// The parent turn and every child scope share one instance, so a nested
/// mutation is covered by the parent's flush instead of scanning on its own.
pub(crate) struct WorkspaceSync {
    /// Single-flight coordinator; `None` in store-less embeds and unit tests.
    rescan: Option<Arc<dyn RescanTrigger>>,
    /// Project scope id (`project-...`), never the `s<N>` execution scope id.
    project_scope_id: String,
    /// Pending mutations; held briefly and never across a scan.
    dirty: Mutex<Dirty>,
}

impl WorkspaceSync {
    /// Builds the gate for one workspace scope.
    pub(crate) fn new(
        rescan: Option<Arc<RescanCoordinator>>,
        project_scope_id: impl Into<String>,
    ) -> Self {
        let rescan = rescan.map(as_trigger);
        Self {
            rescan,
            project_scope_id: project_scope_id.into(),
            dirty: Mutex::new(Dirty::default()),
        }
    }

    /// Records a successful on-disk mutation and the paths it touched.
    ///
    /// Empty paths still mark the batch dirty because some mutations (a live
    /// function invoke) change the tree without naming a file.
    pub(crate) fn note<I: IntoIterator<Item = String>>(&self, paths: I) {
        let mut dirty = self.lock();
        for path in paths {
            let trimmed = path.trim();
            if !trimmed.is_empty() {
                dirty.paths.insert(trimmed.to_owned());
            }
        }
        dirty.pending = true;
    }

    /// Records a mutation that cannot name its paths.
    pub(crate) fn mark_dirty(&self) {
        self.note(std::iter::empty::<String>());
    }

    /// True while a deferred mutation still needs a scan.
    pub(crate) fn is_dirty(&self) -> bool {
        self.lock().pending
    }

    /// Runs one pending scan through the coordinator.
    ///
    /// The dirty state is taken under the lock and the lock is released before
    /// scanning, so a note that arrives during the scan stays pending for the
    /// next flush instead of being lost or blocking the writer.
    pub(crate) fn flush(&self, source: &str) -> Option<GraphChangeSummary> {
        let paths = {
            let mut dirty = self.lock();
            if !dirty.pending {
                return None;
            }
            dirty.pending = false;
            std::mem::take(&mut dirty.paths)
        };
        let rescan = self.rescan.as_ref()?;
        match rescan.rescan(&self.project_scope_id, source) {
            Ok(summary) => Some(summary),
            Err(error) => {
                // The next mutation re-marks the scope; retrying here would only
                // repeat a failure the caller cannot fix mid-turn.
                eprintln!(
                    "[workspace-sync] scope={} source={} paths={} rescan failed: {error}",
                    self.project_scope_id,
                    source,
                    paths.len()
                );
                None
            }
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Dirty> {
        self.dirty
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl WorkspaceFlush for WorkspaceSync {
    fn flush(&self, source: &str) {
        let _ = WorkspaceSync::flush(self, source);
    }

    fn is_dirty(&self) -> bool {
        WorkspaceSync::is_dirty(self)
    }
}

impl std::fmt::Debug for WorkspaceSync {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WorkspaceSync")
            .field("project_scope_id", &self.project_scope_id)
            .field("dirty", &self.is_dirty())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct CountingTrigger {
        calls: AtomicUsize,
        seen: Mutex<Vec<(String, String)>>,
    }

    impl RescanTrigger for CountingTrigger {
        fn rescan(&self, scope_id: &str, source: &str) -> Result<GraphChangeSummary, String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.seen
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push((scope_id.to_owned(), source.to_owned()));
            Ok(GraphChangeSummary::default())
        }
    }

    fn sync_with(trigger: &Arc<CountingTrigger>) -> WorkspaceSync {
        let trigger: Arc<dyn RescanTrigger> = trigger.clone();
        WorkspaceSync {
            rescan: Some(trigger),
            project_scope_id: "project-test".to_owned(),
            dirty: Mutex::new(Dirty::default()),
        }
    }

    #[test]
    fn a_batch_of_notes_flushes_exactly_once_and_forwards_the_source() {
        let trigger = Arc::new(CountingTrigger::default());
        let sync = sync_with(&trigger);
        sync.note(["src/a.rs".to_owned()]);
        sync.note(["src/b.rs".to_owned()]);
        assert!(sync.is_dirty());
        assert!(sync.flush("tool").is_some());
        assert!(sync.flush("tool").is_none());
        assert!(!sync.is_dirty());
        assert_eq!(trigger.calls.load(Ordering::SeqCst), 1);
        let seen = trigger
            .seen
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        assert_eq!(seen, vec![("project-test".to_owned(), "tool".to_owned())]);
    }

    #[test]
    fn a_clean_sync_never_calls_the_coordinator() {
        let trigger = Arc::new(CountingTrigger::default());
        let sync = sync_with(&trigger);
        assert!(sync.flush("agent").is_none());
        assert_eq!(trigger.calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_pathless_mutation_still_needs_a_scan() {
        let trigger = Arc::new(CountingTrigger::default());
        let sync = sync_with(&trigger);
        sync.mark_dirty();
        assert!(sync.is_dirty());
        assert!(sync.flush("agent").is_some());
        assert_eq!(trigger.calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn the_controller_trait_flushes_through_the_same_gate() {
        let trigger = Arc::new(CountingTrigger::default());
        let sync = sync_with(&trigger);
        let gate: &dyn WorkspaceFlush = &sync;
        sync.note(["src/a.rs".to_owned()]);
        gate.flush("tool");
        assert_eq!(trigger.calls.load(Ordering::SeqCst), 1);
        assert!(!gate.is_dirty());
    }
}

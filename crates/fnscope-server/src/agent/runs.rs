//! Live-turn registry: the one place that can stop a running agent turn.
//!
//! A turn is a blocking task started by the ask route, so the HTTP connection is
//! not its owner. The registry maps each turn to its project root and a
//! cancellation token, which a stop request or a project deletion can trigger.

use fnscope_agent::CancelToken;
use std::collections::HashMap;
use std::sync::Mutex;

/// One registered turn: which project root it belongs to and how to stop it.
struct RunEntry {
    /// Canonical project root, used to cancel every turn of one project.
    root: String,
    /// Cooperative stop flag handed to the controller.
    token: CancelToken,
}

/// Tracks every in-flight agent turn for this server process.
#[derive(Default)]
pub struct AgentRuns {
    /// Keyed by `root + execution scope id`, so two projects cannot collide.
    entries: Mutex<HashMap<String, RunEntry>>,
}

impl AgentRuns {
    /// Builds an empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers one turn and returns the token the controller must poll.
    ///
    /// Replacing an existing entry for the same key cancels the old token first:
    /// a retried scope id must never leave an uncancellable run behind.
    pub fn begin(&self, root: &str, scope_id: &str) -> CancelToken {
        let token = CancelToken::new();
        self.register(root, scope_id, token.clone());
        token
    }

    /// Registers an existing turn-owned cancel token for one live run.
    ///
    /// Replacing an existing entry for the same key cancels the old token first.
    pub fn register(&self, root: &str, scope_id: &str, token: CancelToken) {
        let key = run_key(root, scope_id);
        let mut entries = self.lock();
        if let Some(previous) = entries.get(&key) {
            previous.token.cancel();
        }
        entries.insert(
            key,
            RunEntry {
                root: root.to_owned(),
                token,
            },
        );
    }

    /// Retires one turn, but only when the entry still holds this exact token.
    pub fn end(&self, root: &str, scope_id: &str, token: &CancelToken) {
        let key = run_key(root, scope_id);
        let mut entries = self.lock();
        if entries
            .get(&key)
            .is_some_and(|entry| entry.token.same_as(token))
        {
            entries.remove(&key);
        }
    }

    /// Cancels every live turn whose project root is `root`; returns how many.
    pub fn cancel_root(&self, root: &str) -> usize {
        let entries = self.lock();
        let mut cancelled = 0;
        for entry in entries.values().filter(|entry| entry.root == root) {
            entry.token.cancel();
            cancelled += 1;
        }
        cancelled
    }

    /// Live turns for one project root; a delete waits until this reaches zero.
    pub fn active_for_root(&self, root: &str) -> usize {
        let entries = self.lock();
        entries.values().filter(|entry| entry.root == root).count()
    }
}

impl AgentRuns {
    /// Poisoned locks carry no partial state that matters here.
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, RunEntry>> {
        self.entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Stable key for one turn: the root plus the execution scope id.
fn run_key(root: &str, scope_id: &str) -> String {
    format!("{root}\n{scope_id}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancel_only_touches_the_matching_root() {
        let runs = AgentRuns::new();
        let first = runs.begin("/work/alpha", "s1");
        let second = runs.begin("/work/beta", "s1");
        assert_eq!(runs.cancel_root("/work/alpha"), 1);
        assert!(first.is_cancelled());
        assert!(!second.is_cancelled());
        assert_eq!(runs.active_for_root("/work/beta"), 1);
    }

    #[test]
    fn cancelling_a_registered_external_token_cancels_only_that_run() {
        let runs = AgentRuns::new();
        let token = CancelToken::new();
        runs.register("/work/alpha", "s9", token.clone());
        assert_eq!(runs.active_for_root("/work/alpha"), 1);
        assert_eq!(runs.cancel_root("/work/alpha"), 1);
        assert!(token.is_cancelled());
        runs.end("/work/alpha", "s9", &token);
        assert_eq!(runs.active_for_root("/work/alpha"), 0);
    }

    #[test]
    fn ending_with_a_foreign_token_keeps_the_live_entry() {
        let runs = AgentRuns::new();
        let token = runs.begin("/work/alpha", "s2");
        runs.end("/work/alpha", "s2", &CancelToken::new());
        assert_eq!(runs.active_for_root("/work/alpha"), 1);
        runs.end("/work/alpha", "s2", &token);
        assert_eq!(runs.active_for_root("/work/alpha"), 0);
    }

    #[test]
    fn reusing_a_scope_id_cancels_the_previous_token() {
        let runs = AgentRuns::new();
        let previous = runs.begin("/work/alpha", "s3");
        let current = runs.begin("/work/alpha", "s3");
        assert!(previous.is_cancelled());
        assert!(!current.is_cancelled());
        assert_eq!(runs.active_for_root("/work/alpha"), 1);
    }
}

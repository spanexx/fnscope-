//! Server-owned polling watcher for external edits.
//!
//! Desktop and browser servers have no CLI watcher, so this thread is the only
//! thing that notices a shell or editor write. It reuses the scanner's filtered
//! walk and asks the rescan coordinator, which coalesces bursts.

use crate::rescan::{scan_fingerprint, RescanCoordinator};
use crate::workspace::ScopeRegistry;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Metadata poll cadence; short enough for live feedback, long enough to be cheap.
const POLL_INTERVAL: Duration = Duration::from_millis(750);
/// Quiet window after the first observed change before one rescan runs.
const SETTLE: Duration = Duration::from_millis(300);

/// One scope's last seen tree and the first time a difference was observed.
struct WatchState {
    last: String,
    changed_since: Option<Instant>,
}

/// Keeps the watcher thread stoppable by the server's shutdown.
pub(crate) struct WatcherHandle {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl WatcherHandle {
    /// Signals the poll loop and waits for it to leave.
    pub(crate) fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for WatcherHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Starts one watcher thread over every stored scope; the first poll is baseline.
pub(crate) fn spawn(
    coordinator: Arc<RescanCoordinator>,
    registry: Arc<ScopeRegistry>,
) -> WatcherHandle {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stop);
    let thread = std::thread::Builder::new()
        .name("fnscope-scope-watch".to_owned())
        .spawn(move || {
            let mut states: HashMap<String, WatchState> = HashMap::new();
            while !flag.load(Ordering::SeqCst) {
                for scope in registry.scopes() {
                    if scope.project_root.is_none() {
                        continue;
                    }
                    let Ok(fingerprint) = scan_fingerprint(&scope.scan_root) else {
                        continue;
                    };
                    match states.get_mut(&scope.id) {
                        None => {
                            // Baseline: the first poll never fakes a change.
                            states.insert(
                                scope.id.clone(),
                                WatchState {
                                    last: fingerprint,
                                    changed_since: None,
                                },
                            );
                        }
                        Some(state) => {
                            if state.last == fingerprint {
                                state.changed_since = None;
                            } else {
                                let since = *state.changed_since.get_or_insert_with(Instant::now);
                                if since.elapsed() >= SETTLE {
                                    // Keep the pre-scan fingerprint: a write during
                                    // the scan differs and triggers the next poll.
                                    state.last = fingerprint;
                                    state.changed_since = None;
                                    let _ = coordinator.rescan(&scope.id, "watcher");
                                }
                            }
                        }
                    }
                }
                std::thread::sleep(POLL_INTERVAL);
            }
        })
        .ok();
    WatcherHandle { stop, thread }
}

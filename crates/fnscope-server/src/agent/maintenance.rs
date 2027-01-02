//! Automatic storage maintenance: retention sweep and bounded page reclaim.

use std::sync::Arc;
use std::time::Duration;

use crate::AppState;

const MAINTENANCE_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
const RECLAIM_PAGE_BUDGET: u32 = 4096;

/// Runs one retention sweep and marks freed pages for incremental vacuum.
pub(crate) fn run_once(state: &AppState) {
    let Some(store) = state.registry.store() else {
        return;
    };
    if let Err(error) = store.apply_retention() {
        eprintln!("[maintenance] retention sweep failed: {error}");
    }
    if let Err(error) = store.reclaim_pages(RECLAIM_PAGE_BUDGET) {
        eprintln!("[maintenance] page reclaim failed: {error}");
    }
}

/// Spawns the periodic maintenance loop for one server runtime.
pub(crate) fn spawn_loop(state: Arc<AppState>) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(MAINTENANCE_INTERVAL);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        ticker.tick().await;
        loop {
            ticker.tick().await;
            let state = Arc::clone(&state);
            let _ = tokio::task::spawn_blocking(move || run_once(&state)).await;
        }
    });
}

//! Claim fencing, freshness revalidation and heartbeat helpers for watcher dispatch.

use crate::*;
use std::sync::Arc;
use std::time::Duration;

pub(crate) fn finish_claim_on_stop(
    store: &fnscope_store::Store,
    project_scope: &str,
    claim: Option<&watchers::CountdownClaim>,
    status: &str,
    outcome: &str,
) {
    if let Some(claim) = claim {
        let _ = store.finish_watcher_claim(project_scope, &claim.claim_id, status, outcome);
    }
}

pub(crate) fn stop_stale_claim(
    state: &AppState,
    store: &fnscope_store::Store,
    project_scope: &str,
    watcher_id: &str,
    claim: &watchers::CountdownClaim,
    freshness: &fnscope_model::WatcherFreshness,
) {
    let (reason, message) = watchers::freshness_stop(freshness);
    let _ = store.finish_watcher_claim(project_scope, &claim.claim_id, "superseded", &message);
    state
        .watcher_presence
        .record_stop(project_scope, watcher_id, &reason, &message);
}

pub(crate) fn check_claim_fresh(
    state: &AppState,
    store: &fnscope_store::Store,
    scope: &ScopeConfig,
    project_scope: &str,
    watcher_id: &str,
    claim: &watchers::CountdownClaim,
) -> bool {
    let freshness = watchers::freshness_for_claim(store, scope, claim);
    if freshness.is_fresh() {
        return true;
    }
    stop_stale_claim(state, store, project_scope, watcher_id, claim, &freshness);
    false
}

pub(crate) enum ClaimAttempt {
    Ready(fnscope_store::WatcherClaim),
    Stopped,
}

pub(crate) async fn acquire_claim_after_queue(
    state: &Arc<AppState>,
    store: &Arc<fnscope_store::Store>,
    scope: &ScopeConfig,
    project_scope: &str,
    watcher_id: &str,
    lease: &agent::turns::TurnLease,
    claim: &watchers::CountdownClaim,
) -> ClaimAttempt {
    if !check_claim_fresh(state, store, scope, project_scope, watcher_id, claim) {
        lease.finish(
            "cancelled",
            Some("watcher prompt became stale while queued"),
        );
        return ClaimAttempt::Stopped;
    }
    let store_for_claim = Arc::clone(store);
    let project_for_claim = project_scope.to_owned();
    let claim_id = claim.claim_id.clone();
    let generation = claim.generation;
    let dispatched = tokio::task::spawn_blocking(move || {
        store_for_claim.claim_watcher_dispatch(&project_for_claim, &claim_id, generation)
    })
    .await
    .ok()
    .and_then(Result::ok)
    .flatten();
    let Some(claim_row) = dispatched else {
        lease.finish("cancelled", Some("watcher claim lost before dispatch"));
        let _ = store.finish_watcher_claim(
            project_scope,
            &claim.claim_id,
            "superseded",
            "claim lost to another owner",
        );
        state.watcher_presence.record_stop(
            project_scope,
            watcher_id,
            "claim_lost",
            "Stopped: another watcher already owns this work.",
        );
        return ClaimAttempt::Stopped;
    };
    let turn_id = lease.id().to_owned();
    let store_for_running = Arc::clone(store);
    let project_for_running = project_scope.to_owned();
    let claim_id_for_running = claim_row.claim_id.clone();
    let generation_for_running = claim_row.generation;
    let running = tokio::task::spawn_blocking(move || {
        store_for_running.mark_watcher_claim_running(
            &project_for_running,
            &claim_id_for_running,
            generation_for_running,
            Some(&turn_id),
        )
    })
    .await
    .ok()
    .and_then(Result::ok)
    .unwrap_or(false);
    if !running {
        lease.finish("cancelled", Some("watcher claim fence lost"));
        state.watcher_presence.record_stop(
            project_scope,
            watcher_id,
            "claim_lost",
            "Stopped: another watcher already owns this work.",
        );
        return ClaimAttempt::Stopped;
    }
    ClaimAttempt::Ready(claim_row)
}

pub(crate) fn start_claim_heartbeat(
    store: Arc<fnscope_store::Store>,
    project_scope: String,
    claim: &fnscope_store::WatcherClaim,
) -> (
    tokio::sync::oneshot::Sender<()>,
    tokio::task::JoinHandle<()>,
) {
    let claim_id = claim.claim_id.clone();
    let generation = claim.generation;
    let (tx, mut rx) = tokio::sync::oneshot::channel::<()>();
    let handle = tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(5));
        ticker.tick().await;
        loop {
            tokio::select! {
                _ = ticker.tick() => {
                    let store = Arc::clone(&store);
                    let project = project_scope.clone();
                    let claim_id = claim_id.clone();
                    let _ = tokio::task::spawn_blocking(move || {
                        store.heartbeat_watcher_claim(&project, &claim_id, generation, 30)
                    }).await;
                }
                _ = &mut rx => break,
            }
        }
    });
    (tx, handle)
}

pub(crate) async fn complete_claim_after_turn(
    store: &Arc<fnscope_store::Store>,
    project_scope: &str,
    claim: &fnscope_store::WatcherClaim,
    success: bool,
) -> bool {
    let status = if success { "done" } else { "failed" };
    let outcome = if success {
        "completed".to_owned()
    } else {
        "dispatch failed".to_owned()
    };
    let store = Arc::clone(store);
    let project_scope = project_scope.to_owned();
    let claim_id = claim.claim_id.clone();
    let generation = claim.generation;
    tokio::task::spawn_blocking(move || {
        store.complete_watcher_claim(&project_scope, &claim_id, generation, status, &outcome)
    })
    .await
    .ok()
    .and_then(Result::ok)
    .unwrap_or(false)
}

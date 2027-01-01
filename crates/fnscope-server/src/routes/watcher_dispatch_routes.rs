use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use super::watcher_dispatch_claims::*;
use crate::*;
use axum::body::{Body, Bytes};
use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, Path as AxumPath, Query, Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use base64::Engine as _;
use fnscope_model::{
    DraftFnRecord, FnGraph, FnRecord, InvokeRequest, InvokeResponse, ProjectBlueprint,
    SchemaRecord, TraceEntry,
};
use fnscope_store::{
    CreateDraftOutcome, CreateSchemaOutcome, DeleteDraftOutcome, DeleteSchemaOutcome,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio_stream::wrappers::errors::BroadcastStreamRecvError;
use tokio_stream::wrappers::{BroadcastStream, ReceiverStream};
use tokio_stream::StreamExt as _;

/// Drives one pending countdown task until it fires, is paused, or is cancelled.
pub(crate) fn spawn_watcher_countdown(
    state: Arc<AppState>,
    project_scope: String,
    watcher_id: String,
    token: u64,
) {
    tokio::spawn(async move {
        loop {
            match state
                .watcher_presence
                .poll(&project_scope, &watcher_id, token)
            {
                watchers::CountdownPoll::Gone => break,
                watchers::CountdownPoll::Paused => {
                    tokio::time::sleep(std::time::Duration::from_millis(
                        watchers::COUNTDOWN_POLL_MS,
                    ))
                    .await;
                }
                watchers::CountdownPoll::Waiting(remaining) => {
                    let cap = std::time::Duration::from_millis(watchers::COUNTDOWN_POLL_MS);
                    let floor = std::time::Duration::from_millis(10);
                    tokio::time::sleep(remaining.min(cap).max(floor)).await;
                }
                watchers::CountdownPoll::Ready(prompt) => {
                    dispatch_watcher_auto_continue(&state, &project_scope, &watcher_id, &prompt)
                        .await;
                    break;
                }
                watchers::CountdownPoll::ReadyClaim(ready) => {
                    dispatch_watcher_auto_continue_claimed(
                        &state,
                        &project_scope,
                        &watcher_id,
                        &ready.prompt,
                        &ready.claim,
                    )
                    .await;
                    break;
                }
            }
        }
    });
}

/// Submits one watcher's pending prompt through the normal assistant route.
pub(crate) async fn dispatch_watcher_auto_continue(
    state: &Arc<AppState>,
    project_scope: &str,
    watcher_id: &str,
    prompt: &str,
) {
    dispatch_watcher_auto_continue_inner(state, project_scope, watcher_id, prompt, None).await;
}

/// Dispatches one coordinated claim after revalidating freshness and fencing.
pub(crate) async fn dispatch_watcher_auto_continue_claimed(
    state: &Arc<AppState>,
    project_scope: &str,
    watcher_id: &str,
    prompt: &str,
    claim: &watchers::CountdownClaim,
) {
    dispatch_watcher_auto_continue_inner(state, project_scope, watcher_id, prompt, Some(claim))
        .await;
}

async fn dispatch_watcher_auto_continue_inner(
    state: &Arc<AppState>,
    project_scope: &str,
    watcher_id: &str,
    prompt: &str,
    claimed: Option<&watchers::CountdownClaim>,
) {
    let Some(scope) = state.registry.scope(project_scope) else {
        return;
    };
    let Some(store) = state.registry.store() else {
        return;
    };
    let profile = match store.get_watcher_profile(watcher_id) {
        Ok(Some(profile)) => profile,
        _ => {
            finish_claim_on_stop(
                &store,
                project_scope,
                claimed,
                "cancelled",
                "watcher missing",
            );
            state.watcher_presence.record_stop(
                project_scope,
                watcher_id,
                "disabled",
                "Auto-continue stopped: the watcher no longer exists.",
            );
            return;
        }
    };
    if !profile.enabled || profile.mode != "auto_continue" {
        finish_claim_on_stop(
            &store,
            project_scope,
            claimed,
            "cancelled",
            "watcher disabled before dispatch",
        );
        state.watcher_presence.record_stop(
            project_scope,
            watcher_id,
            "disabled",
            "Auto-continue stopped: the watcher is disabled or no longer in auto-continue mode.",
        );
        return;
    }
    if let Some(claim) = claimed {
        if !check_claim_fresh(state, &store, &scope, project_scope, watcher_id, claim) {
            return;
        }
    }
    let conversation_key = session_scope_key(&scope);
    let origin = watchers::session_owner(watcher_id);
    let lease = match state
        .turns
        .acquire_queued(
            &conversation_key,
            "main",
            Some(&origin),
            agent::turns::OwnerKind::Watcher,
        )
        .await
    {
        Ok(lease) => lease,
        Err(reason) => {
            finish_claim_on_stop(
                &store,
                project_scope,
                claimed,
                "cancelled",
                reason.stop_reason(),
            );
            state.watcher_presence.record_stop(
                project_scope,
                watcher_id,
                reason.stop_reason(),
                "Stopped: watcher auto-continue was cancelled before it started.",
            );
            return;
        }
    };
    // Revalidate after waiting: a queued watcher can be disabled, hit its cap
    // or disappear before a busy main conversation becomes idle.
    let profile = match store.get_watcher_profile(watcher_id) {
        Ok(Some(profile)) if profile.enabled && profile.mode == "auto_continue" => profile,
        _ => {
            lease.finish("cancelled", Some("watcher disabled before dequeue"));
            finish_claim_on_stop(
                &store,
                project_scope,
                claimed,
                "cancelled",
                "watcher disabled before dequeue",
            );
            state.watcher_presence.record_stop(
                project_scope,
                watcher_id,
                "disabled",
                "Auto-continue stopped: the watcher is disabled or no longer in auto-continue mode.",
            );
            return;
        }
    };
    let store_for_state = Arc::clone(&store);
    let project_for_state = project_scope.to_owned();
    let watcher_for_state = watcher_id.to_owned();
    let row = tokio::task::spawn_blocking(move || {
        store_for_state.get_watcher_scope_state(&project_for_state, &watcher_for_state)
    })
    .await
    .ok()
    .and_then(Result::ok)
    .flatten();
    if !row.as_ref().is_some_and(|row| row.enabled) {
        lease.finish("cancelled", Some("watcher disabled before dequeue"));
        finish_claim_on_stop(
            &store,
            project_scope,
            claimed,
            "cancelled",
            "watcher disabled before dequeue",
        );
        state.watcher_presence.record_stop(
            project_scope,
            watcher_id,
            "disabled",
            "Auto-continue stopped: the watcher is disabled for this project.",
        );
        return;
    }
    if !watchers::auto_wake_allowed(&profile, row.as_ref()) {
        let max_turns = profile.max_consecutive_turns.max(1);
        let rationale = format!(
            "Watcher reached maxConsecutiveTurns ({max_turns}); auto-continue was stopped."
        );
        lease.finish(
            "cancelled",
            Some("watcher turn limit reached before dequeue"),
        );
        finish_claim_on_stop(
            &store,
            project_scope,
            claimed,
            "cancelled",
            "watcher turn limit reached",
        );
        state
            .watcher_presence
            .record_stop(project_scope, watcher_id, "turn_limit", &rationale);
        let _ = record_blocked_watcher_wake(
            Arc::clone(&store),
            scope.clone(),
            profile.clone(),
            watchers::TURN_LIMIT_KEY,
            "Watcher turn limit reached",
            rationale,
            false,
        )
        .await;
        return;
    }
    let prompt = prompt.trim();
    if prompt.is_empty() {
        lease.finish("cancelled", Some("empty watcher prompt"));
        finish_claim_on_stop(
            &store,
            project_scope,
            claimed,
            "cancelled",
            "empty watcher prompt",
        );
        state.watcher_presence.record_stop(
            project_scope,
            watcher_id,
            "disabled",
            "Auto-continue stopped: the watcher prompt was empty.",
        );
        return;
    }
    let mut leased_claim: Option<fnscope_store::WatcherClaim> = None;
    if let Some(claim) = claimed {
        match acquire_claim_after_queue(
            state,
            &store,
            &scope,
            project_scope,
            watcher_id,
            &lease,
            claim,
        )
        .await
        {
            ClaimAttempt::Ready(claim_row) => leased_claim = Some(claim_row),
            ClaimAttempt::Stopped => return,
        }
    }
    let heartbeat = leased_claim
        .as_ref()
        .map(|claim| start_claim_heartbeat(Arc::clone(&store), project_scope.to_owned(), claim));
    let request = assistant::AssistantRequest {
        question: prompt.to_owned(),
        agent_loop: true,
        mode: "build".to_owned(),
        access: "full".to_owned(),
        origin: Some(origin),
        ..Default::default()
    };
    let response =
        answer_in_scope_with_turn(state, project_scope, request, Some(lease), None).await;
    if let Some((tx, handle)) = heartbeat {
        let _ = tx.send(());
        let _ = handle.await;
    }
    if let Some(claim) = leased_claim.as_ref() {
        let success = response.status().is_success();
        let finished = complete_claim_after_turn(&store, project_scope, claim, success).await;
        if !success && !finished {
            return;
        }
    }
    if !response.status().is_success() {
        let status = response.status();
        let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
            .await
            .unwrap_or_default();
        let text = String::from_utf8_lossy(&body);
        let rationale = format!(
            "Watcher auto-continue dispatch failed ({status}): {}",
            clip_text(text.trim(), 240)
        );
        state.watcher_presence.record_stop(
            project_scope,
            watcher_id,
            "dispatch_failed",
            &rationale,
        );
        let _ = record_blocked_watcher_wake(
            Arc::clone(&store),
            scope.clone(),
            profile.clone(),
            watchers::DISPATCH_FAILED_KEY,
            "Auto-continue dispatch failed",
            rationale,
            false,
        )
        .await;
    }
}

/// Body of `POST /api/scopes/{id}/watchers/{watcher_id}/countdown`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WatcherCountdownBody {
    /// pause | resume | cancel | take_over.
    #[serde(default)]
    pub(crate) action: String,
}

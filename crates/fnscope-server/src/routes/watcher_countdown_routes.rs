use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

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

/// Serializes one watcher's session metadata, transcript and mapped agent row.
pub(crate) fn watcher_session_payload(
    store: &fnscope_store::Store,
    scope: &ScopeConfig,
    watcher_id: &str,
) -> anyhow::Result<Value> {
    let owner = watchers::session_owner(watcher_id);
    let key = session_scope_key(scope);
    let session = store.get_assistant_session_for_owner(&key, &owner)?;
    let messages = match &session {
        Some(session) => store.list_assistant_messages(&session.id, MAX_SESSION_MESSAGES)?,
        None => Vec::new(),
    };
    let agent_session = store
        .list_agent_sessions(&scope.id)?
        .into_iter()
        .find(|row| row.owner_key.as_deref() == Some(owner.as_str()));
    let session_view: Option<assistant::AssistantSessionView> = session.as_ref().map(Into::into);
    let message_views: Vec<assistant::AssistantMessageView> =
        messages.iter().map(Into::into).collect();
    let agent_view: Option<AgentSessionView> = agent_session.map(Into::into);
    Ok(json!({
        "watcherId": watcher_id,
        "session": session_view,
        "messages": message_views,
        "agentSession": agent_view,
    }))
}

/// A human ask starts a fresh watcher streak, so only automatic continuations cap.
pub(crate) async fn note_human_watcher_activity(state: &AppState, project_scope: &str) {
    let Some(store) = state.registry.store() else {
        return;
    };
    let _ = store.finish_active_watcher_claims(project_scope, "superseded", "human took over");
    let project_scope = project_scope.to_owned();
    let _ =
        tokio::task::spawn_blocking(move || store.reset_watcher_turns_for_project(&project_scope))
            .await;
}

/// Schedules watcher verdict wakes after a clean final without holding the
/// completed conversation lease or delaying its response.
///
/// Cycles are serialized per project so two quick main turns still collect
/// watcher verdicts in seal order.
pub(crate) fn spawn_wake_watchers_after_final(
    state: &Arc<AppState>,
    scope: &ScopeConfig,
    answer: &str,
) {
    if scope.project_root.is_none() {
        return;
    }
    let state = Arc::clone(state);
    let scope = scope.clone();
    let answer = answer.to_owned();
    tokio::spawn(async move {
        let lane = {
            let mut lanes = state
                .watcher_wakes
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            Arc::clone(
                lanes
                    .entry(scope.id.clone())
                    .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(()))),
            )
        };
        let _guard = lane.lock().await;
        wake_watchers_after_final(&state, &scope, &answer).await;
    });
}

/// Wakes every enabled watcher for one project after a clean final seal, in order.
///
/// All verdicts for one seal are collected before any countdown starts; any
/// `halt` is a project-wide veto that drains every pending project countdown.
pub(crate) async fn wake_watchers_after_final(
    state: &Arc<AppState>,
    scope: &ScopeConfig,
    answer: &str,
) {
    if scope.project_root.is_none() {
        return;
    }
    let Some(store) = state.registry.store() else {
        return;
    };
    let project_scope = scope.id.clone();
    let store_for_list = Arc::clone(&store);
    let project_for_list = project_scope.clone();
    let listed = tokio::task::spawn_blocking(
        move || -> anyhow::Result<(Vec<fnscope_store::WatcherProfile>, Vec<fnscope_store::WatcherScopeState>)> {
            let profiles = store_for_list.list_watcher_profiles()?;
            let states = store_for_list.list_watcher_scope_states(&project_for_list)?;
            Ok((profiles, states))
        },
    )
    .await;
    let Ok(Ok((profiles, states))) = listed else {
        return;
    };
    let known_profiles = profiles.clone();
    let mut results: Vec<(fnscope_store::WatcherProfile, watchers::WatcherRun)> = Vec::new();
    let mut halt_actor: Option<(String, String)> = None;
    for profile in profiles {
        if !profile.enabled {
            continue;
        }
        let Some(row) = states.iter().find(|row| row.watcher_id == profile.id) else {
            continue;
        };
        if !row.enabled {
            continue;
        }
        if !watchers::auto_wake_allowed(&profile, Some(row)) {
            let max_turns = profile.max_consecutive_turns.max(1);
            if row.consecutive_turns >= max_turns {
                let rationale = format!(
                    "Watcher reached maxConsecutiveTurns ({max_turns}); automatic wake was blocked."
                );
                state.watcher_presence.record_stop(
                    &project_scope,
                    &profile.id,
                    "turn_limit",
                    &rationale,
                );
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
            }
            continue;
        }
        let trigger = watchers::WatcherTrigger::FinalSeal {
            answer: answer.to_owned(),
        };
        match run_watcher_wake(state, scope, &profile, trigger).await {
            Ok(run) => {
                if run.verdict == "halt" && halt_actor.is_none() {
                    let label = if profile.name.trim().is_empty() {
                        profile.id.clone()
                    } else {
                        profile.name.trim().to_owned()
                    };
                    halt_actor = Some((profile.id.clone(), label));
                }
                results.push((profile, run));
            }
            Err(error) => eprintln!("watcher `{}` wake failed: {error}", profile.id),
        }
    }
    if let Some((actor_id, actor_label)) = halt_actor {
        state
            .watcher_presence
            .halt(&project_scope, &actor_id, &actor_label);
        let _ = store.finish_active_watcher_claims(
            &project_scope,
            "superseded",
            "halted by watcher veto",
        );
        for (profile, run) in &results {
            if profile.id == actor_id
                || profile.mode != "auto_continue"
                || run.verdict == "halt"
                || !run
                    .next_prompt
                    .as_deref()
                    .is_some_and(|text| !text.trim().is_empty())
            {
                continue;
            }
            // A halt vetoes every auto-continue from the same seal; each
            // vetoed watcher still wakes the human with its own stop notice.
            state.watcher_presence.record_stop(
                &project_scope,
                &profile.id,
                "halt",
                &format!("Auto-continue vetoed: `{actor_label}` halted."),
            );
        }
        return;
    }
    let context = scope
        .project_root
        .as_deref()
        .and_then(|root| store.goal_context(std::path::Path::new(root)).ok())
        .unwrap_or_default();
    let view = fnscope_model::WatcherStateView::from_context(&context);
    let mut candidates: Vec<(
        fnscope_store::WatcherProfile,
        String,
        fnscope_model::WatcherIntent,
    )> = Vec::new();
    for (profile, run) in results {
        if profile.mode != "auto_continue" || run.verdict == "halt" {
            continue;
        }
        let Some(prompt) = run
            .next_prompt
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
        else {
            continue;
        };
        // Re-read the state after the wake: it counted as one turn toward the cap.
        let store_for_state = Arc::clone(&store);
        let project_for_state = project_scope.clone();
        let watcher_for_state = profile.id.clone();
        let row = tokio::task::spawn_blocking(move || {
            store_for_state.get_watcher_scope_state(&project_for_state, &watcher_for_state)
        })
        .await
        .ok()
        .and_then(Result::ok)
        .flatten();
        if !watchers::auto_wake_allowed(&profile, row.as_ref()) {
            let max_turns = profile.max_consecutive_turns.max(1);
            let rationale = format!(
                "Watcher reached maxConsecutiveTurns ({max_turns}); auto-continue was blocked."
            );
            state.watcher_presence.record_stop(
                &project_scope,
                &profile.id,
                "turn_limit",
                &rationale,
            );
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
            continue;
        }
        let intent = watchers::intent_from_run(&profile.id, &run, &prompt, &context);
        candidates.push((profile, prompt, intent));
    }
    // Higher-priority intents (deterministic flow findings) claim first so a
    // lower-priority planning suggestion is visibly deduped to the owner.
    candidates.sort_by(|left, right| {
        right
            .2
            .priority
            .cmp(&left.2.priority)
            .then_with(|| left.0.id.cmp(&right.0.id))
    });
    for (profile, prompt, intent) in candidates {
        let freshness = view.freshness(&intent);
        if !freshness.is_fresh() {
            let (reason, message) = watchers::freshness_stop(&freshness);
            state
                .watcher_presence
                .record_stop(&project_scope, &profile.id, &reason, &message);
            continue;
        }
        let _ = store.finish_watcher_claims_for_source(
            &project_scope,
            &profile.id,
            "superseded",
            "replaced by newer watcher verdict",
        );
        let proposal = match store.propose_watcher_claim(&project_scope, &intent) {
            Ok(proposal) => proposal,
            Err(error) => {
                eprintln!("watcher `{}` claim propose failed: {error}", profile.id);
                continue;
            }
        };
        match proposal {
            fnscope_store::WatcherClaimProposal::Duplicate(owner) => {
                let owner_label =
                    watchers::watcher_label(&known_profiles, &owner.source_watcher_id);
                let message = format!("Deduplicated: `{owner_label}` already owns this work item.");
                state.watcher_presence.record_stop(
                    &project_scope,
                    &profile.id,
                    "deduped",
                    &message,
                );
            }
            fnscope_store::WatcherClaimProposal::Proposed(claim) => {
                match store.schedule_watcher_claim(
                    &project_scope,
                    &claim.claim_id,
                    profile.countdown_seconds,
                ) {
                    Ok(scheduled) => {
                        let meta = watchers::claim_meta(&scheduled);
                        let token = state.watcher_presence.schedule_claim(
                            &project_scope,
                            &profile,
                            &prompt,
                            profile.countdown_seconds,
                            Some(meta),
                        );
                        spawn_watcher_countdown(
                            Arc::clone(state),
                            project_scope.clone(),
                            profile.id.clone(),
                            token,
                        );
                    }
                    Err(error) => {
                        let _ = store.finish_watcher_claim(
                            &project_scope,
                            &claim.claim_id,
                            "cancelled",
                            "could not schedule countdown",
                        );
                        eprintln!("watcher `{}` claim schedule failed: {error}", profile.id);
                    }
                }
            }
        }
    }
}

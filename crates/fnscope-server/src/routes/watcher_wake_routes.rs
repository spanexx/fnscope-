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

/// Effective engine and labels for one watcher wake.
pub(crate) struct WatcherBackend {
    /// Adapter that executes the bounded read-only turn.
    engine: watchers::WatcherEngine,
    /// Model label recorded on the watcher session row.
    model: Option<String>,
    /// Thinking label recorded on the watcher session row.
    thinking: Option<String>,
    /// Token ceiling copied into a new watcher session.
    token_ceiling: i64,
    /// Compaction mode copied into a new watcher session.
    compaction_mode: String,
}

/// Why one watcher profile cannot take a safe wake turn right now.
pub(crate) enum WatcherWakeBlock {
    /// Requested engine is not usable for read-only watcher turns.
    Engine {
        /// Engine id requested by the profile or active preference.
        engine: String,
        /// Human-readable reason the engine is refused.
        reason: String,
    },
    /// No Built-in backend is configured for the resolved model/settings.
    Model,
}

/// Resolves the profile's effective engine and backend, failing closed.
///
/// Built-in, isolated OpenCode sidecars and external NDJSON adapters that declare
/// `capabilities.readOnly` are allowed; missing binaries, manifests or backends fail
/// closed before any model turn runs.
pub(crate) fn resolve_watcher_backend(
    state: &AppState,
    profile: &fnscope_store::WatcherProfile,
) -> Result<WatcherBackend, WatcherWakeBlock> {
    let requested = profile.engine_id.trim();
    let engine = if requested.is_empty() {
        state.engines.active_id()
    } else {
        requested.to_owned()
    };
    let ai = state
        .ai
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let override_model = profile
        .model
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let override_thinking = profile
        .thinking
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let model = override_model
        .map(str::to_owned)
        .unwrap_or_else(|| ai.settings.model.clone());
    let thinking = override_thinking
        .map(str::to_owned)
        .unwrap_or_else(|| ai.settings.thinking.clone());
    let token_ceiling = ai.settings.token_ceiling;
    let compaction_mode = ai.settings.compaction_mode.clone();
    if engine == "opencode" {
        if !state.opencode.binary_available() {
            return Err(WatcherWakeBlock::Engine {
                engine,
                reason: "the OpenCode binary is not available.".to_owned(),
            });
        }
        let provider = Some(agent::opencode::OpencodeProvider {
            base_url: ai.settings.base_url.clone(),
            model: model.clone(),
            model_source: ai.settings.model_source.clone(),
            api_key: ai.settings.request_key(),
        });
        return Ok(WatcherBackend {
            engine: watchers::WatcherEngine::Opencode {
                manager: Arc::clone(&state.opencode),
                provider,
                thinking: (!thinking.trim().is_empty()).then_some(thinking),
            },
            model: override_model.map(str::to_owned).or_else(|| {
                (!ai.settings.model.trim().is_empty()).then(|| ai.settings.model.clone())
            }),
            thinking: override_thinking.map(str::to_owned).or_else(|| {
                (!ai.settings.thinking.trim().is_empty()).then(|| ai.settings.thinking.clone())
            }),
            token_ceiling,
            compaction_mode,
        });
    }
    if engine != "builtin" {
        let Some(adapter) = state.engines.external(&engine) else {
            return Err(WatcherWakeBlock::Engine {
                engine,
                reason: "the adapter is not registered.".to_owned(),
            });
        };
        if adapter.resolved.is_none() {
            return Err(WatcherWakeBlock::Engine {
                engine,
                reason: "the adapter command is not available.".to_owned(),
            });
        }
        if !adapter.manifest.capabilities.read_only {
            return Err(WatcherWakeBlock::Engine {
                engine,
                reason: "the adapter did not declare the readOnly capability, so it is refused."
                    .to_owned(),
            });
        }
        return Ok(WatcherBackend {
            engine: watchers::WatcherEngine::External {
                registry: Arc::clone(&state.engines),
                engine_id: engine,
            },
            model: override_model.map(str::to_owned).or_else(|| {
                (!ai.settings.model.trim().is_empty()).then(|| ai.settings.model.clone())
            }),
            thinking: (!thinking.trim().is_empty()).then_some(thinking),
            token_ceiling,
            compaction_mode,
        });
    }
    let backend: Option<Arc<dyn assistant::AssistantBackend>> =
        if override_model.is_none() && override_thinking.is_none() {
            ai.backend.clone()
        } else {
            assistant::OpenAiAssistant::from_provider(
                &ai.settings.base_url,
                &model,
                ai.settings.api_key.as_deref(),
            )
            .map(|backend| backend.with_thinking(&thinking))
            .map(|backend| Arc::new(backend) as Arc<dyn assistant::AssistantBackend>)
        };
    let Some(backend) = backend else {
        return Err(WatcherWakeBlock::Model);
    };
    Ok(WatcherBackend {
        engine: watchers::WatcherEngine::Builtin { backend },
        model: (!model.trim().is_empty()).then_some(model),
        thinking: (!thinking.trim().is_empty()).then_some(thinking),
        token_ceiling,
        compaction_mode,
    })
}

/// Records a fail-closed blocked wake without running a model turn.
pub(crate) async fn record_blocked_watcher_wake(
    store: Arc<fnscope_store::Store>,
    scope: ScopeConfig,
    profile: fnscope_store::WatcherProfile,
    key: &'static str,
    title: &'static str,
    rationale: String,
    manual: bool,
) -> Result<watchers::WatcherRun, String> {
    tokio::task::spawn_blocking(move || {
        watchers::record_blocked_wake(&store, &scope, &profile, key, title, &rationale, manual)
    })
    .await
    .map_err(|error| format!("watcher task failed: {error}"))?
    .map_err(|error| format!("watcher wake failed: {error}"))
}

/// Runs deterministic checks and one bounded Built-in watcher wake turn.
pub(crate) async fn run_watcher_wake(
    state: &AppState,
    scope: &ScopeConfig,
    profile: &fnscope_store::WatcherProfile,
    trigger: watchers::WatcherTrigger,
) -> Result<watchers::WatcherRun, String> {
    if scope.project_root.is_none() {
        return Err("watchers require a stored project scope".to_owned());
    }
    let Some(store) = state.registry.store() else {
        return Err("the system store is unavailable".to_owned());
    };
    let manual = matches!(&trigger, watchers::WatcherTrigger::Manual);
    let budget_key = scope
        .project_root
        .clone()
        .unwrap_or_else(|| scope.id.clone());
    if manual {
        let _ = watchers::record_watcher_budget(&store, &budget_key, true);
    } else {
        let policy = state
            .watcher_budget
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        match watchers::check_watcher_budget(
            &store,
            &budget_key,
            &profile.id,
            &policy,
            chrono::Utc::now(),
        ) {
            Ok(watchers::WatcherBudgetDecision::Allowed) => {
                let _ = watchers::record_watcher_budget(&store, &budget_key, true);
            }
            Ok(watchers::WatcherBudgetDecision::Denied {
                key,
                title,
                rationale,
            }) => {
                let _ = watchers::record_watcher_budget(&store, &budget_key, false);
                return record_blocked_watcher_wake(
                    store,
                    scope.clone(),
                    profile.clone(),
                    key,
                    title,
                    rationale,
                    manual,
                )
                .await;
            }
            Err(error) => {
                return Err(format!("watcher budget check failed: {error}"));
            }
        }
    }
    let conversation_owner = watchers::session_owner(&profile.id);
    let lease = match state
        .turns
        .acquire_queued(
            &session_scope_key(scope),
            &conversation_owner,
            Some(&conversation_owner),
            agent::turns::OwnerKind::Watcher,
        )
        .await
    {
        Ok(lease) => lease,
        Err(reason) => {
            return Err(format!(
                "watcher turn cancelled before it started ({})",
                reason.stop_reason()
            ))
        }
    };
    let resolved = match resolve_watcher_backend(state, profile) {
        Ok(resolved) => resolved,
        Err(WatcherWakeBlock::Engine { engine, reason }) => {
            let rationale = format!("Watcher engine `{engine}` cannot run safely: {reason}");
            let result = record_blocked_watcher_wake(
                store,
                scope.clone(),
                profile.clone(),
                watchers::ENGINE_BLOCKED_KEY,
                "Watcher engine is blocked in this phase",
                rationale,
                manual,
            )
            .await;
            lease.finish(
                if result.is_ok() {
                    "completed"
                } else {
                    "failed"
                },
                None,
            );
            return result;
        }
        Err(WatcherWakeBlock::Model) => {
            let rationale =
                "No Built-in model backend is configured; the watcher cannot form a verdict."
                    .to_owned();
            let result = record_blocked_watcher_wake(
                store,
                scope.clone(),
                profile.clone(),
                watchers::MODEL_UNAVAILABLE_KEY,
                "Watcher model is not configured",
                rationale,
                manual,
            )
            .await;
            lease.finish(
                if result.is_ok() {
                    "completed"
                } else {
                    "failed"
                },
                None,
            );
            return result;
        }
    };
    let deps = watchers::WatcherWakeDeps {
        store: Arc::clone(&store),
        terminal: Arc::clone(&state.terminal),
        runs: Arc::clone(&state.runs),
        rescan: Arc::clone(&state.rescan),
        ui: state.ui_bridge(),
        engine: resolved.engine,
        mcp_base_url: format!("http://127.0.0.1:{}", state.bind.port()),
        model: resolved.model,
        thinking: resolved.thinking,
        token_ceiling: resolved.token_ceiling,
        compaction_mode: resolved.compaction_mode,
        cancel: lease.cancel_token(),
        turn_id: Some(lease.id().to_owned()),
    };
    let scope = scope.clone();
    let profile = profile.clone();
    let result = tokio::task::spawn_blocking(move || {
        watchers::wake_watcher(&deps, &scope, &profile, trigger)
    })
    .await
    .map_err(|error| format!("watcher task failed: {error}"))?
    .map_err(|error| format!("watcher wake failed: {error}"));
    match &result {
        Ok(_) => lease.finish("completed", None),
        Err(error) => lease.finish("failed", Some(error)),
    }
    result
}

/// Runs one bounded read-only human chat turn without touching findings or scope state.
pub(crate) async fn run_watcher_chat(
    state: &AppState,
    scope: &ScopeConfig,
    profile: &fnscope_store::WatcherProfile,
    message: &str,
) -> Result<(), String> {
    if scope.project_root.is_none() {
        return Err("watchers require a stored project scope".to_owned());
    }
    let Some(store) = state.registry.store() else {
        return Err("the system store is unavailable".to_owned());
    };
    let conversation_owner = watchers::session_owner(&profile.id);
    let lease = match state
        .turns
        .acquire_queued(
            &session_scope_key(scope),
            &conversation_owner,
            None,
            agent::turns::OwnerKind::Human,
        )
        .await
    {
        Ok(lease) => lease,
        Err(reason) => {
            return Err(format!(
                "watcher chat turn cancelled before it started ({})",
                reason.stop_reason()
            ))
        }
    };
    let resolved = match resolve_watcher_backend(state, profile) {
        Ok(resolved) => resolved,
        Err(WatcherWakeBlock::Engine { engine, reason }) => {
            lease.finish("failed", Some("watcher engine blocked"));
            return Err(format!(
                "Watcher engine `{engine}` cannot reply safely: {reason}"
            ));
        }
        Err(WatcherWakeBlock::Model) => {
            lease.finish("failed", Some("watcher model unavailable"));
            return Err(
                "No Built-in model backend is configured; the watcher cannot reply.".to_owned(),
            );
        }
    };
    let deps = watchers::WatcherWakeDeps {
        store: Arc::clone(&store),
        terminal: Arc::clone(&state.terminal),
        runs: Arc::clone(&state.runs),
        rescan: Arc::clone(&state.rescan),
        ui: state.ui_bridge(),
        engine: resolved.engine,
        mcp_base_url: format!("http://127.0.0.1:{}", state.bind.port()),
        model: resolved.model,
        thinking: resolved.thinking,
        token_ceiling: resolved.token_ceiling,
        compaction_mode: resolved.compaction_mode,
        cancel: lease.cancel_token(),
        turn_id: Some(lease.id().to_owned()),
    };
    let scope = scope.clone();
    let profile = profile.clone();
    let message = message.to_owned();
    let result = tokio::task::spawn_blocking(move || {
        watchers::chat_watcher(&deps, &scope, &profile, &message)
    })
    .await
    .map_err(|error| format!("watcher chat task failed: {error}"))?
    .map(|_answer| ())
    .map_err(|error| format!("watcher chat failed: {error}"));
    match &result {
        Ok(()) => lease.finish("completed", None),
        Err(error) => lease.finish("failed", Some(error)),
    }
    result
}

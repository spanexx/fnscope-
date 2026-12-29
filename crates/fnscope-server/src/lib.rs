//! Local HTTP server that serves the embedded explorer UI and the JSON/invoke APIs.
//!
//! The manifest is re-read on every request so a file watcher's regenerated graph
//! becomes visible without restarting the server. All handlers are total: a missing
//! or corrupt manifest produces a JSON error response instead of a panic.

use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

#[cfg(test)]
use std::process::Command;
#[cfg(test)]
use std::time::{SystemTime, UNIX_EPOCH};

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
pub mod agent;
mod agent_engine_routes;
mod agent_tool_routes;
pub mod ai_settings;
mod annotations;
mod app_state;
mod assets;
pub mod assistant;
pub mod assistant_context;
mod assistant_entry;
mod assistant_helpers;
pub mod assistant_memory;
mod assistant_session_routes;
mod blueprint_inspect;
pub mod env_probe;
mod goals;
mod http_guard;
mod rescan;
mod routes;
mod routing;
mod runner;
mod runtime;
mod session;
mod source_control;
mod symbols;
mod terminal;
mod types;
mod voice;
mod watcher;
mod watchers;
mod workspace;
mod workspace_scope_routes;
pub(crate) use agent_engine_routes::*;
pub(crate) use agent_tool_routes::*;
pub(crate) use app_state::*;
pub use assets::ui_build_hash;
pub(crate) use assets::{app_css, app_js, asset, health, index, theme_js, tool_manifest};
pub(crate) use assistant_entry::*;
pub(crate) use assistant_helpers::*;
pub(crate) use assistant_session_routes::*;
pub(crate) use http_guard::*;
#[allow(unused_imports)]
pub(crate) use routes::*;
pub(crate) use routing::build_router;
pub use routing::router;
pub use runtime::serve;
pub(crate) use runtime::{live_mode_for, resolve_module, simulate};
pub(crate) use workspace_scope_routes::*;

pub use workspace::{
    is_valid_scope_id, project_names, scope_id_for_root, serve_workspace, serve_workspace_with,
    stored_workspace_config, validate_workspace_config, workspace_router, LanguageCount,
    ScopeConfig, ScopeDescriptor, ScopeList, WorkspaceConfig, WorkspaceServer, DEFAULT_SCOPE,
};

/// Policy for the embedded shell and bundles; the UI is fully local and loads no remote asset.
const CONTENT_SECURITY_POLICY: &str = "default-src 'self'; script-src 'self'; \
     style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self'; \
     connect-src 'self'; worker-src 'none'; base-uri 'none'; frame-ancestors 'none'; \
     form-action 'none'";

/// Explorer shell embedded at build time; the UI job replaces the placeholder file.
pub const INDEX_HTML: &str = include_str!("../../../ui/dist/index.html");
/// Pre-paint palette bootstrap; external so the CSP can stay inline-free.
pub const THEME_JS: &str = include_str!("../../../ui/dist/theme.js");
/// Bundled application script embedded at build time.
pub const APP_JS: &str = include_str!("../../../ui/dist/app.js");
/// Compiled stylesheet embedded at build time.
pub const APP_CSS: &str = include_str!("../../../ui/dist/app.css");

/// Chooses how `/api/invoke` answers: deterministic replay or a live language harness.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InvokeMode {
    /// Build a trace from the manifest's steps without executing any code.
    Simulate,
    /// Execute the named export in Node and report the observed result.
    Node,
    /// Execute the named function in Python and report the observed result.
    Python,
    /// Execute the named function in Go and report the observed result.
    Go,
    /// Execute the named function in Rust and report the observed result.
    Rust,
}

/// Everything the orchestrating CLI hands to the server.
#[derive(Clone, Debug)]
pub struct ServerConfig {
    /// Manifest path, re-read on every graph and invoke request.
    pub manifest_path: PathBuf,
    /// Socket address the HTTP listener binds to.
    pub bind: SocketAddr,
    /// Invocation strategy used by `/api/invoke`.
    pub invoke_mode: InvokeMode,
}

/// Runs one assistant turn inside an already-owned controller lease when supplied.
async fn answer_in_scope_with_turn(
    state: &Arc<AppState>,
    scope_id: &str,
    request: assistant::AssistantRequest,
    preacquired: Option<agent::turns::TurnLease>,
) -> Response {
    let Some(scope) = state.registry.scope(scope_id) else {
        return unknown_scope(scope_id);
    };
    // A sub-agent (or watcher) session is read-only: only the orchestrator may steer it.
    if let Some(target) = request
        .target_session_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let Some(store) = state.registry.store() else {
            return unknown_scope(scope_id);
        };
        match store.get_agent_session(&scope.id, target) {
            Ok(Some(session)) if session.interaction_mode != "interactive" => {
                return assistant_error(
                    StatusCode::FORBIDDEN,
                    format!(
                        "session {target} is read-only ({}); message the orchestrator to steer it",
                        session.interaction_mode
                    ),
                )
            }
            Ok(Some(_)) => {}
            Ok(None) => {
                return assistant_error(StatusCode::NOT_FOUND, format!("unknown session: {target}"))
            }
            Err(error) => {
                return assistant_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("could not resolve the target session: {error}"),
                )
            }
        }
    }
    let question = match assistant::normalize_question(&request.question) {
        Ok(question) => question,
        Err(message) => return assistant_error(StatusCode::BAD_REQUEST, message),
    };
    let origin = normalize_assistant_origin(request.origin.as_deref());
    let watcher_origin = origin
        .as_deref()
        .is_some_and(|value| value.starts_with("watcher:"));
    let mode = match request.mode.trim() {
        "" | "build" => "build",
        "plan" => "plan",
        other => {
            return assistant_error(
                StatusCode::BAD_REQUEST,
                format!("unknown agent mode: {other}"),
            )
        }
    };
    let access = match request.access.trim() {
        "" | "full" => "full",
        "limited" => "limited",
        other => {
            return assistant_error(
                StatusCode::BAD_REQUEST,
                format!("unknown access level: {other}"),
            )
        }
    };
    let project_key = session_scope_key(&scope);
    let lease = if let Some(lease) = preacquired {
        lease
    } else if watcher_origin {
        let origin = origin.clone();
        match state
            .turns
            .acquire_queued(
                &project_key,
                "main",
                origin.as_deref(),
                agent::turns::OwnerKind::Watcher,
            )
            .await
        {
            Ok(lease) => lease,
            Err(reason) => {
                return assistant_error(
                    StatusCode::CONFLICT,
                    format!(
                        "watcher turn was cancelled before it started ({})",
                        reason.stop_reason()
                    ),
                )
            }
        }
    } else {
        // Human turns have priority over watcher auto-continue on the main
        // conversation; queued/cancelled watcher turns wake with a stop notice.
        let displaced = state.turns.preempt_watchers(&project_key, "main");
        for watcher_id in displaced {
            state.watcher_presence.record_stop(
                &scope.id,
                &watcher_id,
                "human",
                "Stopped: the human sent a turn.",
            );
        }
        match state
            .turns
            .start_human(&project_key, "main", None)
            .await
        {
            Ok(lease) => lease,
            Err(_) => {
                return assistant_error(
                    StatusCode::CONFLICT,
                    "an assistant turn is already running for this session; wait for it to finish or stop it before sending another".to_owned(),
                )
            }
        }
    };
    // Hidden context only enters the prompt tail; `question` alone is archived.
    let mut tail_question = assistant::compose_tail_question(
        &question,
        request.focus.as_deref(),
        request.active_context.as_deref(),
    );
    let (
        backend,
        model,
        vision,
        session_token_ceiling,
        session_compaction_mode,
        provider_base_url,
        provider_api_key,
        thinking,
        model_source,
    ) = {
        let ai = state
            .ai
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        (
            ai.backend.clone(),
            ai.settings.model.clone(),
            crate::ai_settings::is_vision_model(&ai.settings.model),
            ai.settings.token_ceiling,
            ai.settings.compaction_mode.clone(),
            ai.settings.base_url.clone(),
            ai.settings.request_key(),
            ai.settings.thinking.clone(),
            ai.settings.model_source.clone(),
        )
    };
    let active_engine = state.engines.active_id();
    if backend.is_none() && active_engine == "builtin" {
        return assistant_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "assistant is not configured — open AI setup in the browser and save a URL, \
             model and key, or point FNSCOPE_LLM_BASE_URL at a local model"
                .to_owned(),
        );
    }
    let image = match request.image.as_deref() {
        Some(raw) => {
            if !vision {
                return assistant_error(
                    StatusCode::BAD_REQUEST,
                    format!("the configured model '{model}' does not accept images"),
                );
            }
            match assistant::validate_image_data_url(raw) {
                Ok(image) => Some(image.to_owned()),
                Err(message) => return assistant_error(StatusCode::BAD_REQUEST, message),
            }
        }
        None => None,
    };
    let graph = match state.registry.load(&scope).await {
        Ok(graph) => graph,
        Err(error) => return assistant_error(error.status(), error.message()),
    };
    let label = if scope.label.trim().is_empty() {
        scope.id.clone()
    } else {
        scope.label.clone()
    };
    let (mut context, summary) = if request.fn_id.trim().is_empty() {
        assistant::build_scope_context(&graph, &label)
    } else {
        match assistant::build_context(&graph, &label, &request.fn_id, &request.include) {
            Ok(context) => context,
            Err(message) => return assistant_error(StatusCode::BAD_REQUEST, message),
        }
    };
    let mut active_ids = request.include.clone();
    if !request.fn_id.trim().is_empty() {
        active_ids.push(request.fn_id.clone());
    }
    let file_paths: Vec<String> = graph
        .functions
        .iter()
        .filter(|function| active_ids.iter().any(|id| id == &function.id))
        .map(|function| function.file_path.clone())
        .collect();

    let store = state.registry.store();
    // A symbol's local graph can show zero callers while a breadcrumb points at
    // another root. Put the compact trace in the prompt so the agent knows what
    // to read before judging dead code or exploitability.
    if let (Some(store), Some(function)) = (
        store.as_ref(),
        graph
            .functions
            .iter()
            .find(|function| function.id == request.fn_id),
    ) {
        if let Ok(rows) = store.symbol_breadcrumbs(&function.name, None) {
            let trace = fnscope_model::SymbolTrace::from_rows(&function.name, rows);
            if trace.external > 0
                || trace.indirect > 0
                || !trace.exports.is_empty()
                || trace.untrusted
            {
                context.push_str("\n\nCross-scope breadcrumbs for `");
                context.push_str(&function.name);
                context.push_str("`:\n");
                for export in trace.exports.iter().take(4) {
                    context.push_str(&format!(
                        "- export via {} ({})\n",
                        export.caller_file.as_deref().unwrap_or(&export.def_file),
                        export.detail.as_deref().unwrap_or("exported")
                    ));
                }
                for caller in trace.callers.iter().take(8) {
                    let file = caller.caller_file.as_deref().unwrap_or("?");
                    let line = caller.caller_line.unwrap_or(0);
                    let name = caller.caller_name.as_deref().unwrap_or("external");
                    let boundary = caller
                        .boundary_kind
                        .as_deref()
                        .map(|kind| format!(" [untrusted {kind}]"))
                        .unwrap_or_default();
                    let kind = if caller.kind == "caller" {
                        "caller"
                    } else {
                        caller.kind.as_str()
                    };
                    context.push_str(&format!(
                        "- {kind} {file}:{line} {name} — {}{boundary}\n",
                        caller.preview.as_deref().unwrap_or("")
                    ));
                }
                if trace.external + trace.indirect > 8 {
                    context.push_str("- …more breadcrumbs in workspace.traceSymbol\n");
                }
            }
        }
    }
    if let Some(snapshot) = request.screen_snapshot.as_ref() {
        if let Some(boundary) = assistant::snapshot_boundary(&graph, snapshot) {
            context.push_str("\n\n");
            context.push_str(&fnscope_core::boundary_prompt(&boundary));
        }
        context.push_str("\n\nScreen snapshot:\n");
        context.push_str(&serde_json::to_string(snapshot).unwrap_or_else(|_| "{}".to_owned()));
    }
    // Every engine sees the same user-owned goal, active skill instructions and
    // latest per-patch plan before the turn runs.
    if let (Some(store), Some(root)) = (store.as_ref(), scope.project_root.as_deref()) {
        if let Ok(goal_context) = store.goal_context(Path::new(root)) {
            context.push_str("\n\n");
            context.push_str(&crate::agent::goal_context::render(&goal_context));
        }
    }
    if !request.context_refs.is_empty() {
        let (Some(store_ref), Some(root)) = (store.as_ref(), scope.project_root.as_deref()) else {
            return assistant_error(
                StatusCode::BAD_REQUEST,
                "context targets require a stored project scope".to_owned(),
            );
        };
        match assistant_context::resolve_context_refs(
            store_ref,
            Path::new(root),
            &graph,
            &label,
            &request.context_refs,
        ) {
            Ok(block) if !block.is_empty() => {
                context.push_str("\n\n");
                context.push_str(&block);
                // A turn actually accepted with annotation context moves those
                // annotations to in-progress; resolved/dismissed history stays intact.
                annotations::mark_sent_in_progress(
                    store_ref,
                    Path::new(root),
                    &request.context_refs,
                );
            }
            Ok(_) => {
                annotations::mark_sent_in_progress(
                    store_ref,
                    Path::new(root),
                    &request.context_refs,
                );
            }
            Err(message) => return assistant_error(StatusCode::BAD_REQUEST, message),
        }
    }
    let archived = match store.as_ref() {
        Some(store) => {
            let store = Arc::clone(store);
            let session_key = session_scope_key(&scope);
            let history = request
                .history
                .iter()
                .map(|turn| (turn.role.clone(), turn.content.clone()))
                .collect::<Vec<_>>();
            let question = question.clone();
            let compaction_mode = session_compaction_mode.clone();
            let reply_to_seq = request.reply_to_seq.filter(|seq| *seq > 0);
            let reply_snippet = request
                .reply_snippet
                .as_deref()
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(|text| clip_text(text, 400));
            let origin_for_archive = origin.clone();
            match tokio::task::spawn_blocking(move || {
                persist_ask_start(
                    &store,
                    &session_key,
                    session_token_ceiling,
                    &compaction_mode,
                    &history,
                    &question,
                    reply_to_seq,
                    reply_snippet.as_deref(),
                    origin_for_archive.as_deref(),
                )
            })
            .await
            {
                Ok(Ok(archived)) => Some(archived),
                Ok(Err(error)) => {
                    return assistant_error(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        format!("could not archive this ask: {error}"),
                    )
                }
                Err(error) => {
                    return assistant_error(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        format!("assistant archive task failed: {error}"),
                    )
                }
            }
        }
        None => None,
    };
    if let Some(archived) = archived.as_ref() {
        lease.bind(
            &archived.session_id,
            archived.user_seq,
            archived.assistant_seq,
        );
    }

    if watcher_origin {
        // Automatic continuations keep the streak so maxConsecutiveTurns bounds them.
    } else {
        // A human ask starts a fresh watcher streak and preempts any countdown.
        note_human_watcher_activity(state, &scope.id).await;
        state
            .watcher_presence
            .human_preempt(&scope.id, "Stopped: the human sent a turn.");
    }

    // A reply quotes the archived message the user pointed at; the browser's
    // excerpt is only a fallback for the stateless/legacy path.
    let reply_excerpt = request.reply_to_seq.and_then(|seq| {
        if seq <= 0 {
            return None;
        }
        let archived_text = archived.as_ref().and_then(|archived| {
            archived
                .messages
                .iter()
                .find(|message| message.seq == seq)
                .map(|message| message.content.clone())
        });
        let text = archived_text.or_else(|| request.reply_snippet.clone())?;
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        Some(format!(
            "The user is replying to #m{seq}. That message said:\n{}",
            clip_text(text, 600)
        ))
    });
    if let Some(reply) = reply_excerpt.as_deref() {
        tail_question.push_str("\n\n");
        tail_question.push_str(reply);
    }

    let (system, history, prompt) = match archived.as_ref() {
        Some(archived) => build_archived_layers(
            archived,
            &context,
            &tail_question,
            &question,
            request.terminal_digest.as_deref(),
            &active_ids,
            &file_paths,
            &[],
        ),
        None => {
            let mut prompt = context.clone();
            if let Some(digest) = request
                .terminal_digest
                .as_deref()
                .map(str::trim)
                .filter(|digest| !digest.is_empty())
            {
                prompt.push_str("\nTerminal tail:\n");
                prompt.push_str(digest);
                prompt.push('\n');
            }
            prompt.push_str(&format!("\nQuestion: {tail_question}\n"));
            (
                assistant::system_prompt().to_owned(),
                legacy_history(&request.history),
                prompt,
            )
        }
    };

    if request.agent_loop {
        if let Some(archived) = archived.as_ref() {
            let Some(store) = store.as_ref() else {
                return assistant_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "agent loop requires the session store".to_owned(),
                );
            };
            let hidden_context = [
                request.focus.as_deref(),
                request.active_context.as_deref(),
                reply_excerpt.as_deref(),
            ]
            .into_iter()
            .flatten()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
            let agent_context = if hidden_context.is_empty() {
                context.clone()
            } else {
                format!("{context}\n\n{hidden_context}")
            };
            let run_root = fnscope_store::canonical_root(&scope.scan_root).unwrap_or_default();
            let run_scope = format!("s{}", archived.assistant_seq);
            let cancel = lease.cancel_token();
            if !run_root.is_empty() {
                state.runs.register(&run_root, &run_scope, cancel.clone());
            }
            if active_engine == "opencode" {
                if image.is_some() {
                    if !run_root.is_empty() {
                        state.runs.end(&run_root, &run_scope, &cancel);
                    }
                    return assistant_error(
                        StatusCode::BAD_REQUEST,
                        "image attachments are not supported by the OpenCode sidecar runtime yet"
                            .to_owned(),
                    );
                }
                let mut sidecar_context = agent_context.clone();
                if let Some(digest) = request
                    .terminal_digest
                    .as_deref()
                    .map(str::trim)
                    .filter(|digest| !digest.is_empty())
                {
                    sidecar_context.push_str("\n\nTerminal tail:\n");
                    sidecar_context.push_str(digest);
                }
                let root = if run_root.is_empty() {
                    scope.scan_root.clone()
                } else {
                    PathBuf::from(&run_root)
                };
                let opencode_input = agent::opencode::OpencodeTurnInput {
                    store: Arc::clone(store),
                    session_id: archived.session_id.clone(),
                    assistant_seq: archived.assistant_seq,
                    project_scope_id: scope.id.clone(),
                    mcp_base_url: format!("http://127.0.0.1:{}", state.bind.port()),
                    root,
                    mode: mode.to_owned(),
                    access: access.to_owned(),
                    question: question.clone(),
                    context: sidecar_context,
                    provider: Some(agent::opencode::OpencodeProvider {
                        base_url: provider_base_url,
                        model: model.clone(),
                        model_source,
                        api_key: provider_api_key,
                    }),
                    thinking: (!thinking.trim().is_empty()).then_some(thinking.clone()),
                    watcher_id: None,
                    allowed_tools: Vec::new(),
                    read_only: false,
                    cancel: cancel.clone(),
                    rescan: Arc::clone(&state.rescan),
                };
                let manager = Arc::clone(&state.opencode);
                let ran = tokio::task::spawn_blocking(move || {
                    agent::opencode::run_turn(&manager, opencode_input)
                })
                .await;
                if !run_root.is_empty() {
                    state.runs.end(&run_root, &run_scope, &cancel);
                }
                return match ran {
                    Ok(Ok(result)) => {
                        finish_turn_status(&lease, &result.status);
                        let turn_id = lease.id().to_owned();
                        drop(lease);
                        if result.reason == "final" && !watcher_origin {
                            spawn_wake_watchers_after_final(state, &scope, &result.answer);
                        }
                        Json(assistant::AssistantResponse {
                            ok: true,
                            turn_id: Some(turn_id),
                            answer: Some(result.answer),
                            error: None,
                            context: Some(summary),
                            session_id: Some(archived.session_id.clone()),
                            user_seq: Some(archived.user_seq),
                            assistant_seq: Some(archived.assistant_seq),
                            assistant_status: Some(result.status),
                            wrote: result.wrote,
                            model: result.model,
                            usage: result.usage,
                            duration_ms: Some(result.duration_ms),
                        })
                        .into_response()
                    }
                    Ok(Err(error)) => assistant_error(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        format!("OpenCode sidecar failed: {error}"),
                    ),
                    Err(error) => assistant_error(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        format!("OpenCode sidecar task failed: {error}"),
                    ),
                };
            }
            if active_engine != "builtin" {
                let Some(engine) = state.engines.external(&active_engine) else {
                    if !run_root.is_empty() {
                        state.runs.end(&run_root, &run_scope, &cancel);
                    }
                    return assistant_error(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        format!("agent engine `{active_engine}` is not registered"),
                    );
                };
                if image.is_some() {
                    if !run_root.is_empty() {
                        state.runs.end(&run_root, &run_scope, &cancel);
                    }
                    return assistant_error(
                        StatusCode::BAD_REQUEST,
                        format!(
                            "image attachments are not supported by agent engine `{active_engine}` yet"
                        ),
                    );
                }
                let mut engine_context = agent_context.clone();
                if let Some(digest) = request
                    .terminal_digest
                    .as_deref()
                    .map(str::trim)
                    .filter(|digest| !digest.is_empty())
                {
                    engine_context.push_str("\n\nTerminal tail:\n");
                    engine_context.push_str(digest);
                }
                let root = if run_root.is_empty() {
                    scope.scan_root.clone()
                } else {
                    PathBuf::from(&run_root)
                };
                let registry = Arc::clone(&state.engines);
                let engine_id = active_engine.clone();
                let store_for_engine = Arc::clone(store);
                let session_id = archived.session_id.clone();
                let assistant_seq = archived.assistant_seq;
                let project_scope_id = scope.id.clone();
                let mcp_base_url = format!("http://127.0.0.1:{}", state.bind.port());
                let question_for_engine = question.clone();
                let mode_for_engine = mode.to_owned();
                let access_for_engine = access.to_owned();
                let cancel_for_engine = cancel.clone();
                let rescan_for_engine = Arc::clone(&state.rescan);
                let ran = tokio::task::spawn_blocking(move || {
                    let input = agent::engine::ExternalTurnInput {
                        store: store_for_engine,
                        session_id,
                        assistant_seq,
                        project_scope_id,
                        mcp_base_url,
                        root,
                        mode: mode_for_engine,
                        access: access_for_engine,
                        question: question_for_engine,
                        context: engine_context,
                        cancel: cancel_for_engine,
                        tool_transport: None,
                        engine: &engine,
                        read_only: false,
                        allowed_tools: Vec::new(),
                        watcher_id: None,
                        parent_session_id: None,
                        parent_action_id: None,
                        rescan: Some(rescan_for_engine),
                    };
                    agent::engine::run_external_turn(&registry, input)
                })
                .await;
                if !run_root.is_empty() {
                    state.runs.end(&run_root, &run_scope, &cancel);
                }
                return match ran {
                    Ok(Ok(result)) => {
                        finish_turn_status(&lease, &result.status);
                        let turn_id = lease.id().to_owned();
                        drop(lease);
                        if result.reason == "final" && !watcher_origin {
                            spawn_wake_watchers_after_final(state, &scope, &result.answer);
                        }
                        Json(assistant::AssistantResponse {
                            ok: true,
                            turn_id: Some(turn_id),
                            answer: Some(result.answer),
                            error: None,
                            context: Some(summary),
                            session_id: Some(archived.session_id.clone()),
                            user_seq: Some(archived.user_seq),
                            assistant_seq: Some(archived.assistant_seq),
                            assistant_status: Some(result.status),
                            wrote: result.wrote,
                            model: result.model,
                            usage: result.usage,
                            duration_ms: Some(result.duration_ms),
                        })
                        .into_response()
                    }
                    Ok(Err(error)) => assistant_error(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        format!("Agent engine `{engine_id}` failed: {error}"),
                    ),
                    Err(error) => assistant_error(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        format!("Agent engine `{engine_id}` task failed: {error}"),
                    ),
                };
            }
            let Some(backend) = backend.as_ref() else {
                if !run_root.is_empty() {
                    state.runs.end(&run_root, &run_scope, &cancel);
                }
                return assistant_error(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "assistant is not configured — open AI setup in the browser and save a URL, \
                     model and key, or point FNSCOPE_LLM_BASE_URL at a local model"
                        .to_owned(),
                );
            };
            let turn = agent::run::TurnInput {
                store: Arc::clone(store),
                session_id: archived.session_id.clone(),
                assistant_seq: archived.assistant_seq,
                scan_root: scope.scan_root.clone(),
                terminal: Arc::clone(&state.terminal),
                backend: Arc::clone(backend),
                system: system.clone(),
                history: history.clone(),
                context: agent_context,
                question: question.clone(),
                image: image.clone(),
                mode: mode.to_owned(),
                access: access.to_owned(),
                allowed_tools: Vec::new(),
                read_only: false,
                // The same effective value the guidance and OpenCode runtime see,
                // so a saved `code` selection reaches the built-in registry.
                tool_mode: state.opencode.tool_mode(),
                cancel: cancel.clone(),
                rescan: Some(Arc::clone(&state.rescan)),
                project_scope_id: scope.id.clone(),
            };
            let ui_bridge = state.ui_bridge();
            let ran =
                tokio::task::spawn_blocking(move || agent::run::run_turn_with_ui(turn, ui_bridge))
                    .await;
            // Retire the entry before replying, so a delete that observes the
            // response never waits on a turn that has already sealed.
            if !run_root.is_empty() {
                state.runs.end(&run_root, &run_scope, &cancel);
            }
            return match ran {
                Ok(Ok(result)) => {
                    finish_turn_status(&lease, &result.status);
                    let turn_id = lease.id().to_owned();
                    drop(lease);
                    if result.reason == "final" && !watcher_origin {
                        spawn_wake_watchers_after_final(state, &scope, &result.answer);
                    }
                    Json(assistant::AssistantResponse {
                        ok: true,
                        turn_id: Some(turn_id),
                        answer: Some(result.answer),
                        error: None,
                        context: Some(summary),
                        session_id: Some(archived.session_id.clone()),
                        user_seq: Some(archived.user_seq),
                        assistant_seq: Some(archived.assistant_seq),
                        assistant_status: Some(result.status),
                        wrote: result.wrote,
                        model: result.model,
                        usage: result.usage,
                        duration_ms: Some(result.duration_ms),
                    })
                    .into_response()
                }
                Ok(Err(error)) => assistant_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("agent loop failed: {error}"),
                ),
                Err(error) => assistant_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("agent task failed: {error}"),
                ),
            };
        }
    }

    let Some(backend) = backend else {
        return assistant_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "assistant is not configured — open AI setup in the browser and save a URL, \
             model and key, or point FNSCOPE_LLM_BASE_URL at a local model"
                .to_owned(),
        );
    };
    let memory_backend = Arc::clone(&backend);
    let answer_backend = Arc::clone(&backend);
    let answered = tokio::task::spawn_blocking({
        let system = system.clone();
        let history = history.clone();
        let prompt = prompt.clone();
        let image = image.clone();
        move || answer_backend.answer(&system, &history, &prompt, image.as_deref())
    })
    .await;

    let (answer, status, failure) = match answered {
        Ok(Ok(answer)) => (Some(answer), "complete", None),
        Ok(Err(message)) => (
            None,
            "interrupted",
            Some((StatusCode::BAD_GATEWAY, message)),
        ),
        Err(error) => (
            None,
            "interrupted",
            Some((
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("assistant task failed: {error}"),
            )),
        ),
    };

    let succeeded = failure.is_none();
    if let Some(archived) = archived.as_ref() {
        if let Some(store) = store.as_ref() {
            let session_id = archived.session_id.clone();
            let seq = archived.assistant_seq;
            let status_owned = status.to_owned();
            let content = answer.clone();
            let store_for_update = Arc::clone(store);
            let updated = tokio::task::spawn_blocking(move || {
                store_for_update.update_assistant_message(
                    &session_id,
                    seq,
                    &status_owned,
                    content.as_deref(),
                    None,
                )
            })
            .await;
            // A failed archive write on a successful answer must be visible, not silent.
            if succeeded && !matches!(updated, Ok(Ok(()))) {
                return assistant_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "the answer could not be written to the session archive".to_owned(),
                );
            }
            if succeeded {
                let store_for_culture = Arc::clone(store);
                let session_for_culture = archived.session_id.clone();
                let previous_culture = archived.session.culture_notes.clone();
                let compaction_mode = archived.session.compaction_mode.clone();
                let culture_result =
                    tokio::task::spawn_blocking(move || -> anyhow::Result<String> {
                        let messages = store_for_culture
                            .list_assistant_messages(&session_for_culture, MAX_SESSION_MESSAGES)?;
                        let culture =
                            assistant_memory::update_culture(&previous_culture, &messages);
                        store_for_culture.set_assistant_culture(&session_for_culture, &culture)?;
                        Ok(culture)
                    })
                    .await;
                match culture_result {
                    Ok(Ok(culture)) => {
                        // LLM compaction is optional and detached: it never delays an answer.
                        if compaction_mode == "llm"
                            && assistant_memory::estimate_tokens(&culture)
                                > assistant_memory::CULTURE_TOKEN_CAP
                        {
                            let store_for_summary = Arc::clone(store);
                            let backend_for_summary = Arc::clone(&memory_backend);
                            let session_for_summary = archived.session_id.clone();
                            tokio::task::spawn_blocking(move || {
                                let compacted = assistant_memory::compact_culture(
                                    backend_for_summary.as_ref(),
                                    "llm",
                                    &culture,
                                );
                                let _ = store_for_summary
                                    .set_assistant_culture(&session_for_summary, &compacted);
                            });
                        }
                    }
                    Ok(Err(error)) => {
                        return assistant_error_archived(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            format!("could not update session memory: {error}"),
                            Some(archived),
                            status,
                        )
                    }
                    Err(error) => {
                        return assistant_error_archived(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            format!("session memory task failed: {error}"),
                            Some(archived),
                            status,
                        )
                    }
                }
            }
        }
    }

    if let Some((status_code, message)) = failure {
        finish_turn_status(&lease, status);
        return assistant_error_archived(status_code, message, archived.as_ref(), status);
    }

    let (session_id, user_seq, assistant_seq, assistant_status) = match archived.as_ref() {
        Some(archived) => (
            Some(archived.session_id.clone()),
            Some(archived.user_seq),
            Some(archived.assistant_seq),
            Some(status.to_owned()),
        ),
        None => (None, None, None, None),
    };
    finish_turn_status(&lease, status);
    let turn_id = lease.id().to_owned();
    drop(lease);
    // The plain answer path is a clean final turn too; watcher-originated
    // finals never wake watchers again.
    if let Some(answer) = answer.as_deref().filter(|_| !watcher_origin) {
        spawn_wake_watchers_after_final(state, &scope, answer);
    }
    Json(assistant::AssistantResponse {
        ok: true,
        turn_id: Some(turn_id),
        answer,
        error: None,
        context: Some(summary),
        session_id,
        user_seq,
        assistant_seq,
        assistant_status,
        wrote: false,
        model: None,
        usage: None,
        duration_ms: None,
    })
    .into_response()
}

#[cfg(test)]
mod tests;

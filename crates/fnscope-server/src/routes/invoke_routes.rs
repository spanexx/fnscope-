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

/// Compatibility route: invokes against the workspace's default scope.
pub(crate) async fn invoke(
    State(state): State<Arc<AppState>>,
    Json(request): Json<InvokeRequest>,
) -> Response {
    let default_scope = state.registry.default_scope();
    invoke_in_scope(&state, &default_scope, request).await
}

/// Compatibility stream: NDJSON stages, then the final response.
pub(crate) async fn invoke_stream(
    State(state): State<Arc<AppState>>,
    Json(request): Json<InvokeRequest>,
) -> Response {
    let default_scope = state.registry.default_scope();
    stream_in_scope(state, default_scope, request)
}

/// Additive route: invokes only inside one whitelisted scope.
pub(crate) async fn scoped_invoke(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(request): Json<InvokeRequest>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    invoke_in_scope(&state, &id, request).await
}

/// Additive stream: validates the scope before sending any stage.
pub(crate) async fn scoped_invoke_stream(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(request): Json<InvokeRequest>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    stream_in_scope(state, id, request)
}

/// Validates the scope, then emits progress from a detached task.
pub(crate) fn stream_in_scope(
    state: Arc<AppState>,
    scope_id: String,
    request: InvokeRequest,
) -> Response {
    if state.registry.scope(&scope_id).is_none() {
        return unknown_scope(&scope_id);
    }
    let (sender, receiver) = mpsc::channel::<Result<Bytes, Infallible>>(8);
    tokio::spawn(async move {
        let result = invoke_result(&state, &scope_id, request, Some(&sender)).await;
        let event = match result {
            Ok(response) => json!({ "stage": "done", "response": response }),
            Err(response) => json!({
                "stage": "failed",
                "error": response
                    .status()
                    .canonical_reason()
                    .unwrap_or("invoke failed"),
            }),
        };
        send_stream_event(&sender, event).await;
    });
    let body = Body::from_stream(ReceiverStream::new(receiver));
    (
        [
            (header::CONTENT_TYPE, "application/x-ndjson"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        body,
    )
        .into_response()
}

/// Dispatches an invocation to the simulator or to a bounded language process.
pub(crate) async fn invoke_in_scope(
    state: &AppState,
    scope_id: &str,
    request: InvokeRequest,
) -> Response {
    match invoke_result(state, scope_id, request, None).await {
        Ok(response) => Json(response).into_response(),
        Err(response) => response,
    }
}

/// Shared invoke path; streaming passes a sender so stages arrive before the result.
pub(crate) async fn invoke_result(
    state: &AppState,
    scope_id: &str,
    request: InvokeRequest,
    progress: Option<&mpsc::Sender<Result<Bytes, Infallible>>>,
) -> Result<InvokeResponse, Response> {
    let started = Instant::now();
    let request_fn_id = request.fn_id.clone();

    let Some(scope) = state.registry.scope(scope_id) else {
        return Err(unknown_scope(scope_id));
    };
    send_stage(progress, "loading").await;
    let graph = match state.registry.load(&scope).await {
        Ok(graph) => graph,
        Err(error) => {
            return Ok(InvokeResponse {
                ok: false,
                fn_id: Some(request_fn_id),
                error: Some(error.message()),
                duration_ms: started.elapsed().as_secs_f64() * 1000.0,
                ..Default::default()
            });
        }
    };
    send_stage(progress, "preparing").await;

    let simulated = simulate(&graph, &request);
    let configured = state.registry.invoke_mode(&scope);
    let mode = match request.live {
        Some(false) => InvokeMode::Simulate,
        Some(true) if configured == InvokeMode::Simulate => live_mode_for(&graph, &request),
        Some(true) => configured,
        None => configured,
    };
    let mut response = match mode {
        InvokeMode::Simulate => simulated.clone(),
        mode => {
            // The permit is moved into the blocking task so the slot is released only
            // after the language process tree has been waited for or timed out.
            let permit = match Arc::clone(&state.runner_slots).try_acquire_owned() {
                Ok(permit) => permit,
                Err(_) => {
                    let reason = runner::failure_message(
                        mode,
                        &runner::Failure::preflight(
                            "too many concurrent live invocations; try again",
                        ),
                    );
                    return Ok(fallback_for(simulated, &reason));
                }
            };
            send_stage(progress, "running").await;
            let scratch_base = scratch_base_for(mode, &scope.manifest_path);
            let scan_root = scope.scan_root.clone();
            match tokio::task::spawn_blocking(move || {
                let _permit = permit;
                let target = runner::RunTarget::from_graph(&graph, &request, &scan_root)
                    .map_err(runner::Failure::preflight)?;
                runner::invoke(mode, &target, &runner::RunLimits::default(), &scratch_base)
            })
            .await
            {
                Ok(Ok(envelope)) => envelope.into(),
                Ok(Err(failure)) => {
                    let reason = runner::failure_message(mode, &failure);
                    fallback_for(simulated.clone(), &reason)
                }
                Err(join_error) => {
                    let reason = runner::failure_message(
                        mode,
                        &runner::Failure::execution(format!("task panicked: {join_error}")),
                    );
                    fallback_for(simulated.clone(), &reason)
                }
            }
        }
    };

    // Keep the deterministic steps and overlay whatever the harness observed.
    let mut trace = simulated.trace.clone();
    trace.extend(response.trace);
    response.trace = trace;
    response.fn_id = Some(request_fn_id.clone());
    for entry in response.trace.values_mut() {
        if entry.fn_id.is_none() {
            entry.fn_id = Some(request_fn_id.clone());
        }
    }

    response.duration_ms = started.elapsed().as_secs_f64() * 1000.0;
    Ok(response)
}

/// Serialize one NDJSON event; a closed channel means the client left.
pub(crate) async fn send_stream_event(
    sender: &mpsc::Sender<Result<Bytes, Infallible>>,
    event: Value,
) {
    let mut line =
        serde_json::to_vec(&event).unwrap_or_else(|_| b"{\"stage\":\"failed\"}".to_vec());
    line.push(b'\n');
    let _ = sender.send(Ok(Bytes::from(line))).await;
}

/// Emit one progress stage when the caller is streaming.
pub(crate) async fn send_stage(
    progress: Option<&mpsc::Sender<Result<Bytes, Infallible>>>,
    stage: &str,
) {
    if let Some(sender) = progress {
        send_stream_event(sender, json!({ "stage": stage })).await;
    }
}

/// Keeps the simulated payload but records why live execution was unavailable.
pub(crate) fn fallback_for(mut simulated: InvokeResponse, reason: &str) -> InvokeResponse {
    simulated.error = Some(reason.to_owned());
    simulated
}

/// Node scratch must stay visible to a Windows Node launched from WSL; other
/// harnesses get the system temp directory.
pub(crate) fn scratch_base_for(mode: InvokeMode, manifest_path: &Path) -> PathBuf {
    if let Some(value) = std::env::var_os("FNSCOPE_INVOKE_SCRATCH") {
        if !value.is_empty() {
            return PathBuf::from(value);
        }
    }
    match mode {
        InvokeMode::Node => manifest_path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| std::env::temp_dir())),
        _ => std::env::temp_dir(),
    }
}

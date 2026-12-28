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

/// Builds a deterministic trace from the manifest's steps without executing code.
/// Picks a live runner for a per-run `live: true` override.
pub(crate) fn live_mode_for(graph: &FnGraph, request: &InvokeRequest) -> InvokeMode {
    let Some(function) = graph
        .functions
        .iter()
        .find(|function| function.id == request.fn_id)
    else {
        return InvokeMode::Simulate;
    };
    match function
        .file_path
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "ts" | "tsx" | "js" | "jsx" => InvokeMode::Node,
        "py" => InvokeMode::Python,
        "go" => InvokeMode::Go,
        "rs" => InvokeMode::Rust,
        _ => InvokeMode::Simulate,
    }
}

pub(crate) fn simulate(graph: &FnGraph, request: &InvokeRequest) -> InvokeResponse {
    let mut response = InvokeResponse {
        fn_id: Some(request.fn_id.clone()),
        ..Default::default()
    };

    match graph
        .functions
        .iter()
        .find(|function| function.id == request.fn_id)
    {
        Some(function) => {
            for step in &function.steps {
                response.trace.insert(
                    step.id.clone(),
                    TraceEntry {
                        status: "simulated".to_owned(),
                        output: step.output.clone(),
                        fn_id: Some(function.id.clone()),
                        step_id: Some(function.global_step_id(&step.id)),
                        input_ids: step.input_ids.clone(),
                    },
                );
            }
            response.ok = true;
            response.data = Some(json!({
                "simulated": true,
                "function": &function.name,
                "inputs": &request.args,
                "expectedReturnType": &function.returns.type_,
            }));
        }
        None => {
            response.ok = false;
            response.error = Some(format!("unknown fnId: {}", request.fn_id));
        }
    }

    response
}

/// Resolves a function's source file and refuses anything outside the scope root.
///
/// Canonicalization follows symlinks, so a manifest cannot point a runner at a file outside the
/// project even if it contains absolute paths, `..` segments or links.
pub(crate) fn resolve_module(
    graph: &FnGraph,
    function: &FnRecord,
    scan_root: &Path,
) -> Result<(PathBuf, PathBuf), String> {
    let file_path = Path::new(&function.file_path);
    if file_path.is_absolute() {
        return Err("module path must be relative to the scope root".to_owned());
    }

    let root = if scan_root.as_os_str().is_empty() {
        let recorded = PathBuf::from(&graph.root_dir);
        if recorded.is_absolute() {
            recorded
        } else {
            std::env::current_dir()
                .map_err(|err| format!("cannot read current directory: {err}"))?
                .join(recorded)
        }
    } else {
        scan_root.to_path_buf()
    };
    let root =
        std::fs::canonicalize(&root).map_err(|err| format!("cannot resolve scope root: {err}"))?;
    let candidate = root.join(file_path);
    let module =
        std::fs::canonicalize(&candidate).map_err(|err| format!("cannot resolve module: {err}"))?;
    if !module.starts_with(&root) {
        return Err("module path escapes the scope root".to_owned());
    }
    if !module.is_file() {
        return Err("module path is not a file".to_owned());
    }
    Ok((root, module))
}

/// Binds the listener and serves the router until the process is stopped.
pub async fn serve(config: ServerConfig) -> anyhow::Result<()> {
    let listener = tokio::net::TcpListener::bind(config.bind).await?;
    println!("fnscope UI on http://{}", config.bind);
    axum::serve(listener, router(config)).await?;
    Ok(())
}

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

/// Reports whether the optional local voice provider is reachable.
pub(crate) async fn voice_status() -> Json<voice::VoiceStatus> {
    let config = voice::VoiceConfig::from_env();
    let status = tokio::task::spawn_blocking(move || config.status())
        .await
        .unwrap_or_else(|_| voice::VoiceStatus::unavailable());
    Json(status)
}

/// Proxies one synthesis call; the provider's WAV bytes go back unchanged.
pub(crate) async fn voice_tts(Json(request): Json<voice::VoiceTtsRequest>) -> Response {
    let config = voice::VoiceConfig::from_env();
    match tokio::task::spawn_blocking(move || config.synthesize(&request)).await {
        Ok(Ok(bytes)) => {
            ([(header::CONTENT_TYPE, "audio/wav")], Bytes::from(bytes)).into_response()
        }
        Ok(Err(message)) => voice_error(StatusCode::BAD_GATEWAY, message),
        Err(error) => voice_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("voice task failed: {error}"),
        ),
    }
}

/// Proxies one raw audio window to the provider and returns its transcript JSON.
pub(crate) async fn voice_stt(
    Query(query): Query<voice::VoiceSttQuery>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("audio/wav")
        .to_owned();
    let config = voice::VoiceConfig::from_env();
    match tokio::task::spawn_blocking(move || config.transcribe(&query, &body, &content_type)).await
    {
        Ok(Ok(value)) => Json(value).into_response(),
        Ok(Err(message)) => voice_error(StatusCode::BAD_GATEWAY, message),
        Err(error) => voice_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("voice task failed: {error}"),
        ),
    }
}

/// One small error shape; it never includes the provider token.
pub(crate) fn voice_error(status: StatusCode, message: String) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

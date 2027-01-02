//! OpenCode v2 API adapter: pure normalization into the existing turn translator.
//!
//! The rest of `opencode.rs` speaks the legacy v1 snapshot shape (`{info, parts}`
//! messages and `{type, properties}` events). This module converts v2 `/api/...`
//! responses and `{type, data}` events into those shapes so the translator,
//! task mapping and UI event rows stay unchanged.

use base64::Engine as _;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::hash::{BuildHasher, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// API surface detected on a live sidecar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ApiVersion {
    /// Legacy `/global/health`, `/session/...`, `/event` API.
    V1,
    /// Current `/api/info`, `/api/session/...`, `/api/event` API with Basic auth.
    V2,
}

/// Extracts the version token from `opencode v2.7.0` or `/api/info` `version`.
pub(super) fn normalize_version(raw: &str) -> String {
    let trimmed = raw.trim();
    let Some(token) = trimmed
        .split_whitespace()
        .rev()
        .find(|part| part.chars().any(|ch| ch.is_ascii_digit()))
    else {
        return String::new();
    };
    let token = token
        .strip_prefix('v')
        .or_else(|| token.strip_prefix('V'))
        .unwrap_or(token);
    token
        .trim_matches(|ch: char| {
            !(ch.is_ascii_alphanumeric() || ch == '.' || ch == '-' || ch == '+')
        })
        .to_owned()
}

/// Basic auth header for the per-sidecar password (username is always `opencode`).
pub(super) fn basic_auth_header(password: &str) -> String {
    let encoded = base64::engine::general_purpose::STANDARD
        .encode(format!("opencode:{}", password.trim()).as_bytes());
    format!("Basic {encoded}")
}

/// Generates a random per-sidecar password from OS-seeded hash state and process entropy.
pub(super) fn generate_sidecar_password() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    let mut bytes = [0u8; 32];
    for (index, chunk) in bytes.chunks_mut(8).enumerate() {
        let state = std::collections::hash_map::RandomState::new();
        let mut hasher = state.build_hasher();
        hasher.write_u128(nanos);
        hasher.write_u32(std::process::id());
        hasher.write_u64(COUNTER.fetch_add(1, Ordering::Relaxed));
        hasher.write_usize(index);
        chunk.copy_from_slice(&hasher.finish().to_le_bytes());
    }
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// Parses the `{"url":"http://127.0.0.1:<port>"}` line printed by `serve --stdio`.
pub(super) fn sidecar_url_from_line(line: &str) -> Option<String> {
    let value: Value = serde_json::from_str(line.trim()).ok()?;
    let url = value.get("url")?.as_str()?.trim().trim_end_matches('/');
    (url.starts_with("http://") || url.starts_with("https://")).then(|| url.to_owned())
}

/// Joins the text blocks of a v2 message content/tool-content array.
pub(super) fn content_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.trim().to_owned(),
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| {
                item.as_str()
                    .map(str::to_owned)
                    .or_else(|| item.get("text").and_then(Value::as_str).map(str::to_owned))
            })
            .map(|text| text.trim().to_owned())
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        Some(Value::Object(object)) => object
            .get("text")
            .and_then(Value::as_str)
            .map(|text| text.trim().to_owned())
            .unwrap_or_default(),
        _ => String::new(),
    }
}

/// Renders one v2 `StructuredError` (or string) as a readable failure message.
pub(super) fn structured_error_message(error: Option<&Value>) -> String {
    let Some(error) = error.filter(|value| !value.is_null()) else {
        return String::new();
    };
    if let Some(text) = error.as_str() {
        return text.trim().to_owned();
    }
    let nested = error.get("error").filter(|value| value.is_object());
    for source in [Some(error), nested].into_iter().flatten() {
        for key in ["message", "detail", "reason"] {
            if let Some(text) = source.get(key).and_then(Value::as_str) {
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    return trimmed.to_owned();
                }
            }
        }
    }
    error.to_string()
}

/// Maps a v2 finish reason to the legacy `step-finish` reason vocabulary.
pub(super) fn normalize_finish(reason: &str) -> String {
    match reason.trim() {
        "stop" => "stop".to_owned(),
        "tool-calls" | "tool_calls" => "tool-calls".to_owned(),
        "length" | "max-tokens" => "length".to_owned(),
        "content-filter" => "content-filter".to_owned(),
        "error" => "error".to_owned(),
        "aborted" | "interrupted" => "aborted".to_owned(),
        "" => "stop".to_owned(),
        _ => "unknown".to_owned(),
    }
}

pub(super) fn text_part_id(message_id: &str, ordinal: u64) -> String {
    format!("{message_id}:text:{ordinal}")
}

pub(super) fn reasoning_part_id(message_id: &str, ordinal: u64) -> String {
    format!("{message_id}:reasoning:{ordinal}")
}

pub(super) fn finish_part_id(message_id: &str) -> String {
    format!("{message_id}:finish")
}

fn object_or_empty(value: Option<&Value>) -> Value {
    value
        .filter(|value| value.is_object())
        .cloned()
        .unwrap_or_else(|| json!({}))
}

fn parse_input_text(value: Option<&Value>) -> Value {
    match value {
        Some(Value::String(text)) => serde_json::from_str::<Value>(text)
            .ok()
            .filter(Value::is_object)
            .unwrap_or_else(|| json!({})),
        Some(value) if value.is_object() => value.clone(),
        _ => json!({}),
    }
}

/// Normalizes v2 token counters to the v1 shape (including a computed total).
pub(super) fn normalize_tokens(tokens: Option<&Value>) -> Option<Value> {
    let tokens = tokens?;
    if !tokens.is_object() {
        return None;
    }
    let number = |key: &str| tokens.get(key).and_then(Value::as_u64).unwrap_or(0);
    let input = number("input");
    let output = number("output");
    let reasoning = number("reasoning");
    let cache_read = tokens
        .pointer("/cache/read")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let cache_write = tokens
        .pointer("/cache/write")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let total = tokens
        .get("total")
        .and_then(Value::as_u64)
        .unwrap_or(input + output + reasoning + cache_read);
    Some(json!({
        "total": total,
        "input": input,
        "output": output,
        "reasoning": reasoning,
        "cache": { "read": cache_read, "write": cache_write }
    }))
}

/// Converts one v2 tool state into the legacy tool-state shape the translator reads.
fn normalize_tool_state(state: Option<&Value>, part_time: Option<&Value>) -> Value {
    let state = state.cloned().unwrap_or_else(|| json!({}));
    let status = state
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("pending");
    let mut output = match status {
        "streaming" => json!({
            "status": "pending",
            "input": parse_input_text(state.get("input")),
        }),
        "running" => json!({
            "status": "running",
            "input": object_or_empty(state.get("input")),
            "metadata": state.get("metadata").cloned().unwrap_or_else(|| json!({})),
        }),
        "completed" => {
            let mut value = json!({
                "status": "completed",
                "input": object_or_empty(state.get("input")),
                "output": content_text(state.get("content").or_else(|| state.get("output"))),
            });
            if let Some(metadata) = state.get("metadata").filter(|value| value.is_object()) {
                value["metadata"] = metadata.clone();
            }
            value
        }
        "error" => {
            let mut value = json!({
                "status": "error",
                "input": object_or_empty(state.get("input")),
                "error": structured_error_message(state.get("error")),
            });
            let text = content_text(state.get("content").or_else(|| state.get("output")));
            if !text.is_empty() {
                value["output"] = json!(text);
            }
            if let Some(metadata) = state.get("metadata").filter(|value| value.is_object()) {
                value["metadata"] = metadata.clone();
            }
            value
        }
        _ => json!({
            "status": status,
            "input": object_or_empty(state.get("input")),
        }),
    };
    if let Some(time) = part_time {
        let start = time
            .get("ran")
            .or_else(|| time.get("created"))
            .and_then(Value::as_u64);
        let end = time.get("completed").and_then(Value::as_u64);
        if start.is_some() || end.is_some() {
            output["time"] = json!({
                "start": start,
                "end": end,
            });
        }
    }
    output
}

/// Normalizes v2 `/api/session/{id}/message` items into v1 `{info, parts}` snapshots.
pub(super) fn normalize_v2_messages(session_id: &str, raw_messages: &[Value]) -> Vec<Value> {
    let mut out = Vec::new();
    for message in raw_messages {
        if message.get("type").and_then(Value::as_str) != Some("assistant") {
            continue;
        }
        let Some(message_id) = message.get("id").and_then(Value::as_str) else {
            continue;
        };
        let mut info = json!({
            "id": message_id,
            "role": "assistant",
            "sessionID": message
                .get("sessionID")
                .and_then(Value::as_str)
                .unwrap_or(session_id),
        });
        if let Some(model) = message.get("model") {
            if let Some(provider) = model.get("providerID").and_then(Value::as_str) {
                info["providerID"] = json!(provider);
            }
            if let Some(model_id) = model
                .get("id")
                .or_else(|| model.get("modelID"))
                .and_then(Value::as_str)
            {
                info["modelID"] = json!(model_id);
            }
        }
        if let Some(tokens) = normalize_tokens(message.get("tokens")) {
            info["tokens"] = tokens;
        }
        if let Some(error) = message.get("error").filter(|value| !value.is_null()) {
            info["error"] = error.clone();
        }
        let mut parts = Vec::new();
        let mut text_ordinal = 0u64;
        let mut reasoning_ordinal = 0u64;
        for item in message
            .get("content")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            match item.get("type").and_then(Value::as_str).unwrap_or("") {
                "text" => {
                    let id = text_part_id(message_id, text_ordinal);
                    text_ordinal += 1;
                    parts.push(json!({
                        "id": id,
                        "type": "text",
                        "text": item.get("text").and_then(Value::as_str).unwrap_or(""),
                    }));
                }
                "reasoning" => {
                    let id = reasoning_part_id(message_id, reasoning_ordinal);
                    reasoning_ordinal += 1;
                    let mut part = json!({
                        "id": id,
                        "type": "reasoning",
                        "text": item.get("text").and_then(Value::as_str).unwrap_or(""),
                    });
                    if let Some(time) = item.get("time") {
                        let start = time.get("created").and_then(Value::as_u64);
                        let end = time.get("completed").and_then(Value::as_u64);
                        part["time"] = json!({ "start": start, "end": end });
                    }
                    parts.push(part);
                }
                "tool" => {
                    let call_id = item
                        .get("id")
                        .and_then(Value::as_str)
                        .filter(|id| !id.trim().is_empty())
                        .unwrap_or("opencode-tool");
                    let name = item.get("name").and_then(Value::as_str).unwrap_or("tool");
                    let state = normalize_tool_state(item.get("state"), item.get("time"));
                    parts.push(json!({
                        "id": call_id,
                        "type": "tool",
                        "tool": name,
                        "callID": call_id,
                        "state": state,
                    }));
                }
                _ => {}
            }
        }
        if let Some(finish) = message.get("finish").and_then(Value::as_str) {
            let mut part = json!({
                "id": finish_part_id(message_id),
                "type": "step-finish",
                "reason": normalize_finish(finish),
            });
            if let Some(tokens) = message.get("tokens").filter(|value| value.is_object()) {
                part["tokens"] = tokens.clone();
            }
            if let Some(error) = message.get("error").filter(|value| !value.is_null()) {
                part["error"] = error.clone();
            }
            parts.push(part);
        }
        out.push(json!({
            "info": info,
            "parts": parts,
        }));
    }
    out
}

/// Builds a v1-shaped provider catalog with models/variants from v2 `/api/model`.
pub(super) fn normalize_v2_provider_catalog(providers: &Value, models: &Value) -> Value {
    let provider_list = providers
        .get("data")
        .and_then(Value::as_array)
        .or_else(|| providers.as_array());
    let model_list = models
        .get("data")
        .and_then(Value::as_array)
        .or_else(|| models.as_array());
    let mut grouped: BTreeMap<String, Value> = BTreeMap::new();
    let ensure_provider = |grouped: &mut BTreeMap<String, Value>, provider_id: &str| {
        grouped.entry(provider_id.to_owned()).or_insert_with(|| {
            json!({
                "id": provider_id,
                "name": provider_id,
                "models": {},
            })
        });
    };
    for provider in provider_list.into_iter().flatten() {
        let Some(id) = provider.get("id").and_then(Value::as_str) else {
            continue;
        };
        let entry = grouped.entry(id.to_owned()).or_insert_with(|| {
            json!({
                "id": id,
                "name": id,
                "models": {},
            })
        });
        if let Some(name) = provider.get("name").and_then(Value::as_str) {
            entry["name"] = json!(name);
        }
    }
    for model in model_list.into_iter().flatten() {
        let provider_id = model
            .get("providerID")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let model_id = model
            .get("modelID")
            .and_then(Value::as_str)
            .or_else(|| model.get("id").and_then(Value::as_str))
            .unwrap_or("")
            .trim();
        if provider_id.is_empty() || model_id.is_empty() {
            continue;
        }
        ensure_provider(&mut grouped, provider_id);
        let mut model_entry = json!({
            "id": model_id,
            "name": model.get("name").and_then(Value::as_str).unwrap_or(model_id),
        });
        if let Some(variants) = model.get("variants") {
            model_entry["variants"] = variants.clone();
        }
        if let Some(models) = grouped
            .get_mut(provider_id)
            .and_then(|provider| provider.get_mut("models"))
            .and_then(Value::as_object_mut)
        {
            models.insert(model_id.to_owned(), model_entry);
        }
    }
    json!({ "providers": grouped.into_values().collect::<Vec<_>>() })
}

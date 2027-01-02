//! Translates OpenCode v2 `/api/event` frames into legacy-shaped SSE events.

use super::opencode_v2::{
    finish_part_id, normalize_finish, normalize_tokens, reasoning_part_id, text_part_id,
};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

#[path = "opencode_v2_tool_events.rs"]
mod tool_events;

/// Stateful normalizer for one v2 turn event stream.
#[derive(Default)]
pub(super) struct V2EventNormalizer {
    seen_messages: HashSet<String>,
    seen_parts: HashSet<String>,
    tool_names: HashMap<String, String>,
    tool_inputs: HashMap<String, Value>,
    part_starts: HashMap<String, u64>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn data_of(event: &Value) -> &Value {
    event.get("data").unwrap_or(event)
}

fn string_at<'a>(value: &'a Value, keys: &[&str]) -> &'a str {
    for key in keys {
        if let Some(text) = value.get(*key).and_then(Value::as_str) {
            if !text.trim().is_empty() {
                return text;
            }
        }
    }
    ""
}

fn model_info(model: Option<&Value>) -> Option<(String, String)> {
    let model = model?;
    let provider = model
        .get("providerID")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    let id = model
        .get("id")
        .or_else(|| model.get("modelID"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    if id.is_empty() && provider.is_empty() {
        None
    } else {
        Some((provider, id))
    }
}

impl V2EventNormalizer {
    /// Converts one v2 `{type, data}` frame into zero or more v1 `{type, properties}` frames.
    pub(super) fn normalize(&mut self, event: &Value) -> Vec<Value> {
        if event.get("properties").is_some() && event.get("data").is_none() {
            return vec![event.clone()];
        }
        let event_type = event.get("type").and_then(Value::as_str).unwrap_or("");
        let data = data_of(event);
        let session_id = string_at(data, &["sessionID"]).to_owned();
        let mut out = Vec::new();
        match event_type {
            "session.step.started" => {
                let message_id = string_at(data, &["assistantMessageID"]);
                self.ensure_message(&mut out, &session_id, message_id, data.get("model"));
            }
            "session.text.started" => {
                let message_id = string_at(data, &["assistantMessageID"]);
                self.ensure_message(&mut out, &session_id, message_id, None);
                let ordinal = data.get("ordinal").and_then(Value::as_u64).unwrap_or(0);
                let part_id = text_part_id(message_id, ordinal);
                if self.seen_parts.insert(part_id.clone()) {
                    self.push_part(
                        &mut out,
                        &session_id,
                        json!({
                            "id": part_id,
                            "messageID": message_id,
                            "sessionID": session_id,
                            "type": "text",
                            "text": "",
                        }),
                    );
                }
            }
            "session.text.delta" => {
                let message_id = string_at(data, &["assistantMessageID"]);
                self.ensure_message(&mut out, &session_id, message_id, None);
                let ordinal = data.get("ordinal").and_then(Value::as_u64).unwrap_or(0);
                let part_id = text_part_id(message_id, ordinal);
                self.ensure_part(&mut out, &session_id, message_id, &part_id, "text", None);
                let delta = data.get("delta").and_then(Value::as_str).unwrap_or("");
                if !delta.is_empty() {
                    self.push_delta(&mut out, &session_id, message_id, &part_id, delta);
                }
            }
            "session.text.ended" => {
                let message_id = string_at(data, &["assistantMessageID"]);
                self.ensure_message(&mut out, &session_id, message_id, None);
                let ordinal = data.get("ordinal").and_then(Value::as_u64).unwrap_or(0);
                let part_id = text_part_id(message_id, ordinal);
                self.seen_parts.insert(part_id.clone());
                self.push_part(
                    &mut out,
                    &session_id,
                    json!({
                        "id": part_id,
                        "messageID": message_id,
                        "sessionID": session_id,
                        "type": "text",
                        "text": data.get("text").and_then(Value::as_str).unwrap_or(""),
                    }),
                );
            }
            "session.reasoning.started" => {
                let message_id = string_at(data, &["assistantMessageID"]);
                self.ensure_message(&mut out, &session_id, message_id, None);
                let ordinal = data.get("ordinal").and_then(Value::as_u64).unwrap_or(0);
                let part_id = reasoning_part_id(message_id, ordinal);
                let start = now_ms();
                self.part_starts.insert(part_id.clone(), start);
                self.seen_parts.insert(part_id.clone());
                self.push_part(
                    &mut out,
                    &session_id,
                    json!({
                        "id": part_id,
                        "messageID": message_id,
                        "sessionID": session_id,
                        "type": "reasoning",
                        "text": "",
                        "time": { "start": start },
                    }),
                );
            }
            "session.reasoning.delta" => {
                let message_id = string_at(data, &["assistantMessageID"]);
                self.ensure_message(&mut out, &session_id, message_id, None);
                let ordinal = data.get("ordinal").and_then(Value::as_u64).unwrap_or(0);
                let part_id = reasoning_part_id(message_id, ordinal);
                let start = *self
                    .part_starts
                    .entry(part_id.clone())
                    .or_insert_with(now_ms);
                self.ensure_part(
                    &mut out,
                    &session_id,
                    message_id,
                    &part_id,
                    "reasoning",
                    Some(start),
                );
                let delta = data.get("delta").and_then(Value::as_str).unwrap_or("");
                if !delta.is_empty() {
                    self.push_delta(&mut out, &session_id, message_id, &part_id, delta);
                }
            }
            "session.reasoning.ended" => {
                let message_id = string_at(data, &["assistantMessageID"]);
                self.ensure_message(&mut out, &session_id, message_id, None);
                let ordinal = data.get("ordinal").and_then(Value::as_u64).unwrap_or(0);
                let part_id = reasoning_part_id(message_id, ordinal);
                let end = now_ms();
                let start = self.part_starts.remove(&part_id).unwrap_or(end);
                self.seen_parts.insert(part_id.clone());
                self.push_part(
                    &mut out,
                    &session_id,
                    json!({
                        "id": part_id,
                        "messageID": message_id,
                        "sessionID": session_id,
                        "type": "reasoning",
                        "text": data.get("text").and_then(Value::as_str).unwrap_or(""),
                        "time": { "start": start, "end": end },
                    }),
                );
            }
            "session.tool.input.started"
            | "session.tool.input.ended"
            | "session.tool.called"
            | "session.tool.success"
            | "session.tool.failed" => {
                if let Some(mut translated) =
                    tool_events::normalize_tool_event(self, event_type, data, &session_id)
                {
                    out.append(&mut translated);
                }
            }
            "session.step.ended" => {
                let message_id = string_at(data, &["assistantMessageID"]);
                self.ensure_message(&mut out, &session_id, message_id, None);
                if !message_id.is_empty() {
                    let reason = normalize_finish(
                        data.get("finish").and_then(Value::as_str).unwrap_or("stop"),
                    );
                    let mut part = json!({
                        "id": finish_part_id(message_id),
                        "messageID": message_id,
                        "sessionID": session_id,
                        "type": "step-finish",
                        "reason": reason,
                    });
                    if let Some(tokens) = normalize_tokens(data.get("tokens")) {
                        part["tokens"] = tokens;
                    }
                    self.push_part(&mut out, &session_id, part);
                }
            }
            "session.step.failed" => {
                let message_id = string_at(data, &["assistantMessageID"]);
                self.ensure_message(&mut out, &session_id, message_id, None);
                if let Some(error) = data.get("error").filter(|value| !value.is_null()) {
                    out.push(json!({
                        "type": "session.error",
                        "properties": { "sessionID": session_id, "error": error },
                    }));
                }
            }
            "session.execution.started" => {
                out.push(json!({
                    "type": "session.status",
                    "properties": {
                        "sessionID": session_id,
                        "status": { "type": "busy" },
                    },
                }));
            }
            "session.execution.succeeded" | "session.execution.interrupted" => {
                out.push(json!({
                    "type": "session.idle",
                    "properties": { "sessionID": session_id },
                }));
            }
            "session.execution.failed" => {
                if let Some(error) = data.get("error").filter(|value| !value.is_null()) {
                    out.push(json!({
                        "type": "session.error",
                        "properties": { "sessionID": session_id, "error": error },
                    }));
                }
                out.push(json!({
                    "type": "session.idle",
                    "properties": { "sessionID": session_id },
                }));
            }
            "session.error" => {
                let error = data.get("error").cloned().unwrap_or_else(|| data.clone());
                out.push(json!({
                    "type": "session.error",
                    "properties": { "sessionID": session_id, "error": error },
                }));
            }
            "permission.asked" => {
                let request_id = string_at(data, &["id"]);
                let action = string_at(data, &["action", "permission"]).to_owned();
                let patterns: Vec<Value> = data
                    .get("resources")
                    .and_then(Value::as_array)
                    .or_else(|| data.get("patterns").and_then(Value::as_array))
                    .cloned()
                    .unwrap_or_default();
                out.push(json!({
                    "type": "permission.asked",
                    "properties": {
                        "id": request_id,
                        "sessionID": session_id,
                        "permission": action,
                        "patterns": patterns,
                    },
                }));
            }
            "filesystem.changed" => {
                let file = string_at(data, &["file", "path"]).to_owned();
                out.push(json!({
                    "type": "file.edited",
                    "properties": { "file": file },
                }));
            }
            _ => {}
        }
        out
    }

    fn ensure_message(
        &mut self,
        out: &mut Vec<Value>,
        session_id: &str,
        message_id: &str,
        model: Option<&Value>,
    ) {
        if message_id.is_empty() {
            return;
        }
        if !self.seen_messages.insert(message_id.to_owned()) {
            return;
        }
        let mut info = json!({
            "id": message_id,
            "role": "assistant",
            "sessionID": session_id,
        });
        if let Some((provider, model_id)) = model_info(model) {
            if !provider.is_empty() {
                info["providerID"] = json!(provider);
            }
            if !model_id.is_empty() {
                info["modelID"] = json!(model_id);
            }
        }
        out.push(json!({
            "type": "message.updated",
            "properties": {
                "sessionID": session_id,
                "info": info,
            },
        }));
    }

    fn ensure_part(
        &mut self,
        out: &mut Vec<Value>,
        session_id: &str,
        message_id: &str,
        part_id: &str,
        kind: &str,
        start: Option<u64>,
    ) {
        if self.seen_parts.insert(part_id.to_owned()) {
            let mut part = json!({
                "id": part_id,
                "messageID": message_id,
                "sessionID": session_id,
                "type": kind,
                "text": "",
            });
            if let Some(start) = start {
                part["time"] = json!({ "start": start });
            }
            self.push_part(out, session_id, part);
        }
    }

    fn push_part(&self, out: &mut Vec<Value>, session_id: &str, part: Value) {
        out.push(json!({
            "type": "message.part.updated",
            "properties": { "sessionID": session_id, "part": part },
        }));
    }

    fn push_delta(
        &self,
        out: &mut Vec<Value>,
        session_id: &str,
        message_id: &str,
        part_id: &str,
        delta: &str,
    ) {
        out.push(json!({
            "type": "message.part.delta",
            "properties": {
                "sessionID": session_id,
                "messageID": message_id,
                "partID": part_id,
                "field": "text",
                "delta": delta,
            },
        }));
    }

    fn push_tool_part(
        &mut self,
        out: &mut Vec<Value>,
        session_id: &str,
        message_id: &str,
        call_id: &str,
        name: &str,
        state: Value,
    ) {
        self.seen_parts.insert(call_id.to_owned());
        self.push_part(
            out,
            session_id,
            json!({
                "id": call_id,
                "messageID": message_id,
                "sessionID": session_id,
                "type": "tool",
                "tool": name,
                "callID": call_id,
                "state": state,
            }),
        );
    }
}

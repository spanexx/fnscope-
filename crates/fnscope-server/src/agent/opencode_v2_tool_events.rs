//! Tool-call event translation for the OpenCode v2 event normalizer.

use super::super::opencode_v2::{content_text, structured_error_message};
use super::*;

/// Translates v2 tool-call events; returns `None` when the event is not a tool event.
pub(super) fn normalize_tool_event(
    normalizer: &mut V2EventNormalizer,
    event_type: &str,
    data: &Value,
    session_id: &str,
) -> Option<Vec<Value>> {
    if !matches!(
        event_type,
        "session.tool.input.started"
            | "session.tool.input.ended"
            | "session.tool.called"
            | "session.tool.success"
            | "session.tool.failed"
    ) {
        return None;
    }
    let mut out = Vec::new();
    match event_type {
        "session.tool.input.started" => {
            let message_id = string_at(data, &["assistantMessageID"]);
            normalizer.ensure_message(&mut out, session_id, message_id, None);
            let call_id = string_at(data, &["id"]).to_owned();
            let name = string_at(data, &["name"]).to_owned();
            if !call_id.is_empty() {
                normalizer.tool_names.insert(call_id.clone(), name.clone());
                normalizer
                    .tool_inputs
                    .entry(call_id.clone())
                    .or_insert_with(|| json!({}));
                normalizer.push_tool_part(
                    &mut out,
                    session_id,
                    message_id,
                    &call_id,
                    &name,
                    json!({ "status": "pending", "input": {} }),
                );
            }
        }
        "session.tool.input.ended" => {
            let message_id = string_at(data, &["assistantMessageID"]);
            normalizer.ensure_message(&mut out, session_id, message_id, None);
            let call_id = string_at(data, &["id"]).to_owned();
            if !call_id.is_empty() {
                let input = data
                    .get("text")
                    .and_then(Value::as_str)
                    .and_then(|text| serde_json::from_str::<Value>(text).ok())
                    .filter(Value::is_object)
                    .unwrap_or_else(|| json!({}));
                normalizer
                    .tool_inputs
                    .insert(call_id.clone(), input.clone());
                let name = normalizer
                    .tool_names
                    .get(&call_id)
                    .cloned()
                    .unwrap_or_else(|| "tool".to_owned());
                normalizer.push_tool_part(
                    &mut out,
                    session_id,
                    message_id,
                    &call_id,
                    &name,
                    json!({ "status": "pending", "input": input }),
                );
            }
        }
        "session.tool.called" => {
            let message_id = string_at(data, &["assistantMessageID"]);
            normalizer.ensure_message(&mut out, session_id, message_id, None);
            let call_id = string_at(data, &["id"]).to_owned();
            if !call_id.is_empty() {
                let input = data
                    .get("input")
                    .filter(|value| value.is_object())
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                normalizer
                    .tool_inputs
                    .insert(call_id.clone(), input.clone());
                let name = normalizer
                    .tool_names
                    .get(&call_id)
                    .cloned()
                    .unwrap_or_else(|| "tool".to_owned());
                normalizer.push_tool_part(
                    &mut out,
                    session_id,
                    message_id,
                    &call_id,
                    &name,
                    json!({ "status": "running", "input": input }),
                );
            }
        }
        "session.tool.success" | "session.tool.failed" => {
            let message_id = string_at(data, &["assistantMessageID"]);
            normalizer.ensure_message(&mut out, session_id, message_id, None);
            let call_id = string_at(data, &["id"]).to_owned();
            if !call_id.is_empty() {
                let failed = event_type == "session.tool.failed";
                let input = normalizer
                    .tool_inputs
                    .get(&call_id)
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let name = normalizer
                    .tool_names
                    .get(&call_id)
                    .cloned()
                    .unwrap_or_else(|| "tool".to_owned());
                let mut state = json!({
                    "status": if failed { "error" } else { "completed" },
                    "input": input,
                    "output": content_text(data.get("content")),
                });
                if failed {
                    state["error"] = json!(structured_error_message(data.get("error")));
                }
                if let Some(metadata) = data.get("metadata").filter(|value| value.is_object()) {
                    state["metadata"] = metadata.clone();
                }
                normalizer.push_tool_part(&mut out, session_id, message_id, &call_id, &name, state);
            }
        }
        _ => {}
    }
    Some(out)
}

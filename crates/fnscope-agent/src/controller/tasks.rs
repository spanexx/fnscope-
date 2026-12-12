//! The agent task manager: parse `todo_write` and inject the live list.

use super::contract::TranscriptMessage;
use crate::events::TaskItem;
use serde_json::Value;

/// Parses and validates the 	odo_write payload.
pub(super) fn parse_tasks(args: &Value) -> Result<Vec<TaskItem>, String> {
    let Some(items) = args.get("tasks").and_then(Value::as_array) else {
        return Err("tasks must be an array".to_owned());
    };
    if items.len() > 20 {
        return Err("at most 20 tasks are allowed".to_owned());
    }
    let mut tasks = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let id = item.get("id").and_then(Value::as_str).unwrap_or("").trim();
        let title = item
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let status = item
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if id.is_empty() || title.is_empty() {
            return Err(format!("task {index} needs an id and a title"));
        }
        if !matches!(status, "pending" | "in_progress" | "completed") {
            return Err(format!(
                "task {id} status must be pending, in_progress or completed"
            ));
        }
        tasks.push(TaskItem {
            id: id.to_owned(),
            title: title.chars().take(160).collect(),
            status: status.to_owned(),
        });
    }
    Ok(tasks)
}

/// Adds the live task list to the model tail without persisting a duplicate.
/// Adds the live task list to the model tail without persisting a duplicate.
pub(super) fn with_tasks(
    transcript: &[TranscriptMessage],
    tasks: &[TaskItem],
) -> Vec<TranscriptMessage> {
    let mut out = transcript.to_vec();
    if tasks.is_empty() {
        return out;
    }
    let mut text = String::from("Active tasks:");
    for task in tasks {
        let mark = match task.status.as_str() {
            "completed" => "[x]",
            "in_progress" => "[~]",
            _ => "[ ]",
        };
        text.push_str(&format!("\n- {mark} {} ({})", task.title, task.id));
    }
    out.push(TranscriptMessage::system(text));
    out
}

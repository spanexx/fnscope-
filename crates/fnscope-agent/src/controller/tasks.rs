//! The agent task manager: parse `todo_write` and inject the live list.

use super::contract::TranscriptMessage;
use crate::events::TaskItem;
use serde_json::Value;

/// Parses and validates the 	odo_write payload.
pub(crate) fn parse_tasks(args: &Value) -> Result<Vec<TaskItem>, String> {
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
        let optional = |key: &str| {
            item.get(key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
        };
        tasks.push(TaskItem {
            id: id.to_owned(),
            title: title.chars().take(160).collect(),
            status: status.to_owned(),
            plan_id: optional("planId"),
            patch_id: optional("patchId"),
            goal_ref: optional("goalRef"),
        });
    }
    Ok(tasks)
}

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
        let mut link = String::new();
        if let Some(plan_id) = task.plan_id.as_deref() {
            link.push_str(&format!(" plan={plan_id}"));
        }
        if let Some(patch_id) = task.patch_id.as_deref() {
            link.push_str(&format!(" patch={patch_id}"));
        }
        if let Some(goal_ref) = task.goal_ref.as_deref() {
            link.push_str(&format!(" goal=\"{goal_ref}\""));
        }
        text.push_str(&format!("\n- {mark} {} ({}){link}", task.title, task.id));
    }
    out.push(TranscriptMessage::system(text));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_tasks_round_trips_plan_patch_and_goal_links() {
        let args = json!({ "tasks": [{
            "id": "t1",
            "title": "Implement patch",
            "status": "in_progress",
            "planId": "plan_1",
            "patchId": "p1",
            "goalRef": "Build API"
        }]});
        let tasks = parse_tasks(&args).expect("parse tasks");
        assert_eq!(tasks[0].plan_id.as_deref(), Some("plan_1"));
        assert_eq!(tasks[0].patch_id.as_deref(), Some("p1"));
        assert_eq!(tasks[0].goal_ref.as_deref(), Some("Build API"));
        let restored: Vec<TaskItem> =
            serde_json::from_value(serde_json::to_value(&tasks).expect("serialize"))
                .expect("deserialize");
        assert_eq!(restored, tasks);
    }
}

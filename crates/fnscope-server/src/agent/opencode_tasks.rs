//! OpenCode todo conversion to fnscope task rows with plan/patch links.

use fnscope_agent::TaskItem;
use serde_json::Value;

/// Converts OpenCode todo items to fnscope task rows.
pub(super) fn todos_to_tasks(todos: &[Value]) -> Vec<TaskItem> {
    todos
        .iter()
        .enumerate()
        .filter_map(|(index, todo)| {
            let title = todo
                .get("content")
                .or_else(|| todo.get("title"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|title| !title.is_empty())?
                .to_owned();
            let status = match todo.get("status").and_then(Value::as_str) {
                Some("completed") => "completed",
                Some("in_progress") => "in_progress",
                _ => "pending",
            }
            .to_owned();
            Some(TaskItem::new(format!("todo-{}", index + 1), title, status))
        })
        .collect()
}

/// Reads the fnscope task list returned by a `todo_write` observation.
pub(super) fn tasks_from_tool_output(parsed: Option<&Value>) -> Option<Vec<TaskItem>> {
    let tasks = parsed?.get("data")?.get("tasks")?.as_array()?;
    let mapped: Vec<TaskItem> = tasks
        .iter()
        .filter_map(|task| {
            let id = task.get("id")?.as_str()?.trim().to_owned();
            let title = task.get("title")?.as_str()?.trim().to_owned();
            if id.is_empty() || title.is_empty() {
                return None;
            }
            let status = match task.get("status").and_then(Value::as_str) {
                Some("completed") => "completed",
                Some("in_progress") => "in_progress",
                _ => "pending",
            }
            .to_owned();
            let optional = |key: &str| {
                task.get(key)
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(str::to_owned)
            };
            Some(TaskItem {
                plan_id: optional("planId"),
                patch_id: optional("patchId"),
                goal_ref: optional("goalRef"),
                ..TaskItem::new(id, title, status)
            })
        })
        .collect();
    Some(mapped)
}

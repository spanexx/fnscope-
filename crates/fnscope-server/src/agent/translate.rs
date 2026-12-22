//! Harness-agnostic translation from engine payloads to fnscope agent events.
//!
//! Every harness reports tools, todos and token counts in its own shape. These
//! helpers produce the same thought summaries, task rows, observation text and
//! usage the built-in controller emits, so the UI never branches on which loop
//! produced a row. Naming tables that know an engine's prefixes stay with the
//! engine; callers pass the resolved canonical tool name in.

use crate::assistant::AssistantUsage;
use fnscope_agent::TaskItem;
use serde_json::Value;

/// Builds a short one-line thought summary from raw reasoning markdown.
pub(crate) fn summarize_thought(text: &str) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .map(|line| {
            line.trim_matches(|character: char| {
                character.is_whitespace() || matches!(character, '#' | '*' | '-' | '>' | '`')
            })
        })
        .find(|line| !line.is_empty())
        .unwrap_or("Thinking");
    let collapsed = line.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= 160 {
        collapsed
    } else {
        let mut out: String = collapsed.chars().take(159).collect();
        out.push('…');
        out
    }
}

/// Human-friendly tool action label for the live row.
///
/// `canonical` is resolved by the harness because only its naming table knows
/// the engine's prefixes; the wording itself is shared.
pub(crate) fn tool_action_label(tool: &str, canonical: &str, input: &Value) -> String {
    if matches!(tool, "bash" | "shell") {
        let command = input
            .get("command")
            .and_then(Value::as_str)
            .unwrap_or("")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if !command.is_empty() {
            let clipped = if command.chars().count() <= 120 {
                command
            } else {
                format!("{}…", command.chars().take(119).collect::<String>())
            };
            return format!("Shell  {clipped}");
        }
    }
    if canonical == "todo_write" {
        return "Tasks  update".to_owned();
    }
    let call = fnscope_agent::ToolCall {
        id: String::new(),
        name: canonical.to_owned(),
        args: input.clone(),
    };
    fnscope_agent::controller::describe_action(&call)
}

/// Converts engine todo items to fnscope task rows.
pub(crate) fn todos_to_tasks(todos: &[Value]) -> Vec<TaskItem> {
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
            Some(TaskItem {
                id: format!("todo-{}", index + 1),
                title,
                status,
            })
        })
        .collect()
}

/// Reads the fnscope task list returned by a `todo_write` observation.
pub(crate) fn tasks_from_tool_output(parsed: Option<&Value>) -> Option<Vec<TaskItem>> {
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
            Some(TaskItem { id, title, status })
        })
        .collect();
    Some(mapped)
}

/// Summarizes a tool result for the scope's observation row.
pub(crate) fn tool_summary(canonical: &str, state: &Value, parsed: Option<&Value>) -> String {
    if let Some(summary) = parsed
        .and_then(|value| value.get("summary"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|summary| !summary.is_empty())
    {
        return summary.to_owned();
    }
    if let Some(title) = state
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|title| !title.is_empty())
    {
        return title.to_owned();
    }
    let preview = state
        .get("output")
        .and_then(Value::as_str)
        .and_then(|output| output.lines().map(str::trim).find(|line| !line.is_empty()))
        .filter(|line| !line.is_empty());
    match preview {
        Some(line) if line.chars().count() <= 120 => line.to_owned(),
        Some(line) => format!("{}…", line.chars().take(119).collect::<String>()),
        None => format!("{canonical} completed"),
    }
}

/// Structured output the UI can render: the tool's data payload, else its text.
pub(crate) fn observation_output(parsed: Option<&Value>, state: &Value) -> Option<String> {
    if let Some(parsed) = parsed {
        if let Some(data) = parsed.get("data").filter(|data| !data.is_null()) {
            return Some(data.to_string());
        }
        let text = parsed
            .get("content")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter(|item| item.get("type").and_then(Value::as_str) == Some("text"))
                    .filter_map(|item| item.get("text").and_then(Value::as_str))
                    .filter(|text| !text.trim().is_empty())
                    .collect::<Vec<_>>()
                    .join("\n\n")
            })
            .unwrap_or_default();
        if !text.trim().is_empty() {
            return Some(text);
        }
        return None;
    }
    state
        .get("output")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .filter(|output| !output.trim().is_empty())
}

/// Extracts a readable failure message from a tool error payload.
pub(crate) fn tool_error_text(canonical: &str, state: &Value) -> String {
    let raw = match state.get("error") {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    };
    if let Ok(parsed) = serde_json::from_str::<Value>(&raw) {
        if let Some(message) = parsed
            .pointer("/error/message")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|message| !message.is_empty())
        {
            return message.to_owned();
        }
        if let Some(summary) = parsed
            .get("summary")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|summary| !summary.is_empty())
        {
            return summary.to_owned();
        }
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        format!("{canonical} failed")
    } else if trimmed.chars().count() <= 600 {
        trimmed.to_owned()
    } else {
        format!("{}…", trimmed.chars().take(599).collect::<String>())
    }
}

/// Paths a mutating tool touched, for the UI's refresh event.
pub(crate) fn invalidated_paths(input: &Value, data: &Value) -> Vec<String> {
    let mut paths = Vec::new();
    if let Some(path) = data.get("path").and_then(Value::as_str) {
        paths.push(path.to_owned());
    }
    if let Some(files) = data.get("files").and_then(Value::as_array) {
        paths.extend(files.iter().filter_map(Value::as_str).map(str::to_owned));
    }
    if paths.is_empty() {
        if let Some(path) = input.get("path").and_then(Value::as_str) {
            paths.push(path.to_owned());
        }
    }
    paths
}

/// Maps an engine `tokens` object; cache reads are reported separately.
pub(crate) fn tokens_usage(tokens: Option<&Value>) -> Option<AssistantUsage> {
    let tokens = tokens?;
    let number = |key: &str| tokens.get(key).and_then(Value::as_u64).unwrap_or(0);
    let input = number("input");
    let output = number("output");
    let reasoning = number("reasoning");
    let cached = tokens
        .pointer("/cache/read")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let total = tokens
        .get("total")
        .and_then(Value::as_u64)
        .unwrap_or(input + output + reasoning);
    Some(AssistantUsage {
        input_tokens: input,
        output_tokens: output,
        reasoning_tokens: reasoning,
        cached_tokens: cached,
        total_tokens: total,
    })
}

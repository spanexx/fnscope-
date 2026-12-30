//! Model-facing wait and structured-question tools for the orchestrator kernel.

use std::sync::Arc;

use fnscope_agent::{Tool, ToolCall, ToolResult, ToolSpec};
use fnscope_store::Store;
use serde_json::{json, Value};

/// Context binding one tool registry to its durable session/turn.
#[derive(Clone)]
pub struct OrchestratorTools {
    pub store: Arc<Store>,
    pub project_scope_id: String,
    pub session_id: String,
    pub turn_id: Option<String>,
    pub scope_id: String,
    pub subagent: Option<Arc<crate::agent::subagents::SubagentRuntime>>,
}

fn text_arg(call: &ToolCall, key: &str) -> Option<String> {
    call.args
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}
pub fn register(registry: &mut fnscope_agent::ToolRegistry, ctx: OrchestratorTools) {
    for name in ["wait.for", "wait.list", "wait.cancel", "question.ask"] {
        registry.register(Box::new(OrchestratorTool {
            name,
            ctx: ctx.clone(),
        }));
    }
}

struct OrchestratorTool {
    name: &'static str,
    ctx: OrchestratorTools,
}

impl Tool for OrchestratorTool {
    fn spec(&self) -> ToolSpec {
        match self.name {
            "wait.for" => ToolSpec {
                name: self.name.to_owned(),
                description: "Register a persistent wait that releases this turn and wakes the \
                    same session when it fires. Kinds: timer (seconds/milliseconds/at), file \
                    (path), command (command + optional cwd), event (event name). Call it, then \
                    finish the turn with a short note that you are waiting."
                    .to_owned(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "kind": { "type": "string", "enum": ["timer", "file", "command", "event"] },
                        "seconds": { "type": "number" },
                        "milliseconds": { "type": "number" },
                        "at": { "type": "string" },
                        "path": { "type": "string" },
                        "command": { "type": "string" },
                        "cwd": { "type": "string" },
                        "event": { "type": "string" },
                        "reason": { "type": "string" }
                    },
                    "required": ["kind"],
                    "additionalProperties": false
                }),
            },
            "wait.list" => ToolSpec::object(
                self.name,
                "List active waits registered by this session.",
                &[],
            ),
            "wait.cancel" => ToolSpec::object(
                self.name,
                "Cancel one active wait by waitId.",
                &[("waitId", "string", true)],
            ),
            _ => ToolSpec {
                name: self.name.to_owned(),
                description: "Ask the user a structured question with options and optional free \
                    text. The turn may finish; the UI resumes this session with the answer."
                    .to_owned(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "question": { "type": "string" },
                        "header": { "type": "string" },
                        "options": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "label": { "type": "string" },
                                    "description": { "type": "string" }
                                },
                                "required": ["label"],
                                "additionalProperties": false
                            }
                        },
                        "multiple": { "type": "boolean" }
                    },
                    "required": ["question"],
                    "additionalProperties": false
                }),
            },
        }
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        match self.name {
            "wait.for" => self.wait_for(call),
            "wait.list" => self.wait_list(),
            "wait.cancel" => self.wait_cancel(call),
            _ => self.ask(call),
        }
    }
}

impl OrchestratorTool {
    fn wait_for(&self, call: &ToolCall) -> ToolResult {
        let Some(kind) = text_arg(call, "kind") else {
            return ToolResult::failed("wait.for requires kind");
        };
        let predicate = match kind.as_str() {
            "timer" => {
                if call.args.get("seconds").is_none()
                    && call.args.get("milliseconds").is_none()
                    && text_arg(call, "at").is_none()
                {
                    return ToolResult::failed("timer wait requires seconds, milliseconds or at");
                }
                let due_at = call
                    .args
                    .get("seconds")
                    .and_then(Value::as_f64)
                    .map(|seconds| {
                        chrono::Utc::now()
                            + chrono::Duration::milliseconds((seconds * 1000.0) as i64)
                    })
                    .map(|stamp| stamp.to_rfc3339());
                (call.args.clone(), due_at)
            }
            "file" => {
                let Some(path) = text_arg(call, "path") else {
                    return ToolResult::failed("file wait requires path");
                };
                (json!({ "path": path }), None)
            }
            "command" => {
                let Some(command) = text_arg(call, "command") else {
                    return ToolResult::failed("command wait requires command");
                };
                let mut predicate = json!({ "command": command });
                if let Some(cwd) = text_arg(call, "cwd") {
                    predicate["cwd"] = Value::String(cwd);
                }
                (predicate, None)
            }
            "event" => {
                let Some(event) = text_arg(call, "event") else {
                    return ToolResult::failed("event wait requires event");
                };
                (json!({ "event": event }), None)
            }
            other => return ToolResult::failed(format!("unknown wait kind: {other}")),
        };
        let Some(turn_id) = self.ctx.turn_id.as_deref() else {
            return ToolResult::failed("wait.for requires an active durable turn");
        };
        match self.ctx.store.create_session_wait(
            &self.ctx.project_scope_id,
            &self.ctx.session_id,
            turn_id,
            &kind,
            &predicate.0,
            predicate.1.as_deref(),
        ) {
            Ok(wait) => {
                crate::agent::waits::notify_wait_created(&wait.id);
                ToolResult::done(
                    format!("Waiting ({kind}): {}", wait.id),
                    json!({
                        "waitId": wait.id,
                        "kind": wait.wait_kind,
                        "status": "waiting",
                        "dueAt": wait.due_at,
                        "predicate": predicate.0,
                        "instruction": "End the turn with a short note that you are waiting; the session wakes automatically when this fires."
                    }),
                )
            }
            Err(error) => ToolResult::failed(format!("could not persist wait: {error}")),
        }
    }

    fn wait_list(&self) -> ToolResult {
        let rows = match self.ctx.store.list_session_waits("waiting") {
            Ok(rows) => rows,
            Err(error) => return ToolResult::failed(format!("could not list waits: {error}")),
        };
        let waits: Vec<Value> = rows
            .into_iter()
            .filter(|row| row.assistant_session_id == self.ctx.session_id)
            .map(|row| {
                json!({
                    "waitId": row.id,
                    "kind": row.wait_kind,
                    "predicate": serde_json::from_str::<Value>(&row.predicate_json).unwrap_or(Value::Null),
                    "dueAt": row.due_at,
                    "turnId": row.turn_id,
                })
            })
            .collect();
        ToolResult::done(
            format!("{} waiting", waits.len()),
            json!({ "waits": waits }),
        )
    }

    fn wait_cancel(&self, call: &ToolCall) -> ToolResult {
        let Some(wait_id) = text_arg(call, "waitId") else {
            return ToolResult::failed("wait.cancel requires waitId");
        };
        let wait = match self.ctx.store.get_session_wait(&wait_id) {
            Ok(Some(wait)) if wait.assistant_session_id == self.ctx.session_id => wait,
            Ok(_) => return ToolResult::failed(format!("unknown wait: {wait_id}")),
            Err(error) => return ToolResult::failed(format!("could not read wait: {error}")),
        };
        match self
            .ctx
            .store
            .finish_session_wait(&wait.id, "cancelled", None)
        {
            Ok(true) => ToolResult::done(
                format!("Cancelled wait {}", wait.id),
                json!({ "waitId": wait.id, "status": "cancelled" }),
            ),
            Ok(false) => ToolResult::failed(format!("wait {} is no longer active", wait.id)),
            Err(error) => ToolResult::failed(format!("could not cancel wait: {error}")),
        }
    }

    fn ask(&self, call: &ToolCall) -> ToolResult {
        let Some(question) = text_arg(call, "question") else {
            return ToolResult::failed("question.ask requires question");
        };
        let options: Vec<Value> = call
            .args
            .get("options")
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .filter_map(|row| {
                        let label = row
                            .get("label")
                            .and_then(Value::as_str)
                            .or_else(|| row.as_str())
                            .map(str::trim)
                            .filter(|label| !label.is_empty())?;
                        let mut option = json!({ "label": label });
                        if let Some(description) = row
                            .get("description")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|value| !value.is_empty())
                        {
                            option["description"] = Value::String(description.to_owned());
                        }
                        Some(option)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let header = text_arg(call, "header").unwrap_or_else(|| "Question".to_owned());
        let multiple = call
            .args
            .get("multiple")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let payload = json!({
            "header": header,
            "question": question,
            "options": options,
            "multiple": multiple,
            "freeText": true,
        });
        let Some(turn_id) = self.ctx.turn_id.as_deref() else {
            return ToolResult::failed("question.ask requires an active durable turn");
        };
        let record = match self.ctx.store.create_ask_user_question(
            &self.ctx.project_scope_id,
            &self.ctx.session_id,
            turn_id,
            &payload,
        ) {
            Ok(record) => record,
            Err(error) => {
                return ToolResult::failed(format!("could not persist question: {error}"))
            }
        };
        let event_payload = json!({
            "questionId": record.id,
            "turnId": turn_id,
            "question": payload,
        });
        if let Ok(stored) = self.ctx.store.append_agent_event(
            &self.ctx.session_id,
            &self.ctx.scope_id,
            "QuestionAsked",
            None,
            &event_payload.to_string(),
        ) {
            crate::agent::stream::publish(&self.ctx.session_id, &stored);
        }
        ToolResult::done(
            format!("Asked user: {question}"),
            json!({
                "questionId": record.id,
                "status": "pending",
                "question": payload,
                "instruction": "Wait for the user's answer; end the turn with a short note."
            }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn fixture() -> (std::path::PathBuf, OrchestratorTools, String) {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("fnscope-orch-tools-{stamp}"));
        std::fs::create_dir_all(&root).expect("temp root");
        let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
        let project = root.to_string_lossy().to_string();
        let turn = store
            .create_turn(&project, "main", None, "human", "running")
            .expect("turn");
        let ctx = OrchestratorTools {
            store,
            project_scope_id: project,
            session_id: "as_test_session".to_owned(),
            turn_id: Some(turn.id.clone()),
            scope_id: "s1".to_owned(),
            subagent: None,
        };
        (root, ctx, turn.id)
    }

    fn call(name: &str, args: Value) -> ToolCall {
        ToolCall {
            id: format!("call-{name}"),
            name: name.to_owned(),
            args,
        }
    }

    #[test]
    fn wait_tool_persists_lists_and_cancels_a_predicate() {
        let (root, ctx, turn_id) = fixture();
        let tool = OrchestratorTool {
            name: "wait.for",
            ctx: ctx.clone(),
        };
        let result = tool.execute(&call(
            "wait.for",
            json!({ "kind": "timer", "seconds": 2, "reason": "watch deploy" }),
        ));
        assert!(result.ok, "{}", result.summary);
        let wait_id = result.data["waitId"].as_str().expect("wait id").to_owned();
        let stored = ctx
            .store
            .get_session_wait(&wait_id)
            .expect("get wait")
            .expect("wait row");
        assert_eq!(stored.wait_kind, "timer");
        assert_eq!(stored.turn_id, turn_id);
        assert_eq!(stored.status, "waiting");

        let listed = OrchestratorTool {
            name: "wait.list",
            ctx: ctx.clone(),
        }
        .execute(&call("wait.list", json!({})));
        assert!(listed.ok);
        assert_eq!(listed.data["waits"].as_array().map(Vec::len), Some(1));
        let cancelled = OrchestratorTool {
            name: "wait.cancel",
            ctx: ctx.clone(),
        }
        .execute(&call("wait.cancel", json!({ "waitId": wait_id })));
        assert!(cancelled.ok);
        assert_eq!(
            ctx.store
                .get_session_wait(&wait_id)
                .expect("get")
                .expect("row")
                .status,
            "cancelled"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn question_tool_persists_options_and_accepts_one_answer() {
        let (root, ctx, turn_id) = fixture();
        let tool = OrchestratorTool {
            name: "question.ask",
            ctx: ctx.clone(),
        };
        let result = tool.execute(&call(
            "question.ask",
            json!({
                "header": "Pick scope",
                "question": "Which slice should run first?",
                "options": [{"label": "UI"}, {"label": "Server", "description": "backend"}]
            }),
        ));
        assert!(result.ok, "{}", result.summary);
        let question_id = result.data["questionId"]
            .as_str()
            .expect("question id")
            .to_owned();
        let record = ctx
            .store
            .get_ask_user_question(&question_id)
            .expect("get question")
            .expect("question row");
        assert_eq!(record.turn_id, turn_id);
        assert_eq!(record.status, "pending");
        assert!(record
            .question_json
            .contains("Which slice should run first?"));
        assert!(ctx
            .store
            .answer_ask_user_question(&question_id, "UI", Some("UI"))
            .expect("answer"));
        assert!(!ctx
            .store
            .answer_ask_user_question(&question_id, "Server", None)
            .expect("second answer refused"));
        let _ = std::fs::remove_dir_all(root);
    }
}

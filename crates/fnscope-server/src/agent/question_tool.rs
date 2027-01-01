//! OpenCode-parity `question.ask` schema, validation and durable persistence.

use fnscope_agent::{ToolCall, ToolResult, ToolSpec};
use serde_json::{json, Value};

use super::orchestrator_tools::OrchestratorTools;
use super::question_payload::{normalize_ask_payload, questions_from_payload};

/// Tool schema matching OpenCode's `question` tool: one `questions` array.
pub(super) fn spec(name: &str) -> ToolSpec {
    ToolSpec {
        name: name.to_owned(),
        description: "Use this tool when you need to ask the user questions during execution. \
            This allows you to: gather user preferences or requirements, clarify ambiguous \
            instructions, get decisions on implementation choices as you work, and offer \
            choices about what direction to take. Batch every related question into one \
            `questions` call. A \"Type your own answer\" option is added automatically; don't \
            include a separate option for free form answers. Set `multiple: true` to allow \
            selecting more than one option. If you recommend a specific option, make that the \
            first option and add \"(Recommended)\" at the end of its label. The turn may \
            finish; the UI resumes this session with the answers."
            .to_owned(),
        parameters: json!({
            "type": "object",
            "properties": {
                "questions": {
                    "type": "array",
                    "minItems": 1,
                    "description": "Questions to ask",
                    "items": {
                        "type": "object",
                        "properties": {
                            "question": {
                                "type": "string",
                                "description": "Complete question"
                            },
                            "header": {
                                "type": "string",
                                "description": "Very short label (max 30 chars)"
                            },
                            "options": {
                                "type": "array",
                                "description": "Available choices",
                                "items": {
                                    "type": "object",
                                    "properties": {
                                        "label": {
                                            "type": "string",
                                            "description": "Display text (1-5 words, concise)"
                                        },
                                        "description": {
                                            "type": "string",
                                            "description": "Explanation of choice"
                                        }
                                    },
                                    "required": ["label", "description"],
                                    "additionalProperties": false
                                }
                            },
                            "multiple": {
                                "type": "boolean",
                                "description": "Allow selecting multiple choices"
                            },
                            "custom": {
                                "type": "boolean",
                                "description": "Allow typing a custom answer (default: true)"
                            }
                        },
                        "required": ["question", "header", "options"],
                        "additionalProperties": false
                    }
                }
            },
            "required": ["questions"],
            "additionalProperties": false
        }),
    }
}

/// Persists one grouped question request for the active durable turn.
pub(super) fn execute(ctx: &OrchestratorTools, call: &ToolCall) -> ToolResult {
    let payload = match normalize_ask_payload(&call.args) {
        Ok(payload) => payload,
        Err(message) => return ToolResult::failed(message),
    };
    let questions = questions_from_payload(&payload);
    let Some(first) = questions.first() else {
        return ToolResult::failed("question.ask requires at least one question");
    };
    let Some(turn_id) = ctx.turn_id.as_deref() else {
        return ToolResult::failed("question.ask requires an active durable turn");
    };
    let record = match ctx.store.create_ask_user_question(
        &ctx.project_scope_id,
        &ctx.session_id,
        turn_id,
        &payload,
    ) {
        Ok(record) => record,
        Err(error) => return ToolResult::failed(format!("could not persist question: {error}")),
    };
    let legacy_view = json!({
        "header": first.header,
        "question": first.question,
        "options": first.options,
        "multiple": first.multiple,
        "freeText": first.custom,
    });
    let event_payload = json!({
        "questionId": record.id,
        "turnId": turn_id,
        "questions": questions,
        "question": legacy_view,
    });
    if let Ok(stored) = ctx.store.append_agent_event(
        &ctx.session_id,
        &ctx.scope_id,
        "QuestionAsked",
        None,
        &event_payload.to_string(),
    ) {
        crate::agent::stream::publish(&ctx.session_id, &stored);
    }
    let count = questions.len();
    let summary = if count == 1 {
        format!("Asked user: {}", first.question)
    } else {
        format!("Asked user {count} questions")
    };
    ToolResult::done(
        summary,
        json!({
            "questionId": record.id,
            "sessionId": record.assistant_session_id,
            "ownerKey": record.owner_key,
            "status": "pending",
            "questions": questions,
            "question": legacy_view,
            "instruction": "Wait for the user's answer; end the turn with a short note."
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use fnscope_store::Store;
    use std::sync::Arc;

    fn fixture() -> (std::path::PathBuf, OrchestratorTools, String) {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("fnscope-question-tool-{stamp}"));
        std::fs::create_dir_all(&root).expect("temp root");
        let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
        let project = root.to_string_lossy().to_string();
        let turn = store
            .create_turn(&project, "main", None, "human", "running")
            .expect("turn");
        let ctx = OrchestratorTools {
            store,
            project_scope_id: project,
            session_id: "as_question_tool".to_owned(),
            turn_id: Some(turn.id.clone()),
            scope_id: "s1".to_owned(),
            subagent: None,
        };
        (root, ctx, turn.id)
    }

    fn call(args: Value) -> ToolCall {
        ToolCall {
            id: "call-question".to_owned(),
            name: "question.ask".to_owned(),
            args,
        }
    }

    #[test]
    fn question_tool_schema_matches_opencode_questions_array() {
        let spec = spec("question.ask");
        assert_eq!(spec.parameters["required"], json!(["questions"]));
        assert_eq!(spec.parameters["properties"]["questions"]["type"], "array");
        assert_eq!(spec.parameters["properties"]["questions"]["minItems"], 1);
        let item = &spec.parameters["properties"]["questions"]["items"];
        assert_eq!(item["required"], json!(["question", "header", "options"]));
        assert_eq!(
            item["properties"]["options"]["items"]["required"],
            json!(["label", "description"])
        );
        assert!(spec.description.contains("Type your own answer"));
    }

    #[test]
    fn question_tool_persists_one_grouped_request_for_many_questions() {
        let (root, ctx, turn_id) = fixture();
        let result = execute(
            &ctx,
            &call(json!({
                "questions": [
                    {
                        "header": "HTTP LAYER DELIVERABLE",
                        "question": "Ship the HTTP layer?",
                        "options": [
                            {"label": "Yes", "description": "Deliver it"},
                            {"label": "No", "description": "Skip it"}
                        ]
                    },
                    {
                        "header": "STARTUP SEED",
                        "question": "Seed startup data?",
                        "options": [{"label": "Yes", "description": "Insert seed rows"}],
                        "multiple": true
                    }
                ]
            })),
        );
        assert!(result.ok, "{}", result.summary);
        let question_id = result.data["questionId"].as_str().expect("id").to_owned();
        let stored = ctx
            .store
            .get_ask_user_question(&question_id)
            .expect("get")
            .expect("row");
        assert_eq!(stored.turn_id, turn_id);
        assert_eq!(stored.status, "pending");
        let payload: Value = serde_json::from_str(&stored.question_json).expect("payload");
        let questions = questions_from_payload(&payload);
        assert_eq!(questions.len(), 2);
        assert_eq!(questions[0].header, "HTTP LAYER DELIVERABLE");
        assert_eq!(questions[1].multiple, true);
        assert!(result.data["questions"].as_array().map(Vec::len) == Some(2));
        assert_eq!(result.data["status"], "pending");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn question_tool_supersedes_older_pending_request_and_refuses_empty() {
        let (root, ctx, _) = fixture();
        let first = execute(
            &ctx,
            &call(json!({
                "header": "First",
                "question": "Old single question?",
                "options": [{"label": "A", "description": ""}]
            })),
        );
        assert!(first.ok, "{}", first.summary);
        let first_id = first.data["questionId"].as_str().expect("id").to_owned();
        let second = execute(
            &ctx,
            &call(json!({
                "questions": [{
                    "header": "Second",
                    "question": "New grouped question?",
                    "options": []
                }]
            })),
        );
        assert!(second.ok, "{}", second.summary);
        assert_eq!(
            ctx.store
                .get_ask_user_question(&first_id)
                .expect("get")
                .expect("row")
                .status,
            "superseded"
        );
        let invalid = execute(&ctx, &call(json!({"questions": []})));
        assert!(!invalid.ok);
        assert!(invalid.summary.contains("at least one question"));
        let _ = std::fs::remove_dir_all(root);
    }
}

//! Advertised execution-strategy tool schemas.

use super::catalog::{def, object};
use fnscope_agent::ToolSpec;
use serde_json::json;

/// Built-in and custom strategy tools appended to the catalog.
pub(super) fn specs() -> Vec<ToolSpec> {
    vec![
        def(
            "strategy.list",
            "List built-in, project manifest and legacy strategies with the active one, manifest status and archived skills.",
            object(json!({}), &[]),
        ),
        def(
            "strategy.get",
            "Read one implementation strategy by id with its routes, supporting skills, instructions, workflow and manifest status.",
            object(
                json!({
                    "strategyId": { "type": "string" }
                }),
                &["strategyId"],
            ),
        ),
        def(
            "strategy.select",
            "Select the project's active implementation strategy (builtin id, strategy manifest id or legacy JSON id).",
            object(
                json!({
                    "strategyId": { "type": "string" }
                }),
                &["strategyId"],
            ),
        ),
        def(
            "change.list",
            "List Change Blueprints with status counts; optional status filter preview, applied, promoted, rejected, stale, all.",
            object(json!({ "status": { "type": "string" } }), &[]),
        ),
        def(
            "change.get",
            "Read one Change Blueprint with its targeted patches and links.",
            object(json!({ "changeId": { "type": "string" } }), &["changeId"]),
        ),
        def(
            "change.preview",
            "Create a guarded Change Blueprint preview for targeted hunks; never writes files. Link strategyId, planId, patchId and annotationIds.",
            object(
                json!({
                    "title": { "type": "string" },
                    "summary": { "type": "string" },
                    "planId": { "type": "string" },
                    "patchId": { "type": "string" },
                    "strategyId": { "type": "string" },
                    "annotationIds": { "type": "array", "items": { "type": "string" } },
                    "patches": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "id": { "type": "string" },
                                "filePath": { "type": "string" },
                                "baseHash": { "type": "string" },
                                "startLine": { "type": "number" },
                                "endLine": { "type": "number" },
                                "oldText": { "type": "string" },
                                "replacement": { "type": "string" },
                                "status": { "type": "string" }
                            },
                            "required": ["filePath", "oldText", "replacement"],
                            "additionalProperties": false
                        }
                    }
                }),
                &["title", "patches"],
            ),
        ),
    ]
}

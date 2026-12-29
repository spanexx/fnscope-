//! Advertised plan tool schemas (extracted to keep the catalog under the line cap).

use super::catalog::{def, object};
use fnscope_agent::ToolSpec;
use serde_json::json;

/// `plan.upsert` schema including quoted `goalRefs`.
pub(super) fn plan_upsert_spec() -> ToolSpec {
    def(

        "plan.upsert",
        "Create or replace a goal-driven plan. Patches are ordered; goalRefs quote active goal areas; schemaIds and draftIds must exist in the project blueprint; dependsOn lists earlier patch ids.",
        object(
            json!({
                "id": { "type": "string" },
                "goalId": { "type": "string" },
                "skillId": { "type": "string" },
                "title": { "type": "string" },
                "summary": { "type": "string" },
                "goalRevision": { "type": "integer" },
                "patches": {
                    "type": "array",
                    "items": object(
                        json!({
                            "id": { "type": "string" },
                            "title": { "type": "string" },
                            "summary": { "type": "string" },
                            "status": { "type": "string", "enum": ["planned", "in_progress", "done"] },
                            "schemaIds": { "type": "array", "items": { "type": "string" } },
                            "draftIds": { "type": "array", "items": { "type": "string" } },
                            "dependsOn": { "type": "array", "items": { "type": "string" } },
                            "goalRefs": {
                                "type": "array",
                                "items": {
                                    "anyOf": [
                                        { "type": "string" },
                                        {
                                            "type": "object",
                                            "properties": {
                                                "quote": { "type": "string" },
                                                "areaId": { "type": "string" }
                                            },
                                            "required": ["quote"],
                                            "additionalProperties": false
                                        }
                                    ]
                                }
                            }
                        }),
                        &["title"],
                    )
                }
            }),
            &["title", "patches"],
        ),
    )
}

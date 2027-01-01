//! Advertised JSON schemas for goal, skill, plan, annotation and strategy tools.

use fnscope_agent::ToolSpec;
use serde_json::json;

/// Builds one tool spec from the canonical catalog name.
pub(crate) fn spec(name: &str) -> ToolSpec {
    let description = match name {
        "goal.list" => "List every project goal and the active goal/skill pointers.",
        "goal.get" => "Read one goal (default: the active goal) with revisions and plans.",
        "goal.proposeEdit" => {
            "Propose an edit to the user-owned goal. This only records a proposed revision; the user must approve it."
        }
        "skill.list" => {
            "List the builtin and custom planning skills and the active skill."
        }
        "skill.get" => {
            "Read one planning skill (default: the active skill) with its instructions."
        }
        "plan.list" => "List saved plans, optionally filtered by goalId.",
        "plan.get" => "Read one plan with its ordered patches.",
        "plan.upsert" => {
            "Create or replace a goal-driven plan. skillId must be an active route or supporting skill of the active strategy (default: the new_feature route skill; see strategy.get). Patches are ordered; schemaIds and draftIds must exist in the project blueprint; dependsOn lists earlier patch ids. A patch with status \"done\" must attach stored schemaIds (sch_...) and/or draftIds (dfn_...) when the Blueprint has records: call blueprint.listSchemas / blueprint.listDrafts, and for code-first work call workspace.scanProject and backfill the scanned ids before marking done. planned and in_progress patches may omit links."
        }
        "plan.delete" => "Delete one saved plan.",
        "annotation.list" => {
            "List project annotations with exact counts; optional status filter open, stale, in_progress, resolved, dismissed, active or all."
        }
        "annotation.get" => "Read one annotation with its replies and planned proposals.",
        "annotation.reply" => {
            "Add a planned proposal reply to an active annotation. Agents can never resolve, dismiss or edit annotations."
        }
        "annotation.note" => {
            "Create a new open annotation note authored by the assistant for follow-up work."
        }
        "annotation.setStatus" => {
            "Set one of your own agent-authored annotation notes to open or in_progress. Agents cannot change user annotations or resolve/dismiss notes."
        }
        "annotation.markInProgress" => {
            "Mark an agent-authored annotation note you own as in_progress. Agents may only move their own notes between open and in_progress."
        }
        "strategy.list" => {
            "List built-in, project manifest and legacy strategies with the active one, manifest status and archived skills. Routes, required docs and supporting skills are included."
        }
        "strategy.get" => {
            "Read one implementation strategy by id with its routes, supporting skills, instructions, workflow and manifest status."
        }
        "strategy.select" => {
            "Select the project's active implementation strategy (builtin id, strategy manifest id or legacy JSON id)."
        }
        _ => "Goal workspace tool.",
    };
    let parameters = match name {
        "goal.proposeEdit" => json!({
            "type": "object",
            "properties": {
                "goalId": { "type": "string" },
                "title": { "type": "string" },
                "intent": { "type": "string" },
                "constraints": {
                    "anyOf": [
                        { "type": "array", "items": { "type": "string" } },
                        { "type": "string" }
                    ]
                },
                "note": { "type": "string" }
            },
            "additionalProperties": false
        }),
        "goal.get" | "plan.list" => json!({
            "type": "object",
            "properties": { "goalId": { "type": "string" } },
            "additionalProperties": false
        }),
        "skill.get" => json!({
            "type": "object",
            "properties": { "skillId": { "type": "string" } },
            "additionalProperties": false
        }),
        "plan.get" | "plan.delete" => json!({
            "type": "object",
            "properties": { "planId": { "type": "string" } },
            "required": ["planId"],
            "additionalProperties": false
        }),
        "plan.upsert" => json!({
            "type": "object",
            "properties": {
                "id": { "type": "string" },
                "goalId": { "type": "string" },
                "skillId": { "type": "string" },
                "title": { "type": "string" },
                "summary": { "type": "string" },
                "goalRevision": { "type": "integer" },
                "patches": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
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
                        },
                        "required": ["title"],
                        "additionalProperties": false
                    }
                }
            },
            "required": ["title", "patches"],
            "additionalProperties": false
        }),
        "annotation.list" => json!({
            "type": "object",
            "properties": {
                "status": { "type": "string", "enum": ["open", "stale", "resolved", "dismissed", "active", "all"] }
            },
            "additionalProperties": false
        }),
        "annotation.get" => json!({
            "type": "object",
            "properties": { "annotationId": { "type": "string" } },
            "required": ["annotationId"],
            "additionalProperties": false
        }),
        "annotation.reply" => json!({
            "type": "object",
            "properties": {
                "annotationId": { "type": "string" },
                "body": { "type": "string" },
                "changeId": { "type": "string" }
            },
            "required": ["annotationId", "body"],
            "additionalProperties": false
        }),
        "annotation.note" => json!({
            "type": "object",
            "properties": {
                "targetKind": { "type": "string", "enum": ["schema", "draft", "function", "type", "project"] },
                "targetId": { "type": "string" },
                "targetName": { "type": "string" },
                "title": { "type": "string" },
                "body": { "type": "string" },
                "planId": { "type": "string" },
                "patchId": { "type": "string" },
                "anchor": {
                    "type": "object",
                    "properties": {
                        "afterStep": { "type": "string" },
                        "field": { "type": "string" },
                        "lineRange": {
                            "type": "object",
                            "properties": {
                                "start": { "type": "integer", "minimum": 1 },
                                "end": { "type": "integer", "minimum": 1 }
                            },
                            "required": ["start", "end"],
                            "additionalProperties": false
                        }
                    },
                    "additionalProperties": false
                }
            },
            "required": ["targetKind", "targetId", "title", "body"],
            "additionalProperties": false
        }),
        "annotation.setStatus" => json!({
            "type": "object",
            "properties": {
                "annotationId": { "type": "string" },
                "status": { "type": "string", "enum": ["open", "in_progress"] }
            },
            "required": ["annotationId", "status"],
            "additionalProperties": false
        }),
        "annotation.markInProgress" => json!({
            "type": "object",
            "properties": { "annotationId": { "type": "string" } },
            "required": ["annotationId"],
            "additionalProperties": false
        }),
        "strategy.list" => json!({
            "type": "object",
            "properties": {},
            "additionalProperties": false
        }),
        "strategy.get" | "strategy.select" => json!({
            "type": "object",
            "properties": { "strategyId": { "type": "string" } },
            "required": ["strategyId"],
            "additionalProperties": false
        }),
        _ => json!({
            "type": "object",
            "properties": {},
            "additionalProperties": false
        }),
    };
    ToolSpec {
        name: name.to_owned(),
        description: description.to_owned(),
        parameters,
    }
}

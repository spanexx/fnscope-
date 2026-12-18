//! Native goal, skill and plan tools shared by every agent engine.
//!
//! Agent code can read the user-owned goal, propose edits that wait for user
//! approval, inspect detachable skills and store ordered per-patch plans.
//! It can never approve a proposal or mutate the goal directly.

use fnscope_agent::{Tool, ToolCall, ToolResult, ToolSpec};
use fnscope_model::{PlanRecord, DEFAULT_SKILL_ID};
use fnscope_store::Store;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

/// One goal/skill/plan tool; `name` is the canonical catalog name.
pub struct GoalTool {
    name: &'static str,
    root: PathBuf,
    store: Arc<Store>,
}

impl GoalTool {
    /// Builds one tool bound to a project root and store.
    pub fn new(name: &'static str, root: impl Into<PathBuf>, store: Arc<Store>) -> Self {
        Self {
            name,
            root: root.into(),
            store,
        }
    }
}

/// Every goal, skill and plan tool to register for one turn.
pub fn goal_tools(root: impl Into<PathBuf>, store: Arc<Store>) -> Vec<Box<dyn Tool>> {
    let root = root.into();
    [
        "goal.list",
        "goal.get",
        "goal.proposeEdit",
        "skill.list",
        "skill.get",
        "plan.list",
        "plan.get",
        "plan.upsert",
        "plan.delete",
        "annotation.list",
        "annotation.get",
        "annotation.reply",
        "annotation.markInProgress",
    ]
    .into_iter()
    .map(|name| Box::new(GoalTool::new(name, root.clone(), Arc::clone(&store))) as Box<dyn Tool>)
    .collect()
}

/// Reads an optional trimmed string argument.
fn text_arg(call: &ToolCall, key: &str) -> Option<String> {
    call.args
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// Accepts constraints as a JSON string array or newline-separated text.
fn constraints_arg(call: &ToolCall) -> Option<Vec<String>> {
    let value = call.args.get("constraints")?;
    Some(match value {
        Value::Array(items) => items
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(str::to_owned)
            .collect(),
        Value::String(text) => text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    })
}

impl Tool for GoalTool {
    fn spec(&self) -> ToolSpec {
        let description = match self.name {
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
                "Create or replace a goal-driven plan. Patches are ordered; schemaIds and draftIds must exist in the project blueprint; dependsOn lists earlier patch ids."
            }
            "plan.delete" => "Delete one saved plan.",
            "annotation.list" => {
                "List project annotations with exact counts; optional status filter open, stale, resolved, dismissed, active or all."
            }
            "annotation.get" => "Read one annotation with its replies and planned proposals.",
            "annotation.reply" => {
                "Add a planned proposal reply to an active annotation. Agents can never resolve, dismiss or edit annotations."
            }
            "annotation.markInProgress" => {
                "Mark an active annotation as being worked on by the assistant (status in_progress). Agents can never resolve or dismiss it."
            }
            _ => "Goal workspace tool.",
        };
        let parameters = match self.name {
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
                                "dependsOn": { "type": "array", "items": { "type": "string" } }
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
            "annotation.markInProgress" => json!({
                "type": "object",
                "properties": { "annotationId": { "type": "string" } },
                "required": ["annotationId"],
                "additionalProperties": false
            }),
            _ => json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
        };
        ToolSpec {
            name: self.name.to_owned(),
            description: description.to_owned(),
            parameters,
        }
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let root = self.root.as_path();
        match self.name {
            "goal.list" => match (self.store.list_goals(root), self.store.goal_state(root)) {
                (Ok(goals), Ok(state)) => ToolResult::done(
                    format!("{} goal(s)", goals.len()),
                    json!({ "goals": goals, "state": state }),
                ),
                (Err(error), _) | (_, Err(error)) => {
                    ToolResult::failed(format!("could not read goals: {error}"))
                }
            },
            "goal.get" => {
                let explicit = text_arg(call, "goalId");
                let goal_id = if let Some(id) = explicit {
                    Some(id)
                } else {
                    match self.store.goal_state(root) {
                        Ok(state) => state.active_goal_id,
                        Err(error) => {
                            return ToolResult::failed(format!(
                                "could not read goal state: {error}"
                            ))
                        }
                    }
                };
                let Some(goal_id) = goal_id else {
                    return ToolResult::failed("no active goal yet; import or create a goal first");
                };
                match self.store.get_goal(root, &goal_id) {
                    Ok(Some(goal)) => {
                        let revisions = self
                            .store
                            .goal_revisions(root, &goal_id)
                            .unwrap_or_default();
                        let plans = self
                            .store
                            .plans_for_goal(root, &goal_id)
                            .unwrap_or_default();
                        ToolResult::done(
                            format!("goal {} at revision {}", goal.title, goal.revision),
                            json!({ "goal": goal, "revisions": revisions, "plans": plans }),
                        )
                    }
                    Ok(None) => ToolResult::failed(format!("unknown goal: {goal_id}")),
                    Err(error) => ToolResult::failed(format!("could not read goal: {error}")),
                }
            }
            "goal.proposeEdit" => {
                let explicit = text_arg(call, "goalId");
                let goal_id = if let Some(id) = explicit {
                    Some(id)
                } else {
                    match self.store.goal_state(root) {
                        Ok(state) => state.active_goal_id,
                        Err(error) => {
                            return ToolResult::failed(format!(
                                "could not read goal state: {error}"
                            ))
                        }
                    }
                };
                let Some(goal_id) = goal_id else {
                    return ToolResult::failed("no active goal yet; import or create a goal first");
                };
                let title = text_arg(call, "title");
                let intent = text_arg(call, "intent");
                if title.is_none() && intent.is_none() && constraints_arg(call).is_none() {
                    return ToolResult::failed(
                        "provide at least one of title, intent or constraints",
                    );
                }
                let note = text_arg(call, "note").unwrap_or_default();
                match self.store.propose_goal_edit(
                    root,
                    &goal_id,
                    title.as_deref(),
                    intent.as_deref(),
                    constraints_arg(call),
                    &note,
                ) {
                    Ok(Some(revision)) => ToolResult::done(
                        format!(
                            "proposed goal revision {} for user approval",
                            revision.revision
                        ),
                        json!({ "revision": revision }),
                    ),
                    Ok(None) => ToolResult::failed(format!("unknown goal: {goal_id}")),
                    Err(error) => {
                        ToolResult::failed(format!("could not propose goal edit: {error}"))
                    }
                }
            }
            "skill.list" => match (self.store.list_skills(root), self.store.goal_state(root)) {
                (Ok(skills), Ok(state)) => ToolResult::done(
                    format!("{} skill(s)", skills.len()),
                    json!({ "skills": skills, "activeSkillId": state.active_skill_id }),
                ),
                (Err(error), _) | (_, Err(error)) => {
                    ToolResult::failed(format!("could not read skills: {error}"))
                }
            },
            "skill.get" => {
                let skill_id = if let Some(id) = text_arg(call, "skillId") {
                    id
                } else {
                    match self.store.goal_state(root) {
                        Ok(state) => state.active_skill_id,
                        Err(error) => {
                            return ToolResult::failed(format!(
                                "could not read goal state: {error}"
                            ))
                        }
                    }
                };
                let skill_id = if skill_id.trim().is_empty() {
                    DEFAULT_SKILL_ID.to_owned()
                } else {
                    skill_id
                };
                match self.store.get_skill(root, &skill_id) {
                    Ok(Some(skill)) => {
                        ToolResult::done(format!("skill {}", skill.name), json!({ "skill": skill }))
                    }
                    Ok(None) => ToolResult::failed(format!("unknown skill: {skill_id}")),
                    Err(error) => ToolResult::failed(format!("could not read skill: {error}")),
                }
            }
            "plan.list" => {
                let listed = match text_arg(call, "goalId") {
                    Some(goal_id) => self.store.plans_for_goal(root, &goal_id),
                    None => self.store.list_plans(root),
                };
                match listed {
                    Ok(plans) => ToolResult::done(
                        format!("{} plan(s)", plans.len()),
                        json!({ "plans": plans }),
                    ),
                    Err(error) => ToolResult::failed(format!("could not list plans: {error}")),
                }
            }
            "plan.get" => {
                let Some(plan_id) = text_arg(call, "planId") else {
                    return ToolResult::failed("planId is required");
                };
                match self.store.get_plan(root, &plan_id) {
                    Ok(Some(plan)) => {
                        let count = plan.patches.len();
                        ToolResult::done(
                            format!("plan {} with {count} patch(es)", plan.title),
                            json!({ "plan": plan }),
                        )
                    }
                    Ok(None) => ToolResult::failed(format!("unknown plan: {plan_id}")),
                    Err(error) => ToolResult::failed(format!("could not read plan: {error}")),
                }
            }
            "plan.upsert" => {
                let plan: PlanRecord = match serde_json::from_value(call.args.clone()) {
                    Ok(plan) => plan,
                    Err(error) => return ToolResult::failed(format!("invalid plan: {error}")),
                };
                match self.store.save_plan(root, &plan) {
                    Ok(saved) => {
                        let id = saved.id.clone();
                        let patches = saved.patches.len();
                        ToolResult::done(
                            format!("saved plan {} with {patches} patch(es)", saved.title),
                            json!({ "planId": id, "plan": saved }),
                        )
                    }
                    Err(error) => ToolResult::failed(format!("could not save plan: {error}")),
                }
            }
            "plan.delete" => {
                let Some(plan_id) = text_arg(call, "planId") else {
                    return ToolResult::failed("planId is required");
                };
                match self.store.delete_plan(root, &plan_id) {
                    Ok(true) => ToolResult::done(
                        format!("deleted plan {plan_id}"),
                        json!({ "planId": plan_id }),
                    ),
                    Ok(false) => ToolResult::failed(format!("unknown plan: {plan_id}")),
                    Err(error) => ToolResult::failed(format!("could not delete plan: {error}")),
                }
            }
            "annotation.list" => {
                let status = text_arg(call, "status");
                match (
                    self.store.list_annotations(root, status.as_deref()),
                    self.store.annotation_counts(root),
                ) {
                    (Ok(annotations), Ok(counts)) => ToolResult::done(
                        format!("{} annotation(s)", annotations.len()),
                        json!({ "annotations": annotations, "counts": counts }),
                    ),
                    (Err(error), _) | (_, Err(error)) => {
                        ToolResult::failed(format!("could not list annotations: {error}"))
                    }
                }
            }
            "annotation.get" => {
                let Some(annotation_id) = text_arg(call, "annotationId") else {
                    return ToolResult::failed("annotationId is required");
                };
                match self.store.annotation_detail(root, &annotation_id) {
                    Ok(Some(detail)) => ToolResult::done(
                        format!(
                            "annotation {} with {} reply(ies)",
                            detail.annotation.title,
                            detail.replies.len()
                        ),
                        json!({ "annotation": detail.annotation, "replies": detail.replies }),
                    ),
                    Ok(None) => ToolResult::failed(format!("unknown annotation: {annotation_id}")),
                    Err(error) => ToolResult::failed(format!("could not read annotation: {error}")),
                }
            }
            "annotation.reply" => {
                let Some(annotation_id) = text_arg(call, "annotationId") else {
                    return ToolResult::failed("annotationId is required");
                };
                let Some(body) = text_arg(call, "body") else {
                    return ToolResult::failed("body is required");
                };
                let change_id = text_arg(call, "changeId");
                match self.store.add_annotation_reply(
                    root,
                    &annotation_id,
                    "agent",
                    &body,
                    "planned",
                    change_id.as_deref(),
                ) {
                    Ok(reply) => ToolResult::done(
                        format!("added planned proposal to annotation {annotation_id}"),
                        json!({ "reply": reply }),
                    ),
                    Err(error) => {
                        ToolResult::failed(format!("could not reply to annotation: {error}"))
                    }
                }
            }
            "annotation.markInProgress" => {
                let Some(annotation_id) = text_arg(call, "annotationId") else {
                    return ToolResult::failed("annotationId is required");
                };
                match self.store.get_annotation(root, &annotation_id) {
                    Ok(Some(annotation)) => {
                        if matches!(annotation.status.as_str(), "resolved" | "dismissed") {
                            return ToolResult::failed(format!(
                                "annotation is not active: {annotation_id}"
                            ));
                        }
                        match self.store.set_annotation_status(
                            root,
                            &annotation_id,
                            "in_progress",
                            None,
                        ) {
                            Ok(Some(updated)) => ToolResult::done(
                                format!("annotation {annotation_id} is in progress"),
                                json!({ "annotation": updated }),
                            ),
                            Ok(None) => {
                                ToolResult::failed(format!("unknown annotation: {annotation_id}"))
                            }
                            Err(error) => ToolResult::failed(format!(
                                "could not mark annotation in progress: {error}"
                            )),
                        }
                    }
                    Ok(None) => ToolResult::failed(format!("unknown annotation: {annotation_id}")),
                    Err(error) => ToolResult::failed(format!("could not read annotation: {error}")),
                }
            }
            other => ToolResult::failed(format!("unknown goal tool: {other}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fnscope_model::{Annotation, PlanPatch, ProjectBlueprint, SchemaRecord};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    fn temp_project() -> (PathBuf, Arc<Store>) {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "fnscope-goal-tool-{}-{stamp}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).expect("project dir");
        let store = Arc::new(Store::open(dir.join("fnscope.db")).expect("store"));
        let blueprint = ProjectBlueprint {
            name: "demo".to_owned(),
            language: "Rust".to_owned(),
            framework: None,
            database: None,
            notes: None,
        };
        store.create_project(&dir, &blueprint).expect("project");
        (dir, store)
    }

    fn call(name: &str, args: Value) -> ToolCall {
        ToolCall {
            id: "call".to_owned(),
            name: name.to_owned(),
            args,
        }
    }

    #[test]
    fn proposals_never_change_the_goal_until_the_user_approves() {
        let (root, store) = temp_project();
        let goal = store
            .create_goal(
                &root,
                "Book rooms",
                "Let guests reserve rooms",
                Vec::new(),
                "test",
            )
            .expect("goal");
        let tool = GoalTool::new("goal.proposeEdit", &root, Arc::clone(&store));
        let result = tool.execute(&call(
            "goal.proposeEdit",
            json!({ "intent": "Let guests reserve rooms and see availability", "note": "adds availability" }),
        ));
        assert!(result.ok, "{}", result.summary);
        assert_eq!(
            store.get_goal(&root, &goal.id).unwrap().unwrap().intent,
            "Let guests reserve rooms"
        );
        let revision = result.data["revision"]["revision"].as_i64().unwrap();
        assert_eq!(revision, 2);
        let approved = store
            .approve_goal_edit(&root, &goal.id, revision)
            .unwrap()
            .unwrap();
        assert_eq!(
            approved.intent,
            "Let guests reserve rooms and see availability"
        );
    }

    #[test]
    fn skill_and_plan_tools_work_through_the_registry_names() {
        let (root, store) = temp_project();
        let goal = store
            .create_goal(
                &root,
                "Book rooms",
                "Let guests reserve rooms",
                Vec::new(),
                "test",
            )
            .expect("goal");
        let schema = store
            .create_schema(
                &root,
                &SchemaRecord {
                    id: String::new(),
                    name: "reservation".to_owned(),
                    description: None,
                    fields: Vec::new(),
                    relations: Vec::new(),
                    origin: "authored".to_owned(),
                    source_file: None,
                },
            )
            .expect("schema");
        let schema_id = match schema {
            fnscope_store::CreateSchemaOutcome::Created(schema) => schema.id,
            fnscope_store::CreateSchemaOutcome::Duplicate => panic!("duplicate"),
        };
        let skills = GoalTool::new("skill.list", &root, Arc::clone(&store))
            .execute(&call("skill.list", json!({})));
        assert!(skills.ok);
        assert_eq!(skills.data["skills"][0]["id"], DEFAULT_SKILL_ID);
        assert_eq!(skills.data["skills"][0]["builtin"], true);

        let plan = GoalTool::new("plan.upsert", &root, Arc::clone(&store));
        let result = plan.execute(&call(
            "plan.upsert",
            json!({
                "title": "Reservations",
                "summary": "Schema then flow",
                "patches": [
                    { "id": "patch_schema", "title": "Add reservation schema", "schemaIds": [schema_id] },
                    { "id": "patch_flow", "title": "Draft create reservation", "dependsOn": ["patch_schema"] }
                ]
            }),
        ));
        assert!(result.ok, "{}", result.summary);
        assert_eq!(result.data["plan"]["goalId"], goal.id);
        assert_eq!(result.data["plan"]["skillId"], DEFAULT_SKILL_ID);
        assert_eq!(result.data["plan"]["patches"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn plan_upsert_rejects_unknown_schema_but_accepts_real_patch_fields() {
        let (root, store) = temp_project();
        store
            .create_goal(
                &root,
                "Book rooms",
                "Let guests reserve rooms",
                Vec::new(),
                "test",
            )
            .expect("goal");
        let tool = GoalTool::new("plan.upsert", &root, Arc::clone(&store));
        let bad = tool.execute(&call(
            "plan.upsert",
            json!({ "title": "Bad", "patches": [{ "title": "Ghost", "schemaIds": ["missing"] }] }),
        ));
        assert!(!bad.ok);
        let saved = store
            .save_plan(
                &root,
                &PlanRecord {
                    title: "Good".to_owned(),
                    patches: vec![PlanPatch {
                        title: "First".to_owned(),
                        summary: "detail".to_owned(),
                        ..PlanPatch::default()
                    }],
                    ..PlanRecord::default()
                },
            )
            .expect("plan");
        assert_eq!(
            store.get_plan(&root, &saved.id).unwrap().unwrap().patches[0].status,
            "planned"
        );
    }

    #[test]
    fn annotation_tools_reply_only_with_planned_proposals_and_never_resolve() {
        let (root, store) = temp_project();
        let annotation = store
            .create_annotation(
                &root,
                &Annotation {
                    target_kind: "schema".to_owned(),
                    target_id: "schema_1".to_owned(),
                    title: "Add status fields".to_owned(),
                    body: "Expose status on the schema.".to_owned(),
                    ..Annotation::default()
                },
            )
            .expect("annotation");
        let reply = GoalTool::new("annotation.reply", &root, Arc::clone(&store));
        let result = reply.execute(&call(
            "annotation.reply",
            json!({
                "annotationId": annotation.id,
                "body": "Add status and updatedAt fields.",
                "status": "resolved",
                "resolve": true
            }),
        ));
        assert!(result.ok, "{}", result.summary);
        assert_eq!(result.data["reply"]["status"], "planned");
        assert_eq!(result.data["reply"]["author"], "agent");
        let detail = store
            .annotation_detail(&root, &annotation.id)
            .expect("detail")
            .expect("found");
        assert_eq!(detail.annotation.status, "open");
        assert_eq!(detail.replies.len(), 1);
        assert_eq!(detail.replies[0].status, "planned");
        // There is no resolve tool in the goal/annotation tool set.
        let tools = goal_tools(&root, Arc::clone(&store));
        let names: Vec<String> = tools.iter().map(|tool| tool.spec().name).collect();
        assert!(names.iter().any(|name| name == "annotation.reply"));
        assert!(!names.iter().any(|name| name.contains("resolve")));
        let list = GoalTool::new("annotation.list", &root, Arc::clone(&store));
        let listed = list.execute(&call("annotation.list", json!({ "status": "active" })));
        assert!(listed.ok);
        assert_eq!(listed.data["counts"]["open"], 1);
        assert_eq!(listed.data["annotations"][0]["status"], "open");
        let mark = GoalTool::new("annotation.markInProgress", &root, Arc::clone(&store));
        let marked = mark.execute(&call(
            "annotation.markInProgress",
            json!({ "annotationId": annotation.id }),
        ));
        assert!(marked.ok, "{}", marked.summary);
        assert_eq!(marked.data["annotation"]["status"], "in_progress");
        let after = store
            .annotation_detail(&root, &annotation.id)
            .expect("detail")
            .expect("found");
        assert_eq!(after.annotation.status, "in_progress");
        assert_eq!(after.annotation.resolved_by, None);
    }
}

//! Native goal, concept and plan tools shared by every agent engine.
//!
//! Agent code can read the user-owned goal, propose edits that wait for user
//! approval, inspect detachable concepts and store ordered per-patch plans.
//! It can never approve a proposal or mutate the goal directly.

use fnscope_agent::{Tool, ToolCall, ToolResult, ToolSpec};
use fnscope_model::{PlanRecord, DEFAULT_CONCEPT_ID};
use fnscope_store::Store;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

/// One goal/concept/plan tool; `name` is the canonical catalog name.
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

/// Every goal, concept and plan tool to register for one turn.
pub fn goal_tools(root: impl Into<PathBuf>, store: Arc<Store>) -> Vec<Box<dyn Tool>> {
    let root = root.into();
    [
        "goal.list",
        "goal.get",
        "goal.proposeEdit",
        "concept.list",
        "concept.get",
        "plan.list",
        "plan.get",
        "plan.upsert",
        "plan.delete",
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
            "goal.list" => "List every project goal and the active goal/concept pointers.",
            "goal.get" => "Read one goal (default: the active goal) with revisions and plans.",
            "goal.proposeEdit" => {
                "Propose an edit to the user-owned goal. This only records a proposed revision; the user must approve it."
            }
            "concept.list" => {
                "List the builtin and custom planning concepts and the active concept."
            }
            "concept.get" => {
                "Read one planning concept (default: the active concept) with its instructions."
            }
            "plan.list" => "List saved plans, optionally filtered by goalId.",
            "plan.get" => "Read one plan with its ordered patches.",
            "plan.upsert" => {
                "Create or replace a goal-driven plan. Patches are ordered; schemaIds and draftIds must exist in the project blueprint; dependsOn lists earlier patch ids."
            }
            "plan.delete" => "Delete one saved plan.",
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
            "concept.get" => json!({
                "type": "object",
                "properties": { "conceptId": { "type": "string" } },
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
                    "conceptId": { "type": "string" },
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
            "concept.list" => match (self.store.list_concepts(root), self.store.goal_state(root)) {
                (Ok(concepts), Ok(state)) => ToolResult::done(
                    format!("{} concept(s)", concepts.len()),
                    json!({ "concepts": concepts, "activeConceptId": state.active_concept_id }),
                ),
                (Err(error), _) | (_, Err(error)) => {
                    ToolResult::failed(format!("could not read concepts: {error}"))
                }
            },
            "concept.get" => {
                let concept_id = if let Some(id) = text_arg(call, "conceptId") {
                    id
                } else {
                    match self.store.goal_state(root) {
                        Ok(state) => state.active_concept_id,
                        Err(error) => {
                            return ToolResult::failed(format!(
                                "could not read goal state: {error}"
                            ))
                        }
                    }
                };
                let concept_id = if concept_id.trim().is_empty() {
                    DEFAULT_CONCEPT_ID.to_owned()
                } else {
                    concept_id
                };
                match self.store.get_concept(root, &concept_id) {
                    Ok(Some(concept)) => ToolResult::done(
                        format!("concept {}", concept.name),
                        json!({ "concept": concept }),
                    ),
                    Ok(None) => ToolResult::failed(format!("unknown concept: {concept_id}")),
                    Err(error) => ToolResult::failed(format!("could not read concept: {error}")),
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
            other => ToolResult::failed(format!("unknown goal tool: {other}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fnscope_model::{PlanPatch, ProjectBlueprint, SchemaRecord};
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
    fn concept_and_plan_tools_work_through_the_registry_names() {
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
        let concepts = GoalTool::new("concept.list", &root, Arc::clone(&store))
            .execute(&call("concept.list", json!({})));
        assert!(concepts.ok);
        assert_eq!(concepts.data["concepts"][0]["id"], DEFAULT_CONCEPT_ID);
        assert_eq!(concepts.data["concepts"][0]["builtin"], true);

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
        assert_eq!(result.data["plan"]["conceptId"], DEFAULT_CONCEPT_ID);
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
}

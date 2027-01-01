//! Deterministic implementation-flow compliance checks for the built-in flow watcher.

use super::types::{finding, WatcherFinding};
use fnscope_model::{ExecutionStrategy, PlanRecord, PIPELINE_STRATEGY_ID};
use fnscope_store::Store;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Plan id -> patch ids for every stored plan, including the active plan.
fn known_plans(
    store: &Store,
    root: &Path,
    active: Option<&PlanRecord>,
) -> BTreeMap<String, BTreeSet<String>> {
    let mut plans: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for plan in store.list_plans(root).unwrap_or_default() {
        plans.insert(
            plan.id,
            plan.patches.into_iter().map(|patch| patch.id).collect(),
        );
    }
    if let Some(plan) = active {
        plans.insert(
            plan.id.clone(),
            plan.patches.iter().map(|patch| patch.id.clone()).collect(),
        );
    }
    plans
}

fn all_patches(plans: &BTreeMap<String, BTreeSet<String>>) -> BTreeSet<String> {
    plans.values().flatten().cloned().collect()
}

fn link_exists(
    plans: &BTreeMap<String, BTreeSet<String>>,
    linked_plan: Option<&str>,
    linked_patch: &str,
) -> bool {
    match linked_plan {
        Some(plan_id) => plans
            .get(plan_id)
            .is_some_and(|patches| patches.contains(linked_patch)),
        None => plans.values().any(|patches| patches.contains(linked_patch)),
    }
}

/// Builds advisory findings that prove work follows the active implementation strategy.
pub fn flow_findings(store: &Store, root: &Path) -> Vec<WatcherFinding> {
    let Ok(context) = store.goal_context(root) else {
        return vec![finding(
            "error",
            "flow-context-failed".to_owned(),
            "Could not read goal workspace".to_owned(),
            "The store could not assemble the active goal, plan and strategy.".to_owned(),
        )];
    };
    let strategies = store.list_execution_strategies(root).unwrap_or_default();
    let Some(strategy) = strategies
        .iter()
        .find(|item| item.id == context.state.active_strategy_id)
    else {
        return vec![finding(
            "warn",
            "flow-strategy-unknown".to_owned(),
            "Unknown active execution strategy".to_owned(),
            format!(
                "Active strategy `{}` is not built-in, absent from .agents/strategy.yaml or not a valid legacy .agents/strategies/*.json manifest.",
                context.state.active_strategy_id
            ),
        )];
    };
    let plan = context.plan.as_ref();
    let plans = known_plans(store, root, plan);
    let patches = all_patches(&plans);
    let mut findings = Vec::new();
    if strategy.kind == "pipeline" && plan.is_none() {
        findings.push(finding(
            "warn",
            "flow-plan-missing".to_owned(),
            "Feature pipeline has no plan".to_owned(),
            format!(
                "The active pipeline strategy `{}` (routes: new_feature -> {}) needs an approved plan before implementation.",
                strategy.id, strategy.routes.new_feature.skill
            ),
        ));
    }
    findings.extend(blueprint_link_findings(store, root, plan));
    let changes = store.list_change_blueprints(root, None).unwrap_or_default();
    findings.extend(change_findings(strategy, plan, &plans, &patches, &changes));
    let tasks = store
        .latest_project_tasks(root)
        .ok()
        .flatten()
        .and_then(|payload| payload.get("tasks").cloned())
        .and_then(|value| value.as_array().cloned())
        .unwrap_or_default();
    findings.extend(task_findings(strategy, &plans, &patches, &tasks));
    findings.extend(patch_work_findings(plan, &changes, &tasks));
    findings.extend(annotation_findings(store, root, &plans, &patches));
    findings
}

/// Backstop for legacy or externally modified plans: done patches in a project
/// with stored blueprint records must carry schemaIds or draftIds.
fn blueprint_link_findings(
    store: &Store,
    root: &Path,
    plan: Option<&PlanRecord>,
) -> Vec<WatcherFinding> {
    let Some(plan) = plan else {
        return Vec::new();
    };
    let has_schemas = store
        .list_schemas(root)
        .map(|items| !items.is_empty())
        .unwrap_or(false);
    let has_drafts = store
        .list_drafts(root)
        .map(|items| !items.is_empty())
        .unwrap_or(false);
    if !has_schemas && !has_drafts {
        return Vec::new();
    }
    let unlinked: Vec<String> = plan
        .patches
        .iter()
        .filter(|patch| {
            patch.status == "done" && patch.schema_ids.is_empty() && patch.draft_ids.is_empty()
        })
        .map(|patch| patch.id.clone())
        .collect();
    if unlinked.is_empty() {
        return Vec::new();
    }
    vec![finding(
        "warn",
        "patches-no-blueprint-links".to_owned(),
        "Done patches have no Blueprint links".to_owned(),
        format!(
            "Patch(es) {} are done without schemaIds or draftIds while the Blueprint has stored records. Call blueprint.listSchemas / blueprint.listDrafts (and workspace.scanProject for code-first work), then attach the matching sch_... / dfn_... IDs via plan.upsert.",
            unlinked.join(", ")
        ),
    )]
}

/// Checks Change Blueprint strategy, plan and patch links against all stored plans.
fn change_findings(
    strategy: &ExecutionStrategy,
    plan: Option<&PlanRecord>,
    plans: &BTreeMap<String, BTreeSet<String>>,
    patches: &BTreeSet<String>,
    changes: &[fnscope_model::ChangeBlueprint],
) -> Vec<WatcherFinding> {
    let mut findings = Vec::new();
    for change in changes {
        if change.status == "rejected" {
            continue;
        }
        let linked_plan = change.plan_id.as_deref();
        if let Some(value) = linked_plan {
            if !plans.contains_key(value) {
                findings.push(finding(
                    "error",
                    format!("flow-change-unknown-plan:{}", change.id),
                    format!("Change references unknown plan: {}", change.title),
                    format!(
                        "Change {} links planId `{value}` which is not a stored plan.",
                        change.id
                    ),
                ));
            }
        }
        if let Some(value) = change.patch_id.as_deref() {
            if !link_exists(plans, linked_plan, value) {
                findings.push(finding(
                    "error",
                    format!("flow-change-unknown-patch:{}", change.id),
                    format!("Change references unknown patch: {}", change.title),
                    format!(
                        "Change {} links patchId `{value}` which is not in its linked plan.",
                        change.id
                    ),
                ));
            }
        }
        let linked_strategy = change.strategy_id.trim();
        let kind = if linked_strategy.is_empty() {
            "missing"
        } else if linked_strategy == fnscope_model::SURGICAL_STRATEGY_ID {
            "surgical"
        } else {
            strategy.kind.as_str()
        };
        if linked_strategy.is_empty() {
            findings.push(finding(
                "warn",
                format!("flow-change-no-strategy:{}", change.id),
                format!("Change has no strategy: {}", change.title),
                format!(
                    "Change {} must record strategyId `{}` (or `{}`) when previewed.",
                    change.id,
                    PIPELINE_STRATEGY_ID,
                    fnscope_model::SURGICAL_STRATEGY_ID
                ),
            ));
        }
        if kind == "pipeline" && (change.plan_id.is_none() || change.patch_id.is_none()) {
            findings.push(finding(
                "warn",
                format!("flow-change-unlinked:{}", change.id),
                format!(
                    "Pipeline change is missing plan/patch link: {}",
                    change.title
                ),
                format!(
                    "Change {} uses feature-pipeline but needs both planId and patchId.",
                    change.id
                ),
            ));
        } else if kind == "surgical"
            && change.annotation_ids.is_empty()
            && change.plan_id.is_none()
            && change.patch_id.is_none()
        {
            findings.push(finding(
                "warn",
                format!("flow-change-unlinked:{}", change.id),
                format!(
                    "Surgical change has no annotation/patch link: {}",
                    change.title
                ),
                format!(
                    "Change {} uses surgical-change and must link annotationIds or planId/patchId.",
                    change.id
                ),
            ));
        }
        if linked_strategy != strategy.id && !linked_strategy.is_empty() {
            findings.push(finding(
                "info",
                format!("flow-change-strategy-mismatch:{}", change.id),
                format!("Change uses another strategy: {}", change.title),
                format!(
                    "Change {} records `{linked_strategy}` while the active strategy is `{}`.",
                    change.id, strategy.id
                ),
            ));
        }
        if matches!(change.status.as_str(), "applied" | "promoted") {
            if let Some(patch_id) = change.patch_id.as_deref() {
                if let Some(patch) =
                    plan.and_then(|plan| plan.patches.iter().find(|patch| patch.id == patch_id))
                {
                    if patch.status != "done" {
                        findings.push(finding(
                            "info",
                            format!("flow-patch-progress-stale:{patch_id}"),
                            format!("Patch status lags applied change: {patch_id}"),
                            format!(
                                "Change {} is {} but patch {patch_id} is not marked done yet.",
                                change.id, change.status
                            ),
                        ));
                    }
                }
            }
        }
    }
    findings
}

/// Checks task list links against stored plans and the active strategy.
fn task_findings(
    strategy: &ExecutionStrategy,
    plans: &BTreeMap<String, BTreeSet<String>>,
    patches: &BTreeSet<String>,
    tasks: &[Value],
) -> Vec<WatcherFinding> {
    let mut findings = Vec::new();
    for task in tasks {
        let id = task.get("id").and_then(Value::as_str).unwrap_or("").trim();
        if id.is_empty() {
            continue;
        }
        let title = task
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or(id)
            .trim();
        let status = task
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("pending");
        let linked_plan = task
            .get("planId")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let linked_patch = task
            .get("patchId")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty());
        if let Some(value) = linked_plan {
            if !plans.contains_key(value) {
                findings.push(finding(
                    "error",
                    format!("flow-task-unknown-plan:{id}"),
                    format!("Task references unknown plan: {title}"),
                    format!("Task {id} links planId `{value}` which is not a stored plan."),
                ));
            }
        }
        if let Some(value) = linked_patch {
            if !link_exists(plans, linked_plan, value) {
                findings.push(finding(
                    "error",
                    format!("flow-task-unknown-patch:{id}"),
                    format!("Task references unknown patch: {title}"),
                    format!("Task {id} links patchId `{value}` which is not in its linked plan."),
                ));
            }
        }
        if strategy.kind == "pipeline"
            && matches!(status, "in_progress" | "completed")
            && linked_patch.is_none()
        {
            findings.push(finding(
                "warn",
                format!("flow-task-unlinked:{id}"),
                format!("Pipeline task has no patch link: {title}"),
                format!(
                    "Task {id} is {status} without a patchId; link it to the plan patch it advances."
                ),
            ));
        }
    }
    let _ = patches;
    findings
}

/// Checks that in-progress patches have at least one linked change or open task.
fn patch_work_findings(
    plan: Option<&PlanRecord>,
    changes: &[fnscope_model::ChangeBlueprint],
    tasks: &[Value],
) -> Vec<WatcherFinding> {
    let mut findings = Vec::new();
    let Some(plan) = plan else {
        return findings;
    };
    for patch in &plan.patches {
        if patch.status != "in_progress" {
            continue;
        }
        let has_change = changes.iter().any(|change| {
            change.status != "rejected"
                && change.patch_id.as_deref() == Some(patch.id.as_str())
                && change.plan_id.as_deref().map_or(true, |id| id == plan.id)
        });
        let has_task = tasks.iter().any(|task| {
            task.get("patchId").and_then(Value::as_str) == Some(patch.id.as_str())
                && task.get("status").and_then(Value::as_str) != Some("completed")
        });
        if !has_change && !has_task {
            findings.push(finding(
                "warn",
                format!("flow-patch-no-work:{}", patch.id),
                format!("In-progress patch has no linked work: {}", patch.title),
                format!(
                    "Patch {} is in_progress but has no linked Change Blueprint or open task; link work to the patch.",
                    patch.id
                ),
            ));
        }
    }
    findings
}

/// Checks agent annotation notes and active annotation plan links.
fn annotation_findings(
    store: &Store,
    root: &Path,
    plans: &BTreeMap<String, BTreeSet<String>>,
    patches: &BTreeSet<String>,
) -> Vec<WatcherFinding> {
    let mut findings = Vec::new();
    let annotations = store
        .list_annotations(root, Some("active"))
        .unwrap_or_default();
    for annotation in annotations {
        let linked_plan = annotation.plan_id.as_deref();
        if let Some(value) = linked_plan {
            if !plans.contains_key(value) {
                findings.push(finding(
                    "error",
                    format!("flow-annotation-unknown-plan:{}", annotation.id),
                    format!("Annotation references unknown plan: {}", annotation.title),
                    format!(
                        "Annotation {} links planId `{value}` which is not a stored plan.",
                        annotation.id
                    ),
                ));
            }
        }
        if let Some(value) = annotation.patch_id.as_deref() {
            if !link_exists(plans, linked_plan, value) {
                findings.push(finding(
                    "error",
                    format!("flow-annotation-unknown-patch:{}", annotation.id),
                    format!("Annotation references unknown patch: {}", annotation.title),
                    format!(
                        "Annotation {} links patchId `{value}` which is not in its linked plan.",
                        annotation.id
                    ),
                ));
            }
        }
        let agent_note = annotation.author_kind == "agent" || annotation.author == "agent";
        if agent_note && annotation.plan_id.is_none() && annotation.patch_id.is_none() {
            findings.push(finding(
                "warn",
                format!("flow-annotation-unlinked:{}", annotation.id),
                format!("Agent note has no plan/patch link: {}", annotation.title),
                format!(
                    "Agent annotation note {} should record planId or patchId so flow stays traceable.",
                    annotation.id
                ),
            ));
        }
    }
    let _ = patches;
    findings
}

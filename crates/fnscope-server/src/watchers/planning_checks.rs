//! Deterministic plans checks for the built-in Planning Watcher (zero tokens).

use super::types::{finding, WatcherFinding};
use fnscope_model::{goal_areas, goal_ref_error, plan_progress, GoalRecord, PlanRecord};
use fnscope_store::Store;
use std::path::Path;

/// Builds deterministic goal/plan findings: staleness, uncovered areas, progress.
pub fn planning_findings(store: &Store, root: &Path) -> Vec<WatcherFinding> {
    let Ok(context) = store.goal_context(root) else {
        return vec![finding(
            "error",
            "planning-context-failed".to_owned(),
            "Could not read goal workspace".to_owned(),
            "The store could not assemble the active goal and plan.".to_owned(),
        )];
    };
    let Some(goal) = context.goal.as_ref() else {
        return vec![finding(
            "warn",
            "planning-goal-missing".to_owned(),
            "No approved goal yet".to_owned(),
            "Add or import an approved goal before planning; the Planning Watcher cannot check coverage without one.".to_owned(),
        )];
    };
    let Some(plan) = context.plan.as_ref() else {
        return vec![finding(
            "warn",
            "planning-plan-missing".to_owned(),
            "No plan saved for the active goal".to_owned(),
            format!("Ask the assistant to save ordered patches with plan.upsert and goalRefs for goal revision {}.", goal.revision),
        )];
    };
    let mut findings = Vec::new();
    if plan.goal_revision != goal.revision {
        findings.push(finding(
            "warn",
            "planning-plan-stale".to_owned(),
            "Plan is stale".to_owned(),
            format!(
                "Plan {} targets goal revision {} while the active goal is revision {}.",
                plan.id, plan.goal_revision, goal.revision
            ),
        ));
    }
    findings.extend(goal_coverage_findings(goal, plan));
    let progress = plan_progress(goal, plan);
    findings.push(finding(
        "info",
        "planning-progress".to_owned(),
        "Plan progress".to_owned(),
        format!(
            "{}/{} patches done ({}%); goal coverage {}/{} areas ({}%).",
            progress.done_patches,
            progress.total_patches,
            progress.patch_percent,
            progress.covered_areas,
            progress.total_areas,
            progress.coverage_percent
        ),
    ));
    findings.push(finding(
        "info",
        "planning-goal-coverage".to_owned(),
        "Goal coverage".to_owned(),
        format!(
            "{} of {} goal areas are covered by quoted goalRefs ({}%).",
            progress.covered_areas, progress.total_areas, progress.coverage_percent
        ),
    ));
    findings
}

/// One finding per uncovered area and per patch missing/breaking a goal quote.
fn goal_coverage_findings(goal: &GoalRecord, plan: &PlanRecord) -> Vec<WatcherFinding> {
    let mut findings = Vec::new();
    let areas = goal_areas(goal);
    for area in &areas {
        let covered = plan
            .patches
            .iter()
            .any(|patch| fnscope_model::goal_area_covered(area, &patch.goal_refs));
        if !covered {
            findings.push(finding(
                "warn",
                format!("planning-goal-uncovered:{}", area.id),
                format!("Goal area uncovered: {}", area.title),
                format!(
                    "No plan patch quotes this goal area: \"{}\". Add it to a patch goalRefs quote.",
                    area.quote
                ),
            ));
        }
    }
    for patch in &plan.patches {
        if patch.goal_refs.is_empty() {
            findings.push(finding(
                "warn",
                format!("planning-patch-no-goalref:{}", patch.id),
                format!("Patch has no goal quote: {}", patch.title),
                format!(
                    "Patch {} must quote the approved goal area it serves in goalRefs.",
                    patch.id
                ),
            ));
            continue;
        }
        for reference in &patch.goal_refs {
            if let Some(error) = goal_ref_error(goal, reference) {
                findings.push(finding(
                    "warn",
                    format!("planning-invalid-goalref:{}", patch.id),
                    format!("Patch goal quote is stale: {}", patch.title),
                    format!("Patch {}: {error}", patch.id),
                ));
                break;
            }
        }
    }
    findings
}

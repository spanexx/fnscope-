//! Compact prompt pointer for project goals, active skill and latest plan.
//!
//! Full goal text lives in `.agents/goals/GOAL.md` and skills in
//! `.agents/skills/<slug>/SKILL.md`; every engine receives only a short pointer
//! through the shared turn context so goal context stays cheap on every turn.

use fnscope_model::{skill_folder_slug, GoalContext, GOAL_FILE_PATH};

/// Renders the compact goal workspace block appended to turn context.
pub fn render(context: &GoalContext) -> String {
    let mut out = String::from("Goal workspace (project-scoped):");
    match &context.goal {
        Some(goal) => out.push_str(&format!(
            "\n- Goal file: `{GOAL_FILE_PATH}` — approved goal \"{}\" (revision {}). Read this file before planning.",
            goal.title.trim(),
            goal.revision
        )),
        None => out.push_str(&format!(
            "\n- Goal file: `{GOAL_FILE_PATH}` — no approved goal yet; ask the user to add one before planning."
        )),
    }
    let slug = skill_folder_slug(&context.skill);
    out.push_str(&format!(
        "\n- Active skill: \"{}\" (`{}`) at `.agents/skills/{slug}/SKILL.md`; read it (or call `skill.get`) before planning.",
        context.skill.name.trim(),
        context.skill.id
    ));
    match &context.plan {
        Some(plan) => out.push_str(&format!(
            "\n- Latest plan: {} with {} patch(es); call `plan.get` for patch details.",
            plan.id,
            plan.patches.len()
        )),
        None => out.push_str("\n- Latest plan: none yet; save one with `plan.upsert`."),
    }
    out.push_str(&format!(
        "\n- Active execution strategy: `{}`; read it with `strategy.get` before implementing and route edits through its guarded workflow.",
        context.state.active_strategy_id
    ));
    if let Some(manifest) = &context.strategy_manifest {
        if manifest.source == "project" && manifest.valid {
            let id = manifest
                .manifest
                .as_ref()
                .map(|item| item.id.as_str())
                .unwrap_or("");
            let name = manifest
                .manifest
                .as_ref()
                .map(|item| item.name.as_str())
                .unwrap_or("");
            out.push_str(&format!(
                "\n- Strategy manifest: `.agents/strategy.yaml` (project id `{id}`, \"{}\") is valid and active; read it or call `strategy.get` for routes.",
                name.trim()
            ));
        } else if manifest.source == "project" {
            out.push_str(&format!(
                "\n- Strategy manifest error: `.agents/strategy.yaml` is invalid: {} Fix or detach it; the built-in default routes apply meanwhile.",
                manifest
                    .error
                    .as_deref()
                    .unwrap_or("unknown validation error.")
            ));
        } else {
            out.push_str(
                "\n- Strategy manifest: `.agents/strategy.yaml` absent; the built-in default manifest routes apply.",
            );
        }
    }
    if let Some(strategy) = &context.strategy {
        let routes = strategy
            .routes
            .entries()
            .iter()
            .filter(|(_, route)| !route.skill.trim().is_empty())
            .map(|(key, route)| {
                let docs = if route.required_docs.is_empty() {
                    "none".to_owned()
                } else {
                    route.required_docs.join(", ")
                };
                let sync = if route.sync_docs { ", sync docs" } else { "" };
                format!("{key} -> {} (docs: {docs}{sync})", route.skill.trim())
            })
            .collect::<Vec<_>>()
            .join("; ");
        if !routes.is_empty() {
            out.push_str(&format!("\n- Active routes: {routes}."));
        }
        if strategy.supporting_skills.is_empty() {
            out.push_str("\n- Supporting skills: none.");
        } else {
            out.push_str(&format!(
                "\n- Supporting skills: {}.",
                strategy.supporting_skills.join(", ")
            ));
        }
    }
    if let Some(manifest) = &context.strategy_manifest {
        if !manifest.missing_skills.is_empty() {
            out.push_str(&format!(
                "\n- Missing strategy skills: {}.",
                manifest.missing_skills.join(", ")
            ));
        }
    }
    if !context.proposals.is_empty() {
        out.push_str(&format!(
            "\n- Pending goal edit proposals: {} awaiting user approval (call `goal.get` for details).",
            context.proposals.len()
        ));
    }
    out.push_str(
        "\n- Rules: plan from the approved goal and active skill; quote goal areas in each patch \
goalRefs; use `goal.list`/`goal.get` and `plan.list`/`plan.get` when you need details; you may \
only propose goal edits with `goal.proposeEdit` (the user approves them); do not edit the goal \
file directly; save ordered per-patch plans with `plan.upsert`; follow the active execution \
strategy and link tasks/annotations/change blueprints to planId/patchId.",
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use fnscope_model::{
        default_skill, GoalRecord, GoalRevision, GoalState, PlanPatch, PlanRecord,
    };

    #[test]
    fn renders_compact_goal_file_pointer_not_full_goal_text() {
        let context = GoalContext {
            state: GoalState::default(),
            goal: Some(GoalRecord {
                id: "goal_1".to_owned(),
                title: "Book rooms".to_owned(),
                intent: "Let guests reserve rooms with a very long intent that should stay on disk"
                    .to_owned(),
                constraints: vec!["no overbooking".to_owned()],
                revision: 2,
                ..GoalRecord::default()
            }),
            skill: default_skill(),
            plan: Some(PlanRecord {
                id: "plan_1".to_owned(),
                goal_id: "goal_1".to_owned(),
                goal_revision: 2,
                skill_id: "builtin-default".to_owned(),
                title: "Reservations".to_owned(),
                summary: "schema first".to_owned(),
                patches: vec![PlanPatch {
                    id: "patch_1".to_owned(),
                    title: "Add reservation schema".to_owned(),
                    summary: "fields for dates".to_owned(),
                    status: "planned".to_owned(),
                    schema_ids: vec!["schema_1".to_owned()],
                    draft_ids: vec!["draft_1".to_owned()],
                    depends_on: vec![],
                    goal_refs: vec![],
                }],
                ..PlanRecord::default()
            }),
            proposals: vec![GoalRevision {
                revision: 3,
                title: "Book rooms".to_owned(),
                intent: "Add availability view".to_owned(),
                status: "proposed".to_owned(),
                author: "agent".to_owned(),
                ..GoalRevision::default()
            }],
            goals: Vec::new(),
            skills: vec![default_skill()],
            strategy: None,
            strategy_manifest: None,
        };
        let text = render(&context);
        assert!(text.starts_with("Goal workspace (project-scoped):"));
        assert!(text.contains("`.agents/goals/GOAL.md`"));
        assert!(text.contains("approved goal \"Book rooms\" (revision 2)"));
        assert!(text.contains("`.agents/skills/builtin-default/SKILL.md`"));
        assert!(text.contains("Latest plan: plan_1 with 1 patch(es)"));
        assert!(text.contains("Pending goal edit proposals: 1"));
        assert!(text.contains("`goal.proposeEdit`"));
        // Full goal text, skill instructions and patch lists stay on disk or behind tools.
        assert!(!text.contains("very long intent"));
        assert!(!text.contains("Schema-by-schema"));
        assert!(!text.contains("Add reservation schema"));
        assert!(!text.contains("Add availability view"));
        assert!(!text.contains("no overbooking"));
    }

    #[test]
    fn renders_strategy_manifest_routes_docs_and_supporting_skills() {
        let context = GoalContext {
            state: GoalState::default(),
            goal: None,
            skill: default_skill(),
            plan: None,
            proposals: Vec::new(),
            goals: Vec::new(),
            skills: Vec::new(),
            strategy: Some(fnscope_model::feature_pipeline_strategy()),
            strategy_manifest: Some(fnscope_model::default_strategy_manifest_status()),
        };
        let text = render(&context);
        assert!(text.contains("`.agents/strategy.yaml`"));
        assert!(text.contains("built-in default manifest routes apply"));
        assert!(text.contains("Active routes:"), "{text}");
        assert!(text.contains("new_feature -> feature-pipeline"), "{text}");
        assert!(text.contains("docs: GRILL, PRD-TRD, IMPL"), "{text}");
        assert!(text.contains("bug_or_gap -> surgical-change"), "{text}");
        assert!(text.contains("sync docs"), "{text}");
        assert!(
            text.contains("Supporting skills: feature-pipeline, surgical-change."),
            "{text}"
        );
        let mut invalid = context;
        invalid.strategy_manifest = Some(fnscope_model::StrategyManifestStatus {
            source: "project".to_owned(),
            present: true,
            path: Some(fnscope_model::STRATEGY_FILE_PATH.to_owned()),
            valid: false,
            error: Some("schemaVersion must be 1".to_owned()),
            manifest: None,
            resolved_skills: Vec::new(),
            missing_skills: vec!["ghost".to_owned()],
        });
        let invalid_text = render(&invalid);
        assert!(invalid_text.contains("Strategy manifest error"));
        assert!(invalid_text.contains("schemaVersion must be 1"));
        assert!(invalid_text.contains("Missing strategy skills: ghost."));
    }

    #[test]
    fn renders_no_goal_and_no_plan_guidance() {
        let mut skill = default_skill();
        skill.id = "skill_abc".to_owned();
        skill.name = "Domain first".to_owned();
        skill.builtin = false;
        let context = GoalContext {
            state: GoalState::default(),
            goal: None,
            skill,
            plan: None,
            proposals: Vec::new(),
            goals: Vec::new(),
            skills: Vec::new(),
            strategy: None,
            strategy_manifest: None,
        };
        let text = render(&context);
        assert!(text.contains("no approved goal yet"));
        assert!(text.contains("`.agents/skills/domain-first/SKILL.md`"));
        assert!(text.contains("Latest plan: none yet"));
    }
}

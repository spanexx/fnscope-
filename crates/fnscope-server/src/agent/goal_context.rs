//! Prompt block that shows current approved goal, active concept and latest plan.
//!
//! Every engine (built-in, OpenCode, external) receives the same text through
//! the shared turn context, so planning from the goal works identically.

use fnscope_model::GoalContext;

/// Renders the goal workspace block appended to turn context.
pub fn render(context: &GoalContext) -> String {
    let mut out = String::from("Goal workspace:");
    out.push_str(
        "\nRules: plan from the approved goal; you may only propose goal edits with \
goal.proposeEdit and the user must approve them. Store plans with plan.upsert, one ordered patch \
at a time, referencing real schemaIds and draftIds. Follow the active concept instructions.",
    );
    out.push_str("\nActive concept: ");
    out.push_str(&context.concept.id);
    out.push_str(" — ");
    out.push_str(&context.concept.name);
    if !context.concept.description.trim().is_empty() {
        out.push_str(" (");
        out.push_str(context.concept.description.trim());
        out.push(')');
    }
    out.push_str("\nConcept instructions:\n");
    out.push_str(context.concept.instructions.trim());
    out.push('\n');
    match &context.goal {
        Some(goal) => {
            out.push_str(&format!(
                "Active goal {} (revision {}): {}\nIntent: {}\n",
                goal.id, goal.revision, goal.title, goal.intent
            ));
            if !goal.constraints.is_empty() {
                out.push_str("Constraints:\n");
                for constraint in &goal.constraints {
                    out.push_str(&format!("- {constraint}\n"));
                }
            }
        }
        None => {
            out.push_str(
                "No approved goal yet. Ask the user to import or describe one before planning.\n",
            );
        }
    }
    if let Some(plan) = &context.plan {
        out.push_str(&format!(
            "Latest plan {} (concept {}, goal revision {}): {}\n",
            plan.id, plan.concept_id, plan.goal_revision, plan.title
        ));
        if !plan.summary.trim().is_empty() {
            out.push_str(&format!("Plan summary: {}\n", plan.summary.trim()));
        }
        for (index, patch) in plan.patches.iter().enumerate() {
            out.push_str(&format!(
                "Patch {}. [{}] {} — {}\n",
                index + 1,
                patch.status,
                patch.title,
                patch.summary.trim()
            ));
            if !patch.schema_ids.is_empty() {
                out.push_str(&format!("  schemas: {}\n", patch.schema_ids.join(", ")));
            }
            if !patch.draft_ids.is_empty() {
                out.push_str(&format!("  drafts: {}\n", patch.draft_ids.join(", ")));
            }
            if !patch.depends_on.is_empty() {
                out.push_str(&format!("  dependsOn: {}\n", patch.depends_on.join(", ")));
            }
        }
    } else if context.goal.is_some() {
        out.push_str("No plan saved yet for the active goal.\n");
    }
    if !context.proposals.is_empty() {
        out.push_str(&format!(
            "Pending goal edit proposals awaiting user approval ({}):\n",
            context.proposals.len()
        ));
        for revision in &context.proposals {
            out.push_str(&format!(
                "- revision {}: {} — {}\n",
                revision.revision, revision.title, revision.intent
            ));
        }
    }
    if !context.goals.is_empty() {
        out.push_str("Goals in project:\n");
        for goal in &context.goals {
            out.push_str(&format!(
                "- {} ({}): {}\n",
                goal.id, goal.title, goal.intent
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use fnscope_model::{
        default_concept, GoalRecord, GoalRevision, GoalState, PlanPatch, PlanRecord,
    };

    #[test]
    fn renders_goal_concept_patches_and_proposals() {
        let context = GoalContext {
            state: GoalState::default(),
            goal: Some(GoalRecord {
                id: "goal_1".to_owned(),
                title: "Book rooms".to_owned(),
                intent: "Let guests reserve rooms".to_owned(),
                constraints: vec!["no overbooking".to_owned()],
                revision: 1,
                ..GoalRecord::default()
            }),
            concept: default_concept(),
            plan: Some(PlanRecord {
                id: "plan_1".to_owned(),
                goal_id: "goal_1".to_owned(),
                goal_revision: 1,
                concept_id: "builtin-default".to_owned(),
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
                }],
                ..PlanRecord::default()
            }),
            proposals: vec![GoalRevision {
                revision: 2,
                title: "Book rooms".to_owned(),
                intent: "Add availability view".to_owned(),
                status: "proposed".to_owned(),
                author: "agent".to_owned(),
                ..GoalRevision::default()
            }],
            goals: Vec::new(),
            concepts: vec![default_concept()],
        };
        let text = render(&context);
        assert!(text.starts_with("Goal workspace:"));
        assert!(text.contains("Schema-by-schema"));
        assert!(text.contains("Active goal goal_1 (revision 1): Book rooms"));
        assert!(text.contains("Constraints:\n- no overbooking"));
        assert!(text.contains("Latest plan plan_1"));
        assert!(text.contains("Patch 1. [planned] Add reservation schema"));
        assert!(text.contains("schemas: schema_1"));
        assert!(text.contains("drafts: draft_1"));
        assert!(text.contains("Pending goal edit proposals awaiting user approval (1)"));
    }
}

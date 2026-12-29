//! Goal workspace pointer with lines already covered by target sections removed.

use std::collections::HashSet;

/// Goal workspace pointer with lines already covered by a goal/skill target
/// removed.
pub(super) fn goal_pointer_body(
    goal_context: &fnscope_model::GoalContext,
    goal_target_ids: &HashSet<String>,
    skill_target_ids: &HashSet<String>,
    deduped: &mut Vec<String>,
) -> String {
    let body = crate::agent::goal_context::render(goal_context);
    let goal_covered = goal_context
        .goal
        .as_ref()
        .is_some_and(|goal| goal_target_ids.contains(&goal.id));
    let skill_covered = skill_target_ids.contains(&goal_context.skill.id);
    if !goal_covered && !skill_covered {
        return body;
    }
    let mut dropped = 0usize;
    let kept: Vec<&str> = body
        .lines()
        .filter(|line| {
            let line = line.trim_start();
            if goal_covered && line.starts_with("- Goal file:") {
                dropped += 1;
                return false;
            }
            if skill_covered && line.starts_with("- Active skill:") {
                dropped += 1;
                return false;
            }
            true
        })
        .collect();
    if dropped > 0 {
        deduped.push("goal pointer lines already covered by goal/skill targets".to_owned());
    }
    kept.join("\n")
}

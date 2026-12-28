//! Goal and skill context blocks.

use fnscope_model::{skill_folder_slug, SkillRecord, GOAL_FILE_PATH};
use fnscope_store::Store;
use std::path::Path;

use super::clip_chars;

pub(super) fn goal_block(store: &Store, root: &Path, id: &str) -> Result<String, String> {
    let goal = if id.trim().is_empty() {
        let state = store.goal_state(root).map_err(|error| error.to_string())?;
        match state.active_goal_id {
            Some(goal_id) => store
                .get_goal(root, &goal_id)
                .map_err(|error| error.to_string())?,
            None => None,
        }
    } else {
        store
            .get_goal(root, id)
            .map_err(|error| error.to_string())?
    }
    .ok_or_else(|| format!("unknown context target: goal:{id}"))?;
    let mut out = format!(
        "Context target: goal \"{}\" (id {}, revision {}, file `{GOAL_FILE_PATH}`)\nIntent:\n{}\n",
        goal.title,
        goal.id,
        goal.revision,
        clip_chars(&goal.intent, 3_000)
    );
    if !goal.constraints.is_empty() {
        out.push_str("Constraints:\n");
        for constraint in &goal.constraints {
            out.push_str(&format!("- {constraint}\n"));
        }
    }
    Ok(out)
}

pub(super) fn skill_block(store: &Store, root: &Path, id: &str) -> Result<String, String> {
    let skill: SkillRecord = if id.trim().is_empty() {
        let state = store.goal_state(root).map_err(|error| error.to_string())?;
        store
            .get_skill(root, &state.active_skill_id)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "unknown context target: skill:<active>".to_owned())?
    } else {
        store
            .get_skill(root, id)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("unknown context target: skill:{id}"))?
    };
    let slug = skill_folder_slug(&skill);
    Ok(format!(
        "Context target: skill \"{}\" (id {}, file `.agents/skills/{slug}/SKILL.md`)\nDescription: {}\nInstructions:\n{}\n",
        skill.name,
        skill.id,
        skill.description.trim(),
        clip_chars(&skill.instructions, 4_000)
    ))
}

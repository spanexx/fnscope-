//! Resolves a worker profile, skill mix, model/thinking defaults and concurrency cap for spawn.

use std::path::PathBuf;

use fnscope_model::{builtin_skills, skill_folder_slug};
use fnscope_store::{
    EffectiveSkill, EffectiveSkills, WorkerSkillSnapshot, DEFAULT_MAX_CONCURRENT_WORKERS,
};
use serde_json::Value;

use super::super::orchestrator_tools::OrchestratorTools;

/// Resolved spawn settings after merging call arguments with an optional profile.
pub(super) struct SpawnConfig {
    pub kind: String,
    pub profile_id: String,
    pub model: Option<String>,
    pub thinking: Option<String>,
    pub instructions: String,
    pub allowed_tools: Vec<String>,
    pub skills: Vec<WorkerSkillSnapshot>,
    pub max_concurrent: i64,
}

fn text_arg(args: &Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn string_array(value: &Value, key: &str) -> Result<Option<Vec<String>>, String> {
    let Some(raw) = value.get(key) else {
        return Ok(None);
    };
    let Some(items) = raw.as_array() else {
        return Err(format!("{key} must be an array of strings"));
    };
    Ok(Some(
        items
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(str::to_owned)
            .collect(),
    ))
}

/// Builds the role-specific worker prompt suffix from profile instructions and skill snapshots.
pub(super) fn worker_role_context(instructions: &str, skills: &[WorkerSkillSnapshot]) -> String {
    let mut out = String::new();
    if !instructions.trim().is_empty() {
        out.push_str("\n\nWorker profile instructions:\n");
        out.push_str(instructions.trim());
    }
    if !skills.is_empty() {
        out.push_str("\n\nWorker skill mix (effective precedence):\n");
        for skill in skills {
            out.push_str(&format!(
                "- [{}] {}: {}\n",
                skill.source,
                skill.name,
                skill.instructions.trim()
            ));
        }
    }
    out
}

/// Resolves the concurrency cap from a worker's assignment profile, or the default.
pub(super) fn max_concurrent_for_session(store: &fnscope_store::Store, session_id: &str) -> i64 {
    store
        .get_worker_assignment(session_id)
        .ok()
        .flatten()
        .and_then(|assignment| {
            if assignment.profile_id.trim().is_empty() {
                None
            } else {
                store
                    .get_worker_profile(&assignment.profile_id)
                    .ok()
                    .flatten()
            }
        })
        .map(|profile| profile.max_concurrent)
        .unwrap_or(DEFAULT_MAX_CONCURRENT_WORKERS)
        .clamp(1, 16)
}

pub(super) fn resolve(ctx: &OrchestratorTools, args: &Value) -> Result<SpawnConfig, String> {
    let profile = if let Some(reference) = text_arg(args, "profile") {
        Some(
            ctx.store
                .get_worker_profile(&reference)
                .map_err(|error| format!("could not resolve worker profile: {error}"))?
                .ok_or_else(|| format!("unknown worker profile: {reference}"))?,
        )
    } else {
        None
    };
    let kind = text_arg(args, "subagentType")
        .or_else(|| {
            profile
                .as_ref()
                .map(|profile| profile.subagent_type.clone())
        })
        .unwrap_or_else(|| "build".to_owned());
    if !matches!(kind.as_str(), "explore" | "plan" | "build") {
        return Err(format!("unknown subagentType: {kind}"));
    }
    let model = text_arg(args, "model").or_else(|| {
        profile
            .as_ref()
            .map(|profile| profile.model.trim().to_owned())
            .filter(|value| !value.is_empty())
    });
    let thinking = text_arg(args, "thinking").or_else(|| {
        profile
            .as_ref()
            .map(|profile| profile.thinking.trim().to_owned())
            .filter(|value| !value.is_empty())
    });
    let instructions = profile
        .as_ref()
        .map(|profile| profile.instructions.clone())
        .unwrap_or_default();
    let allowed_tools = profile
        .as_ref()
        .map(|profile| profile.allowed_tools.clone())
        .unwrap_or_default();
    let max_concurrent = profile
        .as_ref()
        .map(|profile| profile.max_concurrent)
        .unwrap_or(DEFAULT_MAX_CONCURRENT_WORKERS)
        .clamp(1, 16);
    let skill_refs = match string_array(args, "skills")? {
        Some(explicit) => explicit,
        None => profile
            .as_ref()
            .map(|profile| profile.skills.clone())
            .unwrap_or_default(),
    };
    let skills = resolve_skill_mix(ctx, &skill_refs)?;
    Ok(SpawnConfig {
        kind,
        profile_id: profile.map(|profile| profile.id).unwrap_or_default(),
        model,
        thinking,
        instructions,
        allowed_tools,
        skills,
        max_concurrent,
    })
}

fn resolve_skill_mix(
    ctx: &OrchestratorTools,
    references: &[String],
) -> Result<Vec<WorkerSkillSnapshot>, String> {
    if references.is_empty() {
        return Ok(Vec::new());
    }
    let root = ctx
        .subagent
        .as_ref()
        .map(|runtime| runtime.root.clone())
        .unwrap_or_else(|| PathBuf::from(&ctx.project_scope_id));
    let effective = match ctx.store.effective_skills(&root) {
        Ok(effective) => effective,
        Err(_) => fallback_effective_skills(ctx),
    };
    let mut selected: Vec<WorkerSkillSnapshot> = Vec::new();
    for reference in references {
        let entry = effective.skills.iter().find(|entry| {
            entry.skill.id == *reference
                || skill_folder_slug(&entry.skill) == *reference
                || entry.skill.name.eq_ignore_ascii_case(reference)
        });
        let Some(entry) = entry else {
            return Err(format!("unknown worker skill: {reference}"));
        };
        if selected.iter().any(|skill| skill.id == entry.skill.id) {
            continue;
        }
        selected.push(WorkerSkillSnapshot {
            id: entry.skill.id.clone(),
            name: entry.skill.name.clone(),
            source: entry.source.clone(),
            instructions: entry.skill.instructions.clone(),
        });
    }
    Ok(selected)
}

fn fallback_effective_skills(ctx: &OrchestratorTools) -> EffectiveSkills {
    let mut skills = Vec::new();
    for builtin in builtin_skills() {
        skills.push(EffectiveSkill {
            skill: builtin,
            source: "builtin".to_owned(),
            shadows: Vec::new(),
            source_project_root: None,
            source_skill_id: None,
        });
    }
    for global in ctx.store.list_global_skills().unwrap_or_default() {
        skills.push(EffectiveSkill {
            skill: global,
            source: "global".to_owned(),
            shadows: Vec::new(),
            source_project_root: None,
            source_skill_id: None,
        });
    }
    EffectiveSkills {
        skills,
        conflicts: Vec::new(),
    }
}

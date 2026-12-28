use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex, MutexGuard,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use crate::*;
use anyhow::{anyhow, bail, Context, Result};
use chrono::Utc;
use fnscope_model::{
    builtin_skill, builtin_skills, default_skill, is_builtin_skill_id, skill_folder_slug,
    skill_slug, Annotation, AnnotationAnchor, AnnotationCounts, AnnotationDetail, AnnotationReply,
    BlueprintSnapshot, CallerRef, ChangeBlueprint, ChangeCounts, ChangePatch, DraftFnInput,
    DraftFnRecord, DraftFnStep, EnrichCache, EnrichEntry, ErrorSpec, FnGraph, FnRecord,
    FnSchemaEdge, FunctionSchemaLink, GoalContext, GoalRecord, GoalRevision, GoalState, Parameter,
    PlanPatch, PlanRecord, ProjectBlueprint, Purity, ReturnField, ReturnShape, ScannedMerge,
    SchemaField, SchemaRecord, SchemaRelation, SkillRecord, Step, StepKind, SymbolBreadcrumb,
    TypeDefinition, DEFAULT_SKILL_ID, GOAL_FILE_PATH,
};
use rusqlite::{params, Connection, OptionalExtension};

/// Writes one project skill as `.agents/skills/<slug>/SKILL.md` so coding agents discover it.
pub(crate) fn write_skill_file(project_root: &Path, skill: &SkillRecord) -> Result<()> {
    let slug = skill_folder_slug(skill);
    let directory = project_root.join(".agents").join("skills").join(&slug);
    fs::create_dir_all(&directory)
        .with_context(|| format!("creating skill folder {}", directory.display()))?;
    let description = if skill.description.trim().is_empty() {
        skill.name.trim()
    } else {
        skill.description.trim()
    };
    let description_yaml = serde_json::to_string(description)?;
    let body = format!(
        "---\nname: {slug}\ndescription: {description_yaml}\n---\n\n# {}\n\n{}\n",
        skill.name.trim(),
        skill.instructions.trim()
    );
    let path = directory.join("SKILL.md");
    if fs::read_to_string(&path).ok().as_deref() != Some(body.as_str()) {
        fs::write(&path, body).with_context(|| format!("writing skill file {}", path.display()))?;
    }
    let legacy = skill_slug(&skill.id);
    if legacy != slug {
        remove_skill_folder(project_root, &legacy);
    }
    Ok(())
}

/// Materializes every skill of one project into its `.agents/skills` folder.
pub(crate) fn sync_skill_files(project_root: &Path, skills: &[SkillRecord]) -> Result<()> {
    for skill in skills {
        write_skill_file(project_root, skill)?;
        if !skill.builtin {
            let current = skill_folder_slug(skill);
            let legacy = skill_slug(&skill.id);
            if legacy != current {
                remove_skill_folder(project_root, &legacy);
            }
        }
    }
    Ok(())
}

/// Removes one managed skill folder by slug when it exists.
pub(crate) fn remove_skill_folder(project_root: &Path, slug: &str) {
    let directory = project_root.join(".agents").join("skills").join(slug);
    if directory.is_dir() {
        let _ = fs::remove_dir_all(directory);
    }
}

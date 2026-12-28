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

/// Drops a leading Markdown heading or plain line that only repeats the goal title.
pub(crate) fn goal_intent_body(intent: &str, title: &str) -> String {
    let normalized = intent.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    if let Some(first) = lines.iter().position(|line| !line.trim().is_empty()) {
        let trimmed = lines[first].trim();
        let label = trimmed
            .strip_prefix('#')
            .map(|rest| rest.trim_start_matches('#').trim())
            .unwrap_or(trimmed)
            .trim_matches(&['*', '_', '`', '~'][..])
            .trim();
        if label.eq_ignore_ascii_case(title.trim()) {
            return lines[first + 1..].join("\n").trim().to_owned();
        }
    }
    normalized.trim().to_owned()
}

/// Markdown body written to `.agents/goals/GOAL.md` for the active goal.
pub(crate) fn goal_file_body(goal: &GoalRecord) -> String {
    let mut out = format!("# {}\n", goal.title.trim());
    let body = goal_intent_body(&goal.intent, &goal.title);
    if !body.is_empty() {
        out.push_str(&format!("\n{body}\n"));
    }
    if !goal.constraints.is_empty() {
        out.push_str("\n## Constraints\n");
        for constraint in &goal.constraints {
            out.push_str(&format!("- {}\n", constraint.trim()));
        }
    }
    out
}

/// Syncs `.agents/goals/GOAL.md`: writes the active goal or removes a stale file.
pub(crate) fn write_goal_file(project_root: &Path, goal: Option<&GoalRecord>) -> Result<()> {
    let path = project_root.join(GOAL_FILE_PATH);
    match goal {
        Some(goal) => {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)
                    .with_context(|| format!("creating goal folder {}", parent.display()))?;
            }
            let body = goal_file_body(goal);
            if fs::read_to_string(&path).ok().as_deref() != Some(body.as_str()) {
                fs::write(&path, body)
                    .with_context(|| format!("writing goal file {}", path.display()))?;
            }
        }
        None => {
            if path.exists() {
                fs::remove_file(&path)
                    .with_context(|| format!("removing stale goal file {}", path.display()))?;
            }
        }
    }
    Ok(())
}

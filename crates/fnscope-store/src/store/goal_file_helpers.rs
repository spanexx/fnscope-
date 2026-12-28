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

/// Parses `.agents/goals/GOAL.md` written by hand or by fnscope into goal fields.
///
/// The first non-empty line supplies the title; an optional `## Constraints`
/// section supplies bullet constraints and the remaining prose is the intent.
pub(crate) fn parse_goal_file_markdown(text: &str) -> Option<(String, String, Vec<String>)> {
    let normalized = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    let title_index = lines.iter().position(|line| !line.trim().is_empty())?;
    let title = lines[title_index]
        .trim()
        .trim_start_matches('#')
        .trim()
        .to_owned();
    if title.is_empty() {
        return None;
    }
    let constraints_index =
        lines
            .iter()
            .enumerate()
            .skip(title_index + 1)
            .find_map(|(index, line)| {
                let heading = line.trim().trim_start_matches('#').trim();
                heading.eq_ignore_ascii_case("constraints").then_some(index)
            });
    let intent_end = constraints_index.unwrap_or(lines.len());
    let intent = lines[title_index + 1..intent_end]
        .join("\n")
        .trim()
        .to_owned();
    let intent = if intent.is_empty() {
        title.clone()
    } else {
        intent
    };
    let mut constraints = Vec::new();
    if let Some(index) = constraints_index {
        for line in lines[index + 1..].iter() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if trimmed.starts_with('#') {
                break;
            }
            let item = trimmed
                .trim_start_matches(['-', '*', '+'])
                .trim()
                .to_owned();
            if !item.is_empty() {
                constraints.push(item);
            }
        }
    }
    Some((title, intent, constraints))
}

/// Syncs `.agents/goals/GOAL.md`: writes the active goal or removes a stale file.
///
/// Only files carrying a matching ownership marker may be overwritten or
/// removed. `takeover` lets an explicit goal mutation adopt an unmarked file;
/// read paths pass false so a user-authored goal stays byte-for-byte intact.
pub(crate) fn write_goal_file(
    project_root: &Path,
    goal: Option<&GoalRecord>,
    takeover: bool,
) -> Result<()> {
    let path = project_root.join(GOAL_FILE_PATH);
    let Some(parent) = path.parent() else {
        return Ok(());
    };
    match goal {
        Some(goal) => {
            fs::create_dir_all(parent)
                .with_context(|| format!("creating goal folder {}", parent.display()))?;
            let body = goal_file_body(goal);
            let existing = fs::read_to_string(&path).ok();
            let owned = file_is_owned(parent, "GOAL.md");
            if existing.as_deref() == Some(body.as_str()) {
                // A pre-existing file that happens to match the canonical body is
                // still user-owned until fnscope writes it or the user edits it here.
                if owned || takeover {
                    mark_file_owned(parent, "GOAL.md", &body)?;
                    clear_ignore_marker(parent);
                }
            } else if existing.is_none() || owned || takeover {
                fs::write(&path, &body)
                    .with_context(|| format!("writing goal file {}", path.display()))?;
                mark_file_owned(parent, "GOAL.md", &body)?;
                clear_ignore_marker(parent);
            }
        }
        None => {
            if path.exists() && file_is_owned(parent, "GOAL.md") {
                fs::remove_file(&path)
                    .with_context(|| format!("removing stale goal file {}", path.display()))?;
                clear_owner_marker(parent);
            }
        }
    }
    Ok(())
}

/// Dismisses an unowned GOAL.md after an explicit goal delete so listing does not re-adopt it.
pub(crate) fn ignore_unowned_goal_file(project_root: &Path) -> Result<()> {
    let path = project_root.join(GOAL_FILE_PATH);
    let Some(parent) = path.parent() else {
        return Ok(());
    };
    if path.exists() && !file_is_owned(parent, "GOAL.md") {
        if let Ok(content) = fs::read_to_string(&path) {
            mark_file_ignored(parent, &content)?;
        }
    }
    Ok(())
}

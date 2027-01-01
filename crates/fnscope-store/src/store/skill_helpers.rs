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

/// Hidden marker inside `.agents/skills/<slug>/` preserving archived custom skills.
pub(crate) const ARCHIVED_SKILL_MARKER: &str = ".fnscope-archived";
use rusqlite::{params, Connection, OptionalExtension};

/// Canonical `SKILL.md` text written for one project skill.
pub(crate) fn skill_file_body(skill: &SkillRecord) -> Result<String> {
    let slug = skill_folder_slug(skill);
    let description = if skill.description.trim().is_empty() {
        skill.name.trim()
    } else {
        skill.description.trim()
    };
    let description_yaml = serde_json::to_string(description)?;
    Ok(format!(
        "---\nname: {slug}\ndescription: {description_yaml}\n---\n\n# {}\n\n{}\n",
        skill.name.trim(),
        skill.instructions.trim()
    ))
}

/// Writes one project skill as `.agents/skills/<slug>/SKILL.md` so coding agents discover it.
pub(crate) fn write_skill_file(project_root: &Path, skill: &SkillRecord) -> Result<()> {
    write_skill_file_with(project_root, skill, false)
}

/// Writes one skill file; only an explicit mutation may take over an unmarked file.
pub(crate) fn write_skill_file_with(
    project_root: &Path,
    skill: &SkillRecord,
    takeover: bool,
) -> Result<()> {
    let slug = skill_folder_slug(skill);
    let directory = project_root.join(".agents").join("skills").join(&slug);
    fs::create_dir_all(&directory)
        .with_context(|| format!("creating skill folder {}", directory.display()))?;
    if let Some(asset) = fnscope_model::bundled_skill_asset(&skill.id) {
        write_bundled_asset(&directory, asset, takeover)?;
    } else {
        let body = skill_file_body(skill)?;
        write_owned_text(&directory, "SKILL.md", &body, takeover)?;
    }
    let legacy = skill_slug(&skill.id);
    if legacy != slug {
        remove_skill_folder(project_root, &legacy);
    }
    Ok(())
}

/// Writes one owned Markdown file, preserving unmarked user-authored bytes.
fn write_owned_text(directory: &Path, file_name: &str, text: &str, takeover: bool) -> Result<()> {
    let path = directory.join(file_name);
    let existing = fs::read_to_string(&path).ok();
    let owned = file_is_owned(directory, file_name);
    if existing.as_deref() == Some(text) {
        // Adopted disk files without a marker stay user-owned even when their
        // text already matches the canonical rendering.
        if owned || takeover {
            mark_file_owned(directory, file_name, text)?;
            clear_ignore_marker(directory);
        }
    } else if existing.is_none() || owned || takeover {
        fs::write(&path, text).with_context(|| format!("writing skill file {}", path.display()))?;
        mark_file_owned(directory, file_name, text)?;
        clear_ignore_marker(directory);
    }
    Ok(())
}

/// Writes a bundled built-in skill's exact `SKILL.md` plus companion files.
fn write_bundled_asset(
    directory: &Path,
    asset: &fnscope_model::BundledSkillAsset,
    takeover: bool,
) -> Result<()> {
    let skill_file = asset
        .files
        .iter()
        .find(|file| file.path == "SKILL.md")
        .ok_or_else(|| anyhow!("bundled skill {} has no SKILL.md", asset.slug))?;
    let body = std::str::from_utf8(skill_file.bytes)
        .with_context(|| format!("bundled skill {} SKILL.md is not UTF-8", asset.slug))?;
    write_owned_text(directory, "SKILL.md", body, takeover)?;
    let owned = file_is_owned(directory, "SKILL.md");
    for file in asset.files.iter().filter(|file| file.path != "SKILL.md") {
        let target = directory.join(file.path);
        let existing = fs::read(&target).ok();
        if existing.as_deref() == Some(file.bytes) {
            continue;
        }
        if existing.is_none() || owned || takeover {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)
                    .with_context(|| format!("creating skill folder {}", parent.display()))?;
            }
            fs::write(&target, file.bytes)
                .with_context(|| format!("writing skill file {}", target.display()))?;
        }
    }
    Ok(())
}

/// Writes the hidden archive marker beside an affected custom skill, keeping its files.
pub(crate) fn mark_skill_folder_archived(project_root: &Path, skill: &SkillRecord) -> Result<()> {
    for slug in skill_disk_slugs(project_root, skill) {
        let directory = project_root.join(".agents").join("skills").join(&slug);
        if directory.is_dir() {
            let marker = directory.join(ARCHIVED_SKILL_MARKER);
            fs::write(&marker, b"archived by strategy replacement\n").with_context(|| {
                format!("marking archived skill folder {}", directory.display())
            })?;
        }
    }
    Ok(())
}

/// Removes one skill folder by slug when it exists (explicit rename/delete only).
pub(crate) fn remove_skill_folder(project_root: &Path, slug: &str) {
    let directory = project_root.join(".agents").join("skills").join(slug);
    if directory.is_dir() {
        let _ = fs::remove_dir_all(directory);
    }
}

/// Disk folder names a skill can occupy, including a preserved non-slug adopted folder.
pub(crate) fn skill_disk_slugs(project_root: &Path, skill: &SkillRecord) -> Vec<String> {
    let mut slugs = vec![skill_folder_slug(skill)];
    let raw = skill.name.trim();
    if !raw.is_empty()
        && raw != slugs[0]
        && !raw.contains('/')
        && !raw.contains('\\')
        && project_root
            .join(".agents")
            .join("skills")
            .join(raw)
            .is_dir()
    {
        slugs.push(raw.to_owned());
    }
    slugs
}

/// Parses a hand-authored `SKILL.md` (frontmatter plus Markdown body) into skill fields.
///
/// The returned name is chosen so `skill_folder_slug` maps back to `folder_slug`,
/// keeping an adopted folder in place instead of renaming it on first sync.
pub(crate) fn parse_skill_markdown(
    text: &str,
    folder_slug: &str,
) -> Option<(String, String, String)> {
    let normalized = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let mut name = String::new();
    let mut description = String::new();
    let body;
    if let Some(rest) = normalized.strip_prefix("---\n") {
        let mut lines = rest.lines();
        let mut frontmatter = Vec::new();
        let mut closed = false;
        let mut consumed = 0usize;
        for line in lines.by_ref() {
            consumed += line.len() + 1;
            if line.trim() == "---" {
                closed = true;
                break;
            }
            frontmatter.push(line);
        }
        if !closed {
            return None;
        }
        for line in frontmatter {
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            let value = value.trim();
            let value = serde_json::from_str::<String>(value).unwrap_or_else(|_| value.to_owned());
            match key.trim().to_ascii_lowercase().as_str() {
                "name" => name = value.trim().to_owned(),
                "description" => description = value.trim().to_owned(),
                _ => {}
            }
        }
        body = rest.get(consumed..).unwrap_or("").trim().to_owned();
    } else {
        body = normalized.trim().to_owned();
    }
    let (heading, instructions) = match body.split_once('\n') {
        Some((first, rest)) if first.trim_start().starts_with("# ") => (
            first.trim().trim_start_matches('#').trim().to_owned(),
            rest.trim().to_owned(),
        ),
        _ => (String::new(), body.clone()),
    };
    if name.trim().is_empty() {
        name = heading.clone();
    }
    let candidate = SkillRecord {
        id: String::new(),
        name: name.trim().to_owned(),
        ..SkillRecord::default()
    };
    if name.trim().is_empty() || skill_folder_slug(&candidate) != folder_slug {
        name = folder_slug.to_owned();
    }
    let instructions = if instructions.trim().is_empty() {
        body.trim().to_owned()
    } else {
        instructions.trim().to_owned()
    };
    if name.trim().is_empty() || instructions.trim().is_empty() {
        return None;
    }
    Some((
        name.trim().to_owned(),
        description.trim().to_owned(),
        instructions,
    ))
}

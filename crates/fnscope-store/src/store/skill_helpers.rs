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
    let body = skill_file_body(skill)?;
    let path = directory.join("SKILL.md");
    let existing = fs::read_to_string(&path).ok();
    let owned = file_is_owned(&directory, "SKILL.md");
    if existing.as_deref() == Some(body.as_str()) {
        // Adopted disk files without a marker stay user-owned even when their
        // text already matches the canonical rendering.
        if owned || takeover {
            mark_file_owned(&directory, "SKILL.md", &body)?;
            clear_ignore_marker(&directory);
        }
    } else if existing.is_none() || owned || takeover {
        fs::write(&path, &body)
            .with_context(|| format!("writing skill file {}", path.display()))?;
        mark_file_owned(&directory, "SKILL.md", &body)?;
        clear_ignore_marker(&directory);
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
        write_skill_file_with(project_root, skill, false)?;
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

/// Removes one managed skill folder by slug when it exists (legacy id folders only).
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

/// Dismisses an unowned skill folder after an explicit delete so listing does not re-adopt it.
pub(crate) fn ignore_unowned_skill_folder(project_root: &Path, slug: &str) -> Result<()> {
    let directory = project_root.join(".agents").join("skills").join(slug);
    if !directory.is_dir() || file_is_owned(&directory, "SKILL.md") {
        return Ok(());
    }
    if let Ok(content) = fs::read_to_string(directory.join("SKILL.md")) {
        mark_file_ignored(&directory, &content)?;
    }
    Ok(())
}

/// Removes a skill folder only when its ownership marker proves fnscope wrote it.
pub(crate) fn remove_owned_skill_folder(project_root: &Path, slug: &str) {
    let directory = project_root.join(".agents").join("skills").join(slug);
    if !directory.is_dir() {
        return;
    }
    let marker_exists = owner_marker_path(&directory).exists();
    let skill_missing = !directory.join("SKILL.md").exists();
    if file_is_owned(&directory, "SKILL.md") || (marker_exists && skill_missing) {
        let _ = fs::remove_dir_all(directory);
    }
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

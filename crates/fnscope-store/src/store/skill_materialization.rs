//! Explicit skill materialization and cleanup of fnscope-owned builtin folders.

use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::*;
use anyhow::Result;
use fnscope_model::{builtin_skills, bundled_skill_asset, skill_folder_slug, SkillRecord};

impl Store {
    /// Explicitly writes only the selected skill to disk; reads never call this.
    pub fn materialize_skill(&self, root: &Path, skill_id: &str) -> Result<Option<SkillRecord>> {
        let Some(skill) = self.get_skill(root, skill_id)? else {
            return Ok(None);
        };
        let project_root = PathBuf::from(canonical_root(root)?);
        write_skill_file(&project_root, &skill)?;
        Ok(Some(skill))
    }

    /// Removes fnscope-owned materialized builtin files while preserving user-edited files.
    pub fn cleanup_materialized_builtin_skills(&self, root: &Path) -> Result<Vec<String>> {
        let project_root = PathBuf::from(canonical_root(root)?);
        Ok(cleanup_builtin_skill_files(&project_root))
    }
}

/// Cleans builtin skill folders only when the folder marker proves fnscope owns SKILL.md.
fn cleanup_builtin_skill_files(project_root: &Path) -> Vec<String> {
    let mut cleaned = Vec::new();
    for skill in builtin_skills() {
        let slug = skill_folder_slug(&skill);
        let directory = project_root.join(".agents").join("skills").join(&slug);
        if !directory.is_dir() || !file_is_owned(&directory, "SKILL.md") {
            continue;
        }
        let mut removed_any = false;
        if let Some(asset) = bundled_skill_asset(&skill.id) {
            for file in asset.files.iter().filter(|file| file.path != "SKILL.md") {
                let target = directory.join(file.path);
                if fs::read(&target).ok().as_deref() == Some(file.bytes)
                    && fs::remove_file(&target).is_ok()
                {
                    removed_any = true;
                }
            }
        }
        if fs::remove_file(directory.join("SKILL.md")).is_ok() {
            removed_any = true;
        }
        clear_owner_marker(&directory);
        remove_empty_dirs(&directory);
        if removed_any {
            cleaned.push(skill.id);
        }
    }
    cleaned
}

/// Removes empty subdirectories deepest-first; a folder holding user files stays in place.
fn remove_empty_dirs(directory: &Path) {
    if let Ok(entries) = fs::read_dir(directory) {
        for entry in entries.flatten() {
            let path = entry.path();
            if let Ok(meta) = fs::symlink_metadata(&path) {
                if meta.is_dir() {
                    remove_empty_dirs(&path);
                }
            }
        }
    }
    let _ = fs::remove_dir(directory);
}

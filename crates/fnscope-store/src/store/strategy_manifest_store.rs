//! `.agents/strategy.yaml` persistence, strict validation, skill resolution and
//! non-destructive archival of custom skills displaced by strategy replacement.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use crate::*;
use anyhow::{anyhow, bail, Context, Result};
use chrono::Utc;
use fnscope_model::{
    builtin_skill, default_strategy_manifest, default_strategy_manifest_status,
    is_builtin_skill_id, is_builtin_strategy_id, parse_strategy_manifest, skill_folder_slug,
    GoalState, SkillRecord, StrategyDetachOutcome, StrategyManifest, StrategyManifestStatus,
    StrategySaveOutcome, StrategySkillBinding, DEFAULT_SKILL_ID, DEFAULT_STRATEGY_ID,
    DEFAULT_STRATEGY_MANIFEST_ID, STRATEGY_FILE_PATH,
};

impl Store {
    /// Reads the active manifest status; absent file yields the valid default manifest.
    pub fn strategy_manifest_status(&self, root: &Path) -> Result<StrategyManifestStatus> {
        self.manifest_status_for(root, true)
    }

    /// Validates candidate YAML without writing `.agents/strategy.yaml`.
    pub fn validate_strategy_manifest_yaml(
        &self,
        root: &Path,
        yaml: &str,
    ) -> Result<StrategyManifestStatus> {
        let canonical = canonical_root(root)?;
        let root_path = Path::new(&canonical);
        let _ = self.reconcile_skill_files(root_path)?;
        let present = root_path.join(STRATEGY_FILE_PATH).exists();
        match parse_strategy_manifest(yaml) {
            Err(error) => Ok(invalid_manifest_status(present, error)),
            Ok(manifest) => self.status_for_manifest(root_path, &manifest, present),
        }
    }

    /// Validates and writes `.agents/strategy.yaml`, archives displaced custom skills
    /// and applies the documented active-strategy precedence.
    pub fn save_strategy_manifest(&self, root: &Path, yaml: &str) -> Result<StrategySaveOutcome> {
        let canonical = canonical_root(root)?;
        let root_path = Path::new(&canonical);
        let _ = self.reconcile_skill_files(root_path)?;
        let manifest = parse_strategy_manifest(yaml).map_err(|error| anyhow!(error))?;
        let validation = self.status_for_manifest(root_path, &manifest, true)?;
        if !validation.valid {
            bail!(
                "{}",
                validation
                    .error
                    .unwrap_or_else(|| "invalid strategy manifest".to_owned())
            );
        }
        let path = root_path.join(STRATEGY_FILE_PATH);
        let old_text = fs::read_to_string(&path).ok();
        let old_existed = path.exists();
        let old_manifest = old_text
            .as_deref()
            .and_then(|text| parse_strategy_manifest(text).ok());
        let mut content = yaml.replace("\r\n", "\n");
        if !content.ends_with('\n') {
            content.push('\n');
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("creating strategy folder {}", parent.display()))?;
        }
        fs::write(&path, content)
            .with_context(|| format!("writing strategy manifest {}", path.display()))?;
        let archived_skills =
            self.archive_skills_not_in_new(root_path, old_manifest.as_ref(), Some(&manifest))?;
        let (current, explicit) = {
            let connection = self.lock();
            let project_id = Self::project_id_in(&connection, root_path)?;
            Self::load_goal_state_with_explicit(&connection, project_id)?
        };
        let old_id = old_manifest.as_ref().map(|item| item.id.as_str());
        let keep_explicit = explicit
            && old_id != Some(current.active_strategy_id.as_str())
            && self.strategy_choice_known(root_path, &current.active_strategy_id, Some(&manifest));
        let chosen = if keep_explicit {
            current.active_strategy_id.clone()
        } else {
            manifest.id.clone()
        };
        let state = self.write_active_strategy(root_path, &chosen, keep_explicit)?;
        let status = self.manifest_status_for(root_path, false)?;
        let effective = self.effective_goal_state_for(root_path, state, keep_explicit)?;
        Ok(StrategySaveOutcome {
            manifest: status,
            state: effective,
            archived_skills,
            replaced: old_existed,
        })
    }

    /// Removes `.agents/strategy.yaml`, archives displaced custom skills and falls back
    /// to the built-in default strategy.
    pub fn detach_strategy_manifest(&self, root: &Path) -> Result<StrategyDetachOutcome> {
        let canonical = canonical_root(root)?;
        let root_path = Path::new(&canonical);
        let path = root_path.join(STRATEGY_FILE_PATH);
        let old_text = fs::read_to_string(&path).ok();
        let detached = path.exists();
        let old_manifest = old_text
            .as_deref()
            .and_then(|text| parse_strategy_manifest(text).ok());
        if detached {
            fs::remove_file(&path)
                .with_context(|| format!("removing strategy manifest {}", path.display()))?;
        }
        let default_manifest = default_strategy_manifest();
        let archived_skills = self.archive_skills_not_in_new(
            root_path,
            old_manifest.as_ref(),
            Some(&default_manifest),
        )?;
        let state = self.write_active_strategy(root_path, DEFAULT_STRATEGY_ID, false)?;
        let manifest = self.manifest_status_for(root_path, false)?;
        Ok(StrategyDetachOutcome {
            detached,
            manifest,
            state,
            archived_skills,
        })
    }

    /// Resolves the manifest status without requiring the caller to hold a lock.
    pub(crate) fn manifest_status_for(
        &self,
        root: &Path,
        reconcile: bool,
    ) -> Result<StrategyManifestStatus> {
        let canonical = canonical_root(root)?;
        let root_path = Path::new(&canonical);
        if reconcile {
            let _ = self.reconcile_skill_files(root_path)?;
        }
        let path = root_path.join(STRATEGY_FILE_PATH);
        if !path.exists() {
            return Ok(default_strategy_manifest_status());
        }
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => {
                return Ok(invalid_manifest_status(
                    true,
                    format!("could not read {STRATEGY_FILE_PATH}: {error}"),
                ))
            }
        };
        match parse_strategy_manifest(&text) {
            Err(error) => Ok(invalid_manifest_status(true, error)),
            Ok(manifest) => self.status_for_manifest(root_path, &manifest, true),
        }
    }

    /// Applies the active-strategy precedence: a valid project manifest auto-activates
    /// unless the user explicitly selected another known strategy.
    pub(crate) fn effective_goal_state_for(
        &self,
        root: &Path,
        mut state: GoalState,
        explicit: bool,
    ) -> Result<GoalState> {
        let status = self.manifest_status_for(root, false)?;
        let manifest_id = (status.source == "project" && status.valid)
            .then(|| status.manifest.as_ref().map(|manifest| manifest.id.clone()))
            .flatten();
        let stored = state.active_strategy_id.trim().to_owned();
        let legacy = legacy_strategy_ids(root);
        let known = is_builtin_strategy_id(&stored)
            || legacy.iter().any(|id| id == &stored)
            || manifest_id.as_deref() == Some(stored.as_str());
        if !explicit {
            if let Some(id) = manifest_id {
                state.active_strategy_id = id;
            } else if !known || stored.is_empty() {
                state.active_strategy_id = DEFAULT_STRATEGY_ID.to_owned();
            }
        } else if stored.is_empty() || !known {
            state.active_strategy_id =
                manifest_id.unwrap_or_else(|| DEFAULT_STRATEGY_ID.to_owned());
        }
        Ok(state)
    }

    /// Resolves one parsed manifest into status + skill availability bindings.
    fn status_for_manifest(
        &self,
        root: &Path,
        manifest: &StrategyManifest,
        present: bool,
    ) -> Result<StrategyManifestStatus> {
        let rows = self.active_custom_rows(root)?;
        let global_rows = self.list_global_skills()?;
        let mut resolved_skills = Vec::new();
        let mut missing_skills = Vec::new();
        for slug in manifest.referenced_skills() {
            if is_builtin_skill_id(&slug) {
                if let Some(skill) = builtin_skill(&slug) {
                    resolved_skills.push(StrategySkillBinding {
                        slug,
                        skill_id: skill.id,
                        name: skill.name,
                        source: "builtin".to_owned(),
                        available: true,
                    });
                    continue;
                }
            }
            if let Some(skill) = rows.iter().find(|skill| {
                let candidate = SkillRecord {
                    id: skill.id.clone(),
                    name: skill.name.clone(),
                    builtin: false,
                    ..SkillRecord::default()
                };
                skill_folder_slug(&candidate) == slug
            }) {
                resolved_skills.push(StrategySkillBinding {
                    slug,
                    skill_id: skill.id.clone(),
                    name: skill.name.clone(),
                    source: "project".to_owned(),
                    available: true,
                });
                continue;
            }
            if let Some(skill) = global_rows.iter().find(|skill| {
                let candidate = SkillRecord {
                    id: skill.id.clone(),
                    name: skill.name.clone(),
                    builtin: false,
                    ..SkillRecord::default()
                };
                skill_folder_slug(&candidate) == slug
            }) {
                resolved_skills.push(StrategySkillBinding {
                    slug,
                    skill_id: skill.id.clone(),
                    name: skill.name.clone(),
                    source: "global".to_owned(),
                    available: true,
                });
                continue;
            }
            missing_skills.push(slug.clone());
            resolved_skills.push(StrategySkillBinding {
                slug,
                skill_id: String::new(),
                name: String::new(),
                source: "missing".to_owned(),
                available: false,
            });
        }
        let mut error = self.manifest_id_error(root, manifest);
        if !missing_skills.is_empty() {
            let missing = format!(
                "strategy manifest references missing or archived skill(s): {}",
                missing_skills.join(", ")
            );
            error = Some(match error {
                Some(existing) => format!("{existing}; {missing}"),
                None => missing,
            });
        }
        Ok(StrategyManifestStatus {
            source: "project".to_owned(),
            present,
            path: Some(STRATEGY_FILE_PATH.to_owned()),
            valid: error.is_none(),
            error,
            manifest: Some(manifest.clone()),
            resolved_skills,
            missing_skills,
        })
    }

    /// Rejects manifest ids reserved for builtins, the default or legacy JSON files.
    fn manifest_id_error(&self, root: &Path, manifest: &StrategyManifest) -> Option<String> {
        if is_builtin_strategy_id(&manifest.id) || manifest.id == DEFAULT_STRATEGY_MANIFEST_ID {
            return Some(format!(
                "strategy manifest id `{}` is reserved for a built-in strategy",
                manifest.id
            ));
        }
        let legacy = root
            .join(".agents")
            .join("strategies")
            .join(format!("{}.json", manifest.id));
        if legacy.is_file() {
            return Some(format!(
                "strategy id `{}` is already used by legacy .agents/strategies/{}.json",
                manifest.id, manifest.id
            ));
        }
        None
    }

    /// Active custom skill rows for manifest resolution (archived rows excluded).
    fn active_custom_rows(&self, root: &Path) -> Result<Vec<SkillRecord>> {
        let connection = self.lock();
        let Ok(project_id) = Self::project_id_in(&connection, root) else {
            return Ok(Vec::new());
        };
        skill_rows_in(&connection, project_id, Some(false))
    }

    /// True when an explicit strategy choice still names a known strategy.
    fn strategy_choice_known(
        &self,
        root: &Path,
        id: &str,
        manifest: Option<&StrategyManifest>,
    ) -> bool {
        is_builtin_strategy_id(id)
            || legacy_strategy_ids(root).iter().any(|item| item == id)
            || manifest.is_some_and(|manifest| manifest.id == id)
    }

    /// Persists the active strategy pointer with an explicit-choice flag.
    pub(crate) fn write_active_strategy(
        &self,
        root: &Path,
        strategy_id: &str,
        explicit: bool,
    ) -> Result<GoalState> {
        let now = Utc::now().to_rfc3339();
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let project_id = Self::project_id_in(&transaction, root)?;
        let mut state = Self::load_goal_state(&transaction, project_id)?;
        state.active_strategy_id = strategy_id.to_owned();
        Self::write_goal_state_with_explicit(&transaction, project_id, &state, explicit, &now)?;
        transaction.commit()?;
        Ok(state)
    }

    /// Archives active custom skills referenced by the old manifest and dropped by the new.
    fn archive_skills_not_in_new(
        &self,
        root: &Path,
        old: Option<&StrategyManifest>,
        new: Option<&StrategyManifest>,
    ) -> Result<Vec<SkillRecord>> {
        let Some(old) = old else {
            return Ok(Vec::new());
        };
        let old_refs: BTreeSet<String> = old.referenced_skills().into_iter().collect();
        let new_refs: BTreeSet<String> = new
            .map(|manifest| manifest.referenced_skills().into_iter().collect())
            .unwrap_or_default();
        if old_refs.is_empty() {
            return Ok(Vec::new());
        }
        let _ = self.reconcile_skill_files(root)?;
        let candidates: Vec<SkillRecord> = {
            let connection = self.lock();
            let project_id = Self::project_id_in(&connection, root)?;
            skill_rows_in(&connection, project_id, Some(false))?
                .into_iter()
                .filter(|skill| {
                    let candidate = SkillRecord {
                        id: skill.id.clone(),
                        name: skill.name.clone(),
                        builtin: false,
                        ..SkillRecord::default()
                    };
                    let slug = skill_folder_slug(&candidate);
                    old_refs.contains(&slug) && !new_refs.contains(&slug)
                })
                .collect()
        };
        if candidates.is_empty() {
            return Ok(Vec::new());
        }
        for skill in &candidates {
            mark_skill_folder_archived(root, skill)?;
        }
        let now = Utc::now().to_rfc3339();
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let project_id = Self::project_id_in(&transaction, root)?;
        let mut state = Self::load_goal_state(&transaction, project_id)?;
        let mut archived = Vec::new();
        let mut reset_active = false;
        for mut skill in candidates {
            set_skill_archived_in(&transaction, project_id, &skill.id, &now)?;
            if state.active_skill_id == skill.id {
                state.active_skill_id = DEFAULT_SKILL_ID.to_owned();
                reset_active = true;
            }
            skill.archived = true;
            skill.updated_at = now.clone();
            archived.push(skill);
        }
        if reset_active {
            Self::write_goal_state(&transaction, project_id, &state, &now)?;
        }
        transaction.commit()?;
        Ok(archived)
    }
}

/// Invalid manifest status retaining the project source and error text.
fn invalid_manifest_status(present: bool, error: String) -> StrategyManifestStatus {
    StrategyManifestStatus {
        source: "project".to_owned(),
        present,
        path: Some(STRATEGY_FILE_PATH.to_owned()),
        valid: false,
        error: Some(error),
        manifest: None,
        resolved_skills: Vec::new(),
        missing_skills: Vec::new(),
    }
}

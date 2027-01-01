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

impl Store {
    /// Returns the project's effective active goal, skill and strategy pointers.
    pub fn goal_state(&self, root: &Path) -> Result<GoalState> {
        let _ = self.reconcile_goal_file(root)?;
        let _ = self.reconcile_skill_files(root)?;
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let (state, explicit) = Self::load_goal_state_with_explicit(&connection, project_id)?;
        drop(connection);
        self.effective_goal_state_for(root, state, explicit)
    }

    /// Updates active goal/skill pointers; `Some("")` clears the active goal.
    pub fn set_goal_state(
        &self,
        root: &Path,
        active_goal_id: Option<&str>,
        active_skill_id: Option<&str>,
    ) -> Result<GoalState> {
        let project_root = PathBuf::from(canonical_root(root)?);
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let project_id = Self::project_id_in(&tx, root)?;
        let (mut state, explicit) = Self::load_goal_state_with_explicit(&tx, project_id)?;
        let mut goal_disk_change: Option<Option<GoalRecord>> = None;
        if let Some(goal_id) = active_goal_id {
            let goal_id = goal_id.trim();
            if goal_id.is_empty() {
                state.active_goal_id = None;
                goal_disk_change = Some(None);
            } else {
                let goal = Self::load_goal(&tx, project_id, goal_id)?
                    .ok_or_else(|| anyhow!("unknown goal: {goal_id}"))?;
                state.active_goal_id = Some(goal_id.to_owned());
                goal_disk_change = Some(Some(goal));
            }
        }
        if let Some(skill_id) = active_skill_id {
            let skill_id = skill_id.trim();
            let resolved = if skill_id.is_empty() {
                Some(DEFAULT_SKILL_ID.to_owned())
            } else {
                active_skill_id_in(&tx, project_id, skill_id)?
            };
            let Some(resolved) = resolved else {
                bail!("unknown or archived skill: {skill_id}");
            };
            state.active_skill_id = resolved;
        }
        if let Some(goal) = &goal_disk_change {
            write_goal_file(&project_root, goal.as_ref(), true)?;
        }
        let now = Utc::now().to_rfc3339();
        Self::write_goal_state(&tx, project_id, &state, &now)?;
        tx.commit()?;
        drop(connection);
        self.effective_goal_state_for(root, state, explicit)
    }

    /// Atomically updates active goal/skill/strategy pointers, validating the strategy first.
    pub fn set_goal_state_with_strategy(
        &self,
        root: &Path,
        active_goal_id: Option<&str>,
        active_skill_id: Option<&str>,
        active_strategy_id: Option<&str>,
    ) -> Result<GoalState> {
        let strategy_choice = match active_strategy_id {
            Some(value) => {
                let id = value.trim();
                if id.is_empty() {
                    Some((fnscope_model::DEFAULT_STRATEGY_ID.to_owned(), false))
                } else {
                    if !self.strategy_known(root, id) {
                        bail!("unknown execution strategy: {id}");
                    }
                    Some((id.to_owned(), true))
                }
            }
            None => None,
        };
        let project_root = PathBuf::from(canonical_root(root)?);
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let project_id = Self::project_id_in(&tx, root)?;
        let (mut state, stored_explicit) = Self::load_goal_state_with_explicit(&tx, project_id)?;
        let mut goal_disk_change: Option<Option<GoalRecord>> = None;
        if let Some(goal_id) = active_goal_id {
            let goal_id = goal_id.trim();
            if goal_id.is_empty() {
                state.active_goal_id = None;
                goal_disk_change = Some(None);
            } else {
                let goal = Self::load_goal(&tx, project_id, goal_id)?
                    .ok_or_else(|| anyhow!("unknown goal: {goal_id}"))?;
                state.active_goal_id = Some(goal_id.to_owned());
                goal_disk_change = Some(Some(goal));
            }
        }
        if let Some(skill_id) = active_skill_id {
            let skill_id = skill_id.trim();
            let resolved = if skill_id.is_empty() {
                Some(DEFAULT_SKILL_ID.to_owned())
            } else {
                active_skill_id_in(&tx, project_id, skill_id)?
            };
            let Some(resolved) = resolved else {
                bail!("unknown or archived skill: {skill_id}");
            };
            state.active_skill_id = resolved;
        }
        let explicit = match &strategy_choice {
            Some((strategy, explicit)) => {
                state.active_strategy_id = strategy.clone();
                *explicit
            }
            None => stored_explicit,
        };
        if let Some(goal) = &goal_disk_change {
            write_goal_file(&project_root, goal.as_ref(), true)?;
        }
        let now = Utc::now().to_rfc3339();
        if strategy_choice.is_some() {
            Self::write_goal_state_with_explicit(&tx, project_id, &state, explicit, &now)?;
        } else {
            Self::write_goal_state(&tx, project_id, &state, &now)?;
        }
        tx.commit()?;
        drop(connection);
        self.effective_goal_state_for(root, state, explicit)
    }

    /// Materializes the active approved goal at `.agents/goals/GOAL.md` for agents to read.
    pub fn sync_goal_file(&self, root: &Path) -> Result<()> {
        self.sync_goal_file_with(root, true)
    }

    /// Syncs the goal file, optionally allowing an explicit mutation to adopt an unmarked file.
    pub(crate) fn sync_goal_file_with(&self, root: &Path, takeover: bool) -> Result<()> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let state = Self::load_goal_state(&connection, project_id)?;
        let goal = match state.active_goal_id.as_deref() {
            Some(goal_id) => Self::load_goal(&connection, project_id, goal_id)?,
            None => None,
        };
        drop(connection);
        write_goal_file(Path::new(&canonical_root(root)?), goal.as_ref(), takeover)
    }

    /// Assembles the active goal, skill, latest plan and proposals for prompt injection.
    pub fn goal_context(&self, root: &Path) -> Result<GoalContext> {
        let state = self.goal_state(root)?;
        let goals = self.list_goals(root)?;
        let skills = self.list_skills(root)?;
        let goal = match &state.active_goal_id {
            Some(id) => self.get_goal(root, id)?,
            None => None,
        };
        let skill = skills
            .iter()
            .find(|skill| skill.id == state.active_skill_id && !skill.archived)
            .cloned()
            .unwrap_or_else(default_skill);
        let strategy = self
            .get_execution_strategy(root, &state.active_strategy_id)
            .ok()
            .flatten();
        let strategy_manifest = self.strategy_manifest_status(root).ok();
        let mut goal_context = GoalContext {
            state,
            goal,
            skill,
            plan: None,
            proposals: Vec::new(),
            goals,
            skills,
            strategy,
            strategy_manifest,
        };
        if let Some(goal) = &goal_context.goal {
            goal_context.proposals = self
                .goal_revisions(root, &goal.id)?
                .into_iter()
                .filter(|revision| revision.status == "proposed")
                .collect();
            goal_context.plan = self.plans_for_goal(root, &goal.id)?.pop();
        }
        Ok(goal_context)
    }
}

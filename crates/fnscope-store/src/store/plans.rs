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
    /// Lists every plan in the project.
    pub fn list_plans(&self, root: &Path) -> Result<Vec<PlanRecord>> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let mut statement = connection.prepare(
            "SELECT id FROM plans WHERE project_id = ?1 ORDER BY created_at ASC, id ASC",
        )?;
        let ids = statement
            .query_map([project_id], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut plans = Vec::new();
        for id in ids {
            if let Some(plan) = Self::load_plan(&connection, project_id, &id)? {
                plans.push(plan);
            }
        }
        Ok(plans)
    }

    /// Lists plans for one goal, oldest update first so the last item is the latest plan.
    pub fn plans_for_goal(&self, root: &Path, goal_id: &str) -> Result<Vec<PlanRecord>> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let mut statement = connection.prepare(
            "SELECT id FROM plans WHERE project_id = ?1 AND goal_id = ?2
             ORDER BY updated_at ASC, id ASC",
        )?;
        let ids = statement
            .query_map(params![project_id, goal_id], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut plans = Vec::new();
        for id in ids {
            if let Some(plan) = Self::load_plan(&connection, project_id, &id)? {
                plans.push(plan);
            }
        }
        Ok(plans)
    }

    /// Reads one plan by id.
    pub fn get_plan(&self, root: &Path, plan_id: &str) -> Result<Option<PlanRecord>> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        Self::load_plan(&connection, project_id, plan_id)
    }

    /// Creates or replaces a plan after validating goal, skill, strategy route and patch references.
    pub fn save_plan(&self, root: &Path, plan: &PlanRecord) -> Result<PlanRecord> {
        let active_state = self.goal_state(root)?;
        let active_strategy =
            self.get_execution_strategy(root, &active_state.active_strategy_id)?;
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let project_id = Self::project_id_in(&tx, root)?;
        let state = Self::load_goal_state(&tx, project_id)?;
        let goal_id = if plan.goal_id.trim().is_empty() {
            state
                .active_goal_id
                .clone()
                .ok_or_else(|| anyhow!("goalId is required; import a goal first"))?
        } else {
            plan.goal_id.trim().to_owned()
        };
        let goal = Self::load_goal(&tx, project_id, &goal_id)?
            .ok_or_else(|| anyhow!("unknown goal: {goal_id}"))?;
        let strategy_rules = active_strategy.as_ref().filter(|strategy| {
            !strategy.routes.is_empty() || !strategy.supporting_skills.is_empty()
        });
        let raw_skill = if plan.skill_id.trim().is_empty() {
            strategy_rules
                .and_then(|strategy| {
                    let skill = strategy.routes.new_feature.skill.trim();
                    (!skill.is_empty()).then(|| skill.to_owned())
                })
                .unwrap_or_else(|| state.active_skill_id.clone())
        } else {
            plan.skill_id.trim().to_owned()
        };
        let skill_id = if let Some(strategy) = strategy_rules {
            let mut allowed_slugs: Vec<String> = Vec::new();
            for (_, route) in strategy.routes.entries() {
                let slug = route.skill.trim();
                if !slug.is_empty() && !allowed_slugs.iter().any(|item| item == slug) {
                    allowed_slugs.push(slug.to_owned());
                }
            }
            for slug in &strategy.supporting_skills {
                let slug = slug.trim();
                if !slug.is_empty() && !allowed_slugs.iter().any(|item| item == slug) {
                    allowed_slugs.push(slug.to_owned());
                }
            }
            let mut allowed_ids = BTreeSet::new();
            for slug in &allowed_slugs {
                if let Some(skill) = find_skill_in(&tx, project_id, slug, true, false)? {
                    allowed_ids.insert(skill.id);
                }
            }
            let resolved = find_skill_in(&tx, project_id, &raw_skill, true, false)?;
            let allowed = resolved
                .as_ref()
                .is_some_and(|skill| allowed_ids.contains(&skill.id));
            if !allowed {
                let allowed_list = if allowed_slugs.is_empty() {
                    "none".to_owned()
                } else {
                    allowed_slugs.join(", ")
                };
                let routes = strategy
                    .routes
                    .entries()
                    .iter()
                    .map(|(key, route)| format!("{key} -> {}", route.skill))
                    .collect::<Vec<_>>()
                    .join("; ");
                bail!(
                    "plan skillId `{raw_skill}` is not allowed by active strategy `{}`; allowed skills: {allowed_list} (routes: {routes}); use a route skill or add the skill to supporting_skills",
                    strategy.id
                );
            }
            resolved.map(|skill| skill.id).unwrap_or(raw_skill)
        } else {
            let Some(skill) = find_skill_in(&tx, project_id, &raw_skill, true, false)? else {
                bail!("unknown or archived skill: {raw_skill}");
            };
            skill.id
        };
        let plan_id = if plan.id.trim().is_empty() {
            new_assistant_id("plan")
        } else {
            plan.id.trim().to_owned()
        };
        if !plan_id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
        {
            bail!("plan id {plan_id:?} is not URL-safe");
        }
        let mut known_schemas = BTreeSet::new();
        {
            let mut statement = tx.prepare("SELECT id FROM schemas WHERE project_id = ?1")?;
            for id in statement.query_map([project_id], |row| row.get::<_, String>(0))? {
                known_schemas.insert(id?);
            }
        }
        let mut known_drafts = BTreeSet::new();
        {
            let mut statement =
                tx.prepare("SELECT id FROM draft_functions WHERE project_id = ?1")?;
            for id in statement.query_map([project_id], |row| row.get::<_, String>(0))? {
                known_drafts.insert(id?);
            }
        }
        let blueprint_has_records = !known_schemas.is_empty() || !known_drafts.is_empty();
        let mut patches = Vec::new();
        let mut patch_ids = BTreeSet::new();
        for (index, raw) in plan.patches.iter().enumerate() {
            let title = raw.title.trim();
            if title.is_empty() {
                bail!("patch {} needs a title", index + 1);
            }
            let id = if raw.id.trim().is_empty() {
                new_assistant_id("patch")
            } else {
                raw.id.trim().to_owned()
            };
            if !id
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
            {
                bail!("patch id {id:?} is not URL-safe");
            }
            if !patch_ids.insert(id.clone()) {
                bail!("duplicate patch id: {id}");
            }
            let status = if raw.status.trim().is_empty() {
                "planned"
            } else {
                raw.status.trim()
            };
            if !matches!(status, "planned" | "in_progress" | "done") {
                bail!("patch {id} has unknown status: {status}");
            }
            let mut schema_ids = Vec::new();
            for schema_id in &raw.schema_ids {
                let schema_id = schema_id.trim();
                if schema_id.is_empty() {
                    continue;
                }
                if !known_schemas.contains(schema_id) {
                    bail!(
                        "patch {id} references unknown schema: {schema_id}; call blueprint.listSchemas and use a stored sch_... ID"
                    );
                }
                schema_ids.push(schema_id.to_owned());
            }
            let mut draft_ids = Vec::new();
            for draft_id in &raw.draft_ids {
                let draft_id = draft_id.trim();
                if draft_id.is_empty() {
                    continue;
                }
                if !known_drafts.contains(draft_id) {
                    bail!(
                        "patch {id} references unknown draft: {draft_id}; call blueprint.listDrafts and use a stored dfn_... ID"
                    );
                }
                draft_ids.push(draft_id.to_owned());
            }
            if status == "done"
                && blueprint_has_records
                && schema_ids.is_empty()
                && draft_ids.is_empty()
            {
                bail!(
                    "patch {id} is marked done with no Blueprint links: missing schemaIds and draftIds. Call blueprint.listSchemas / blueprint.listDrafts and attach the matching sch_... / dfn_... IDs to this patch before setting status: \"done\"."
                );
            }
            let depends_on = normalize_string_list(raw.depends_on.clone());
            let mut goal_refs = Vec::new();
            for reference in &raw.goal_refs {
                let quote = reference.quote.trim();
                if quote.is_empty() {
                    bail!("patch {id} has an empty goalRef quote");
                }
                let normalized = fnscope_model::GoalRef {
                    quote: quote.to_owned(),
                    area_id: reference
                        .area_id
                        .as_deref()
                        .map(str::trim)
                        .filter(|value| !value.is_empty())
                        .map(str::to_owned),
                };
                if let Some(error) = fnscope_model::goal_ref_error(&goal, &normalized) {
                    bail!("patch {id} has invalid goalRef: {error}");
                }
                goal_refs.push(normalized);
            }
            patches.push(PlanPatch {
                id,
                title: title.to_owned(),
                summary: raw.summary.trim().to_owned(),
                status: status.to_owned(),
                schema_ids,
                draft_ids,
                depends_on,
                goal_refs,
            });
        }
        for patch in &patches {
            for dependency in &patch.depends_on {
                if dependency == &patch.id {
                    bail!("patch {} cannot depend on itself", patch.id);
                }
                if !patch_ids.contains(dependency) {
                    let supplied = patch_ids.iter().cloned().collect::<Vec<_>>().join(", ");
                    bail!(
                        "patch {} depends on unknown patch: {dependency} (define that id on a patch in the same plan.upsert payload; supplied patch ids: {supplied})",
                        patch.id
                    );
                }
            }
        }
        let now = Utc::now().to_rfc3339();
        let existing_created_at: Option<String> = tx
            .query_row(
                "SELECT created_at FROM plans WHERE project_id = ?1 AND id = ?2",
                params![project_id, plan_id],
                |row| row.get(0),
            )
            .optional()?;
        let created_at = existing_created_at.unwrap_or_else(|| now.clone());
        let title = if plan.title.trim().is_empty() {
            format!("Plan for {}", goal.title)
        } else {
            plan.title.trim().to_owned()
        };
        let summary = plan.summary.trim().to_owned();
        let goal_revision = if plan.goal_revision > 0 {
            plan.goal_revision
        } else {
            goal.revision
        };
        tx.execute(
            "INSERT INTO plans
             (project_id, id, goal_id, goal_revision, skill_id, title, summary, created_at,
              updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(project_id, id) DO UPDATE SET
                goal_id = excluded.goal_id,
                goal_revision = excluded.goal_revision,
                skill_id = excluded.skill_id,
                title = excluded.title,
                summary = excluded.summary,
                updated_at = excluded.updated_at",
            params![
                project_id,
                plan_id,
                goal_id,
                goal_revision,
                skill_id,
                title,
                summary,
                created_at,
                now,
            ],
        )?;
        tx.execute(
            "DELETE FROM plan_patches WHERE project_id = ?1 AND plan_id = ?2",
            params![project_id, plan_id],
        )?;
        for (position, patch) in patches.iter().enumerate() {
            tx.execute(
                "INSERT INTO plan_patches
                 (project_id, plan_id, id, position, title, summary, status, schema_ids_json,
                  draft_ids_json, depends_on_json, goal_refs_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    project_id,
                    plan_id,
                    patch.id,
                    position as i64,
                    patch.title,
                    patch.summary,
                    patch.status,
                    serde_json::to_string(&patch.schema_ids)?,
                    serde_json::to_string(&patch.draft_ids)?,
                    serde_json::to_string(&patch.depends_on)?,
                    serde_json::to_string(&patch.goal_refs)?,
                ],
            )?;
        }
        tx.commit()?;
        Ok(PlanRecord {
            id: plan_id,
            goal_id,
            goal_revision,
            skill_id,
            title,
            summary,
            patches,
            created_at,
            updated_at: now,
        })
    }

    /// Deletes one plan and its patches.
    pub fn delete_plan(&self, root: &Path, plan_id: &str) -> Result<bool> {
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let project_id = Self::project_id_in(&tx, root)?;
        tx.execute(
            "DELETE FROM plan_patches WHERE project_id = ?1 AND plan_id = ?2",
            params![project_id, plan_id],
        )?;
        let deleted = tx.execute(
            "DELETE FROM plans WHERE project_id = ?1 AND id = ?2",
            params![project_id, plan_id],
        )?;
        tx.commit()?;
        Ok(deleted > 0)
    }
}

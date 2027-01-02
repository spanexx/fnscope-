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
    /// Removes one project and every child row, including tables without a foreign key.
    pub fn forget(&self, root: &Path) -> Result<bool> {
        let key = canonical_root(root)?;
        // Project rows and assistant archives key by canonical root; session rows,
        // watcher state and findings key by the derived project-<hash> scope id.
        let scope_id = scope_id_for_root(&key);
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let project_id: Option<i64> = transaction
            .query_row("SELECT id FROM projects WHERE root = ?1", [&key], |row| {
                row.get(0)
            })
            .optional()?;
        let Some(project_id) = project_id else {
            return Ok(false);
        };
        for table in [
            "source_control_artifacts",
            "graph_function_changes",
            "graph_change_events",
            "change_blueprint_patches",
            "change_blueprints",
            "annotation_replies",
            "annotations",
            "type_definitions",
            "plan_patches",
            "plans",
            "goal_revisions",
            "goals",
            "skills",
            "project_goal_state",
            "function_schema_links",
            "fn_schema_edges",
            "draft_fn_steps",
            "draft_fn_inputs",
            "draft_functions",
            "schema_relations",
            "schema_fields",
            "schemas",
            "parameters",
            "steps",
            "callers",
            "errors",
            "return_fields",
            "blueprints",
            "functions",
        ] {
            transaction.execute(
                &format!("DELETE FROM {table} WHERE project_id = ?1"),
                [project_id],
            )?;
        }
        for table in [
            "skill_promotions",
            "api_endpoints",
            "api_scenarios",
            "api_auth_profiles",
        ] {
            transaction.execute(
                &format!("DELETE FROM {table} WHERE project_root = ?1 OR project_root = ?2"),
                params![&key, &scope_id],
            )?;
        }
        for table in ["agent_events", "agent_traces", "agent_scopes"] {
            transaction.execute(
                &format!(
                    "DELETE FROM {table}
                     WHERE session_id IN (
                         SELECT id FROM assistant_sessions WHERE scope_id IN (?1, ?2)
                     )"
                ),
                params![&key, &scope_id],
            )?;
        }
        for table in [
            "agent_sessions",
            "watcher_scope_state",
            "watcher_claims",
            "open_findings",
            "worker_assignments",
            "worker_leases",
            "turns",
            "durability_journal",
            "session_waits",
            "ask_user_questions",
            "subagent_messages",
            "repl_snapshots",
            "work_receipts",
        ] {
            transaction.execute(
                &format!(
                    "DELETE FROM {table} WHERE project_scope_id = ?1 OR project_scope_id = ?2"
                ),
                params![&key, &scope_id],
            )?;
        }
        let session_ids: Vec<String> = {
            let mut statement = transaction.prepare(
                "SELECT id FROM assistant_sessions WHERE scope_id = ?1 OR scope_id = ?2",
            )?;
            let rows = statement.query_map(params![&key, &scope_id], |row| row.get(0))?;
            rows.collect::<rusqlite::Result<Vec<String>>>()?
        };
        for session_id in &session_ids {
            super::orchestrator_threads::delete_repl_snapshots_for_session_on(
                &transaction,
                session_id,
            )?;
        }
        transaction.execute(
            "DELETE FROM cadence_counters WHERE scope_key = ?1 OR scope_key = ?2",
            params![&key, &scope_id],
        )?;
        for table in ["assistant_compactions", "session_inbox"] {
            transaction.execute(
                &format!(
                    "DELETE FROM {table}
                     WHERE assistant_session_id IN (
                         SELECT id FROM assistant_sessions WHERE scope_id IN (?1, ?2)
                     )"
                ),
                params![&key, &scope_id],
            )?;
        }
        transaction.execute(
            "DELETE FROM assistant_messages
             WHERE session_id IN (
                 SELECT id FROM assistant_sessions WHERE scope_id IN (?1, ?2)
             )",
            params![&key, &scope_id],
        )?;
        transaction.execute(
            "DELETE FROM agent_permission_rules WHERE session_id IN (
                 SELECT id FROM assistant_sessions WHERE scope_id IN (?1, ?2)
             )",
            params![&key, &scope_id],
        )?;
        transaction.execute(
            "DELETE FROM opencode_sessions WHERE assistant_session_id IN (
                 SELECT id FROM assistant_sessions WHERE scope_id IN (?1, ?2)
             )",
            params![&key, &scope_id],
        )?;
        transaction.execute(
            "DELETE FROM engine_sessions WHERE assistant_session_id IN (
                 SELECT id FROM assistant_sessions WHERE scope_id IN (?1, ?2)
             )",
            params![&key, &scope_id],
        )?;
        transaction.execute(
            "DELETE FROM assistant_sessions WHERE scope_id = ?1 OR scope_id = ?2",
            params![&key, &scope_id],
        )?;
        transaction.execute("DELETE FROM projects WHERE id = ?1", [project_id])?;
        transaction.commit()?;
        let _ = crate::store::reclaim::reclaim_pages_in(&connection, Some(1024));
        Ok(true)
    }
}

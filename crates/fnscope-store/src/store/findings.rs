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
    /// Inserts findings or refreshes them by key, reopening any resolved row.
    ///
    /// Returns the number of findings written. An existing row keeps its
    /// `created_at`; only severity, title and detail are replaced.
    pub fn upsert_open_findings(
        &self,
        project_scope_id: &str,
        watcher_id: &str,
        findings: &[OpenFinding],
    ) -> Result<usize> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let now = Utc::now().to_rfc3339();
        let mut written = 0;
        for finding in findings {
            let created_at = if finding.created_at.trim().is_empty() {
                now.clone()
            } else {
                finding.created_at.clone()
            };
            transaction.execute(
                "INSERT INTO open_findings
                     (project_scope_id, watcher_id, finding_key, severity, title, detail,
                      created_at, resolved_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL)
                 ON CONFLICT(project_scope_id, watcher_id, finding_key) DO UPDATE SET
                     severity = excluded.severity,
                     title = excluded.title,
                     detail = excluded.detail,
                     resolved_at = NULL",
                params![
                    project_scope_id,
                    watcher_id,
                    &finding.finding_key,
                    &finding.severity,
                    &finding.title,
                    &finding.detail,
                    created_at,
                ],
            )?;
            written += 1;
        }
        transaction.commit()?;
        Ok(written)
    }

    /// Lists unresolved findings for a project, newest first.
    ///
    /// `watcher_id` narrows the list to one watcher; `None` spans all watchers.
    pub fn list_open_findings(
        &self,
        project_scope_id: &str,
        watcher_id: Option<&str>,
    ) -> Result<Vec<OpenFinding>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT project_scope_id, watcher_id, finding_key, severity, title, detail,
                    created_at, resolved_at
             FROM open_findings
             WHERE project_scope_id = ?1
               AND resolved_at IS NULL
               AND (?2 IS NULL OR watcher_id = ?2)
             ORDER BY created_at DESC, finding_key ASC",
        )?;
        let rows = statement.query_map(params![project_scope_id, watcher_id], map_open_finding)?;
        let mut findings = Vec::new();
        for row in rows {
            findings.push(row?);
        }
        Ok(findings)
    }

    /// Marks one finding resolved; returns false when it was missing or already resolved.
    pub fn resolve_open_finding(
        &self,
        project_scope_id: &str,
        watcher_id: &str,
        key: &str,
    ) -> Result<bool> {
        let connection = self.lock();
        let now = Utc::now().to_rfc3339();
        let changed = connection.execute(
            "UPDATE open_findings
             SET resolved_at = ?4
             WHERE project_scope_id = ?1 AND watcher_id = ?2 AND finding_key = ?3
               AND resolved_at IS NULL",
            params![project_scope_id, watcher_id, key, now],
        )?;
        Ok(changed > 0)
    }
}

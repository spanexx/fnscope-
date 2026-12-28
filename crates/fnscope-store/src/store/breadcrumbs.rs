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
    /// Replaces the workspace-wide breadcrumb index after one linking pass.
    pub fn replace_symbol_breadcrumbs(&self, rows: &[SymbolBreadcrumb]) -> Result<()> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        transaction.execute("DELETE FROM symbol_breadcrumbs", [])?;
        {
            let mut statement = transaction.prepare(
                "INSERT INTO symbol_breadcrumbs
                     (root, scope_id, symbol_name, def_file, def_line, visibility, kind,
                      caller_file, caller_scope_id, caller_root, caller_line, caller_name,
                      caller_id, preview, detail, untrusted_boundary, boundary_kind)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
            )?;
            for row in rows {
                statement.execute(params![
                    &row.root,
                    &row.scope_id,
                    &row.symbol,
                    &row.def_file,
                    row.def_line as i64,
                    &row.visibility,
                    &row.kind,
                    row.caller_file.as_deref(),
                    row.caller_scope_id.as_deref(),
                    row.caller_root.as_deref(),
                    row.caller_line.map(|line| line as i64),
                    row.caller_name.as_deref(),
                    row.caller_id.as_deref(),
                    row.preview.as_deref(),
                    row.detail.as_deref(),
                    i64::from(row.untrusted_boundary),
                    row.boundary_kind.as_deref(),
                ])?;
            }
        }
        transaction.commit()?;
        Ok(())
    }

    /// Reads breadcrumbs for one symbol, optionally narrowed to a file.
    pub fn symbol_breadcrumbs(
        &self,
        symbol: &str,
        file: Option<&str>,
    ) -> Result<Vec<SymbolBreadcrumb>> {
        let connection = self.lock();
        let mut rows = Vec::new();
        if let Some(file) = file.filter(|value| !value.trim().is_empty()) {
            let mut statement = connection.prepare(
                "SELECT root, scope_id, symbol_name, def_file, def_line, visibility, kind,
                        caller_file, caller_scope_id, caller_root, caller_line, caller_name,
                        caller_id, preview, detail, untrusted_boundary, boundary_kind
                 FROM symbol_breadcrumbs
                 WHERE symbol_name = ?1 AND (def_file = ?2 OR caller_file = ?2)
                 ORDER BY kind, caller_file, caller_line
                 LIMIT 400",
            )?;
            for row in statement.query_map(params![symbol, file], map_symbol_breadcrumb)? {
                rows.push(row?);
            }
        } else {
            let mut statement = connection.prepare(
                "SELECT root, scope_id, symbol_name, def_file, def_line, visibility, kind,
                        caller_file, caller_scope_id, caller_root, caller_line, caller_name,
                        caller_id, preview, detail, untrusted_boundary, boundary_kind
                 FROM symbol_breadcrumbs
                 WHERE symbol_name = ?1
                 ORDER BY kind, caller_file, caller_line
                 LIMIT 400",
            )?;
            for row in statement.query_map([symbol], map_symbol_breadcrumb)? {
                rows.push(row?);
            }
        }
        Ok(rows)
    }

    /// Every inbound caller for a definition file, used by the impact check.
    pub fn inbound_breadcrumbs(&self, file: &str) -> Result<Vec<SymbolBreadcrumb>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT root, scope_id, symbol_name, def_file, def_line, visibility, kind,
                    caller_file, caller_scope_id, caller_root, caller_line, caller_name,
                    caller_id, preview, detail, untrusted_boundary, boundary_kind
             FROM symbol_breadcrumbs
             WHERE def_file = ?1 AND kind IN ('caller', 'indirect', 'test')
             ORDER BY symbol_name, caller_file, caller_line
             LIMIT 400",
        )?;
        let mut rows = Vec::new();
        for row in statement.query_map([file], map_symbol_breadcrumb)? {
            rows.push(row?);
        }
        Ok(rows)
    }
}

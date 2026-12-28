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
    /// Loads one graph by canonical root, or `None` when it was never scanned.
    pub fn load_graph(&self, root: &Path) -> Result<Option<FnGraph>> {
        let key = canonical_root(root)?;
        self.load_graph_by_key(&key)
    }

    /// Loads one graph by the canonical key already stored in the database.
    pub fn load_graph_by_key(&self, key: &str) -> Result<Option<FnGraph>> {
        let connection = self.lock();
        let project = connection
            .query_row(
                "SELECT display_root, tool, schema_version, generated_at
                 FROM projects WHERE root = ?1",
                [key],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                    ))
                },
            )
            .optional()?;
        let Some((display_root, tool, schema_version, generated_at)) = project else {
            return Ok(None);
        };

        let mut statement = connection.prepare(
            "SELECT id, name, module, class_name, file_path, line, ast_hash, version, runtime,
                    purity, timeout_ms, description, source_code, returns_type, permissions_json,
                    tags_json
             FROM functions WHERE project_id = (SELECT id FROM projects WHERE root = ?1)
             ORDER BY position",
        )?;
        let rows = statement.query_map([key], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, i64>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, String>(8)?,
                row.get::<_, String>(9)?,
                row.get::<_, i64>(10)?,
                row.get::<_, String>(11)?,
                row.get::<_, String>(12)?,
                row.get::<_, String>(13)?,
                row.get::<_, String>(14)?,
                row.get::<_, String>(15)?,
            ))
        })?;

        let mut functions = Vec::new();
        for row in rows {
            let (
                id,
                name,
                module,
                class_name,
                file_path,
                line,
                ast_hash,
                version,
                runtime,
                purity,
                timeout_ms,
                description,
                source_code,
                returns_type,
                permissions_json,
                tags_json,
            ) = row?;
            let parameters = self.load_parameters(&connection, key, &id)?;
            let steps = self.load_steps(&connection, key, &id)?;
            let called_by = self.load_callers(&connection, key, &id)?;
            let errors = self.load_errors(&connection, key, &id)?;
            let fields = self.load_return_fields(&connection, key, &id)?;
            functions.push(FnRecord {
                id,
                name,
                module,
                class_name,
                file_path,
                line: line.max(0) as usize,
                ast_hash,
                version,
                runtime,
                purity: parse_purity(&purity)?,
                timeout_ms: timeout_ms.max(0) as u64,
                permissions: serde_json::from_str(&permissions_json).unwrap_or_default(),
                description,
                tags: serde_json::from_str(&tags_json).unwrap_or_default(),
                called_by,
                parameters,
                steps,
                returns: ReturnShape {
                    type_: returns_type,
                    fields,
                },
                errors,
                source_code,
            });
        }

        let graph = FnGraph {
            tool,
            schema_version,
            generated_at,
            root_dir: display_root,
            functions,
        };
        graph.validate().map_err(anyhow::Error::msg)?;
        Ok(Some(graph))
    }

    pub(crate) fn load_parameters(
        &self,
        connection: &Connection,
        key: &str,
        function_id: &str,
    ) -> Result<Vec<Parameter>> {
        let mut statement = connection.prepare(
            "SELECT name, input_id, type, required, default_json, description FROM parameters
             WHERE project_id = (SELECT id FROM projects WHERE root = ?1)
               AND function_id = ?2 ORDER BY position",
        )?;
        let rows = statement.query_map(params![key, function_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, String>(5)?,
            ))
        })?;
        let mut parameters = Vec::new();
        for row in rows {
            let (name, input_id, type_, required, default_json, description) = row?;
            parameters.push(Parameter {
                name,
                input_id,
                type_,
                required: required != 0,
                default_value: default_json
                    .as_deref()
                    .map(serde_json::from_str)
                    .transpose()?,
                description,
            });
        }
        Ok(parameters)
    }

    pub(crate) fn load_steps(
        &self,
        connection: &Connection,
        key: &str,
        function_id: &str,
    ) -> Result<Vec<Step>> {
        let mut statement = connection.prepare(
            "SELECT id, kind, calls_fn_id, title, code, inputs_json, input_ids_json, output, detail,
                    line, end_line, code_hash
             FROM steps
             WHERE project_id = (SELECT id FROM projects WHERE root = ?1)
               AND function_id = ?2 ORDER BY position",
        )?;
        let rows = statement.query_map(params![key, function_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, String>(8)?,
                row.get::<_, Option<i64>>(9)?,
                row.get::<_, Option<i64>>(10)?,
                row.get::<_, Option<String>>(11)?,
            ))
        })?;
        let mut steps = Vec::new();
        for row in rows {
            let (
                id,
                kind,
                calls_fn_id,
                title,
                code,
                inputs_json,
                input_ids_json,
                output,
                detail,
                line,
                end_line,
                code_hash,
            ) = row?;
            steps.push(Step {
                id,
                kind: parse_step_kind(&kind)?,
                calls_fn_id,
                title,
                code,
                inputs: serde_json::from_str(&inputs_json).unwrap_or_default(),
                input_ids: serde_json::from_str(&input_ids_json).unwrap_or_default(),
                output,
                detail,
                line: line.and_then(|value| u32::try_from(value).ok()),
                end_line: end_line.and_then(|value| u32::try_from(value).ok()),
                code_hash,
            });
        }
        Ok(steps)
    }

    pub(crate) fn load_callers(
        &self,
        connection: &Connection,
        key: &str,
        function_id: &str,
    ) -> Result<Vec<CallerRef>> {
        let mut statement = connection.prepare(
            "SELECT fn_id, name, module, call_site FROM callers
             WHERE project_id = (SELECT id FROM projects WHERE root = ?1)
               AND function_id = ?2 ORDER BY position",
        )?;
        let rows = statement.query_map(params![key, function_id], |row| {
            Ok(CallerRef {
                fn_id: row.get(0)?,
                name: row.get(1)?,
                module: row.get(2)?,
                call_site: row.get(3)?,
            })
        })?;
        let mut callers = Vec::new();
        for row in rows {
            callers.push(row?);
        }
        Ok(callers)
    }

    pub(crate) fn load_errors(
        &self,
        connection: &Connection,
        key: &str,
        function_id: &str,
    ) -> Result<Vec<ErrorSpec>> {
        let mut statement = connection.prepare(
            "SELECT code, status, \"when\" FROM errors
             WHERE project_id = (SELECT id FROM projects WHERE root = ?1)
               AND function_id = ?2 ORDER BY position",
        )?;
        let rows = statement.query_map(params![key, function_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<i64>>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        let mut errors = Vec::new();
        for row in rows {
            let (code, status, when) = row?;
            errors.push(ErrorSpec {
                code,
                status: status.and_then(|value| u16::try_from(value).ok()),
                when,
            });
        }
        Ok(errors)
    }

    pub(crate) fn load_return_fields(
        &self,
        connection: &Connection,
        key: &str,
        function_id: &str,
    ) -> Result<Vec<ReturnField>> {
        let mut statement = connection.prepare(
            "SELECT name, type FROM return_fields
             WHERE project_id = (SELECT id FROM projects WHERE root = ?1)
               AND function_id = ?2 ORDER BY position",
        )?;
        let rows = statement.query_map(params![key, function_id], |row| {
            Ok(ReturnField {
                name: row.get(0)?,
                type_: row.get(1)?,
            })
        })?;
        let mut fields = Vec::new();
        for row in rows {
            fields.push(row?);
        }
        Ok(fields)
    }

    /// Current revision for a canonical root, used for server cache invalidation.
    pub fn revision(&self, key: &str) -> Result<Option<i64>> {
        let connection = self.lock();
        Ok(connection
            .query_row(
                "SELECT revision FROM projects WHERE root = ?1",
                [key],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// Projects ordered by most recent scan.
    pub fn list_projects(&self) -> Result<Vec<ProjectSummary>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT root, display_root, label, note, generated_at, function_count, file_count,
                    revision, updated_at FROM projects ORDER BY updated_at DESC, root",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(ProjectSummary {
                root: row.get(0)?,
                display_root: row.get(1)?,
                label: row.get(2)?,
                note: row.get(3)?,
                generated_at: row.get(4)?,
                function_count: row.get::<_, i64>(5)?.max(0) as usize,
                file_count: row.get::<_, i64>(6)?.max(0) as usize,
                revision: row.get(7)?,
                updated_at: row.get(8)?,
            })
        })?;
        let mut projects = Vec::new();
        for row in rows {
            projects.push(row?);
        }
        Ok(projects)
    }
}

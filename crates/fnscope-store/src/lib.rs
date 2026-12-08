//! One local SQLite store for every scanned project.
//!
//! The store keeps the authoritative function graph in normalized tables and
//! removes the need to create a `.fnscope` directory inside each repository.
//! Callers hand it a canonical project root; there is no per-project file path.

use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
    time::Duration,
};

use anyhow::{bail, Context, Result};
use chrono::Utc;
use fnscope_model::{
    CallerRef, EnrichCache, EnrichEntry, ErrorSpec, FnGraph, FnRecord, Parameter, ProjectBlueprint,
    Purity, ReturnField, ReturnShape, Step, StepKind,
};
use rusqlite::{params, Connection, OptionalExtension};

/// Schema revision for the normalized store.
pub const STORE_SCHEMA_VERSION: i64 = 4;

/// Default file name inside the per-user data directory.
const DB_FILE: &str = "fnscope.db";

/// A project row without its full graph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectSummary {
    /// Canonical project root, also the store key.
    pub root: String,
    /// Relative root shown by the UI.
    pub display_root: String,
    /// Human-readable project label.
    pub label: String,
    /// Optional project note.
    pub note: String,
    /// Scan instant recorded in the manifest.
    pub generated_at: String,
    /// Number of functions in the stored graph.
    pub function_count: usize,
    /// Number of distinct source files.
    pub file_count: usize,
    /// Monotonic revision, bumped on every upsert.
    pub revision: i64,
    /// Last write instant for this row.
    pub updated_at: String,
}

/// SQLite-backed project and enrichment store.
pub struct Store {
    path: PathBuf,
    connection: Mutex<Connection>,
}

impl Store {
    /// Opens or creates the store at `path` and applies the schema.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)
                    .with_context(|| format!("creating store directory {}", parent.display()))?;
            }
        }
        let connection =
            Connection::open(&path).with_context(|| format!("opening store {}", path.display()))?;
        connection.busy_timeout(Duration::from_secs(5))?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        connection.pragma_update(None, "foreign_keys", "ON")?;
        let store = Self {
            path,
            connection: Mutex::new(connection),
        };
        store.migrate()?;
        Ok(store)
    }

    /// Opens the default per-user store, honouring `FNSCOPE_DB`.
    pub fn open_default() -> Result<Self> {
        Self::open(default_path())
    }

    /// Absolute path of the database file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Creates every table and records the schema revision.
    fn migrate(&self) -> Result<()> {
        let connection = self.lock();
        connection.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS meta (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS projects (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                root TEXT NOT NULL UNIQUE,
                display_root TEXT NOT NULL,
                label TEXT NOT NULL DEFAULT '',
                note TEXT NOT NULL DEFAULT '',
                tool TEXT NOT NULL,
                schema_version TEXT NOT NULL,
                generated_at TEXT NOT NULL,
                function_count INTEGER NOT NULL,
                file_count INTEGER NOT NULL,
                revision INTEGER NOT NULL DEFAULT 1,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS functions (
                project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                id TEXT NOT NULL,
                position INTEGER NOT NULL,
                name TEXT NOT NULL,
                module TEXT NOT NULL,
                class_name TEXT,
                file_path TEXT NOT NULL,
                line INTEGER NOT NULL,
                ast_hash TEXT NOT NULL,
                version TEXT NOT NULL,
                runtime TEXT NOT NULL,
                purity TEXT NOT NULL,
                timeout_ms INTEGER NOT NULL,
                description TEXT NOT NULL,
                source_code TEXT NOT NULL,
                returns_type TEXT NOT NULL,
                permissions_json TEXT NOT NULL,
                tags_json TEXT NOT NULL,
                PRIMARY KEY (project_id, id)
            );
            CREATE TABLE IF NOT EXISTS parameters (
                project_id INTEGER NOT NULL,
                function_id TEXT NOT NULL,
                position INTEGER NOT NULL,
                name TEXT NOT NULL,
                input_id TEXT NOT NULL DEFAULT '',
                type TEXT NOT NULL,
                required INTEGER NOT NULL,
                default_json TEXT,
                description TEXT NOT NULL,
                PRIMARY KEY (project_id, function_id, position)
            );
            CREATE TABLE IF NOT EXISTS steps (
                project_id INTEGER NOT NULL,
                function_id TEXT NOT NULL,
                position INTEGER NOT NULL,
                id TEXT NOT NULL,
                kind TEXT NOT NULL,
                calls_fn_id TEXT,
                title TEXT NOT NULL,
                code TEXT NOT NULL,
                inputs_json TEXT NOT NULL,
                input_ids_json TEXT NOT NULL DEFAULT '[]',
                output TEXT NOT NULL,
                detail TEXT NOT NULL,
                PRIMARY KEY (project_id, function_id, position)
            );
            CREATE TABLE IF NOT EXISTS callers (
                project_id INTEGER NOT NULL,
                function_id TEXT NOT NULL,
                position INTEGER NOT NULL,
                fn_id TEXT,
                name TEXT NOT NULL,
                module TEXT NOT NULL,
                call_site TEXT NOT NULL,
                PRIMARY KEY (project_id, function_id, position)
            );
            CREATE TABLE IF NOT EXISTS errors (
                project_id INTEGER NOT NULL,
                function_id TEXT NOT NULL,
                position INTEGER NOT NULL,
                code TEXT NOT NULL,
                status INTEGER,
                "when" TEXT NOT NULL,
                PRIMARY KEY (project_id, function_id, position)
            );
            CREATE TABLE IF NOT EXISTS return_fields (
                project_id INTEGER NOT NULL,
                function_id TEXT NOT NULL,
                position INTEGER NOT NULL,
                name TEXT NOT NULL,
                type TEXT NOT NULL,
                PRIMARY KEY (project_id, function_id, position)
            );
            CREATE TABLE IF NOT EXISTS blueprints (
                project_id INTEGER PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
                name TEXT NOT NULL,
                language TEXT NOT NULL,
                framework TEXT,
                database TEXT,
                notes TEXT,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS enrich_cache (
                ast_hash TEXT PRIMARY KEY,
                description TEXT,
                step_titles_json TEXT NOT NULL,
                step_details_json TEXT NOT NULL,
                defaults_json TEXT NOT NULL,
                tags_json TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            "#,
        )?;
        // Add the ID columns in place so existing project history survives the upgrade.
        for (table, column, statement) in [
            (
                "functions",
                "class_name",
                "ALTER TABLE functions ADD COLUMN class_name TEXT",
            ),
            (
                "parameters",
                "input_id",
                "ALTER TABLE parameters ADD COLUMN input_id TEXT NOT NULL DEFAULT ''",
            ),
            (
                "steps",
                "input_ids_json",
                "ALTER TABLE steps ADD COLUMN input_ids_json TEXT NOT NULL DEFAULT '[]'",
            ),
        ] {
            let exists = connection
                .prepare(&format!("PRAGMA table_info({table})"))?
                .query_map([], |row| row.get::<_, String>(1))?
                .collect::<rusqlite::Result<Vec<_>>>()?
                .iter()
                .any(|name| name == column);
            if !exists {
                connection.execute(statement, [])?;
            }
        }
        connection.execute(
            "INSERT INTO meta (key, value) VALUES ('schema_version', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [STORE_SCHEMA_VERSION.to_string()],
        )?;
        Ok(())
    }

    /// Replaces one project graph atomically and bumps its revision.
    pub fn upsert_graph(
        &self,
        root: &Path,
        display_root: &str,
        label: &str,
        note: &str,
        graph: &FnGraph,
    ) -> Result<ProjectSummary> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let summary = self.upsert_graph_in(&transaction, root, display_root, label, note, graph)?;
        transaction.commit()?;
        Ok(summary)
    }

    /// Writes one graph inside a caller-owned transaction so a create can add its blueprint atomically.
    fn upsert_graph_in(
        &self,
        transaction: &rusqlite::Transaction<'_>,
        root: &Path,
        display_root: &str,
        label: &str,
        note: &str,
        graph: &FnGraph,
    ) -> Result<ProjectSummary> {
        graph.validate().map_err(anyhow::Error::msg)?;
        let root = canonical_root(root)?;
        let display_root = if display_root.trim().is_empty() {
            ".".to_owned()
        } else {
            display_root.to_owned()
        };
        let file_count = graph
            .functions
            .iter()
            .map(|function| function.file_path.as_str())
            .collect::<BTreeSet<_>>()
            .len();
        let now = Utc::now().to_rfc3339();

        transaction.execute(
            "INSERT INTO projects
             (root, display_root, label, note, tool, schema_version, generated_at,
              function_count, file_count, revision, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1, ?10)
             ON CONFLICT(root) DO UPDATE SET
                display_root = excluded.display_root,
                label = CASE WHEN excluded.label = '' THEN projects.label ELSE excluded.label END,
                note = CASE WHEN excluded.note = '' THEN projects.note ELSE excluded.note END,
                tool = excluded.tool,
                schema_version = excluded.schema_version,
                generated_at = excluded.generated_at,
                function_count = excluded.function_count,
                file_count = excluded.file_count,
                revision = projects.revision + 1,
                updated_at = excluded.updated_at",
            params![
                root,
                display_root,
                label,
                note,
                graph.tool,
                graph.schema_version,
                graph.generated_at,
                graph.functions.len() as i64,
                file_count as i64,
                now,
            ],
        )?;
        let (project_id, revision): (i64, i64) = transaction.query_row(
            "SELECT id, revision FROM projects WHERE root = ?1",
            [&root],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;

        for table in [
            "parameters",
            "steps",
            "callers",
            "errors",
            "return_fields",
            "functions",
        ] {
            transaction.execute(
                &format!("DELETE FROM {table} WHERE project_id = ?1"),
                [project_id],
            )?;
        }

        for (position, function) in graph.functions.iter().enumerate() {
            transaction.execute(
                "INSERT INTO functions
                 (project_id, id, position, name, module, class_name, file_path, line, ast_hash,
                  version, runtime, purity, timeout_ms, description, source_code, returns_type,
                  permissions_json, tags_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
                params![
                    project_id,
                    function.id,
                    position as i64,
                    function.name,
                    function.module,
                    function.class_name,
                    function.file_path,
                    function.line as i64,
                    function.ast_hash,
                    function.version,
                    function.runtime,
                    purity_text(function.purity),
                    function.timeout_ms as i64,
                    function.description,
                    function.source_code,
                    function.returns.type_,
                    serde_json::to_string(&function.permissions)?,
                    serde_json::to_string(&function.tags)?,
                ],
            )?;

            for (index, parameter) in function.parameters.iter().enumerate() {
                transaction.execute(
                    "INSERT INTO parameters
                     (project_id, function_id, position, name, input_id, type, required, default_json, description)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        project_id,
                        function.id,
                        index as i64,
                        parameter.name,
                        parameter.input_id,
                        parameter.type_,
                        parameter.required as i64,
                        parameter
                            .default_value
                            .as_ref()
                            .map(serde_json::to_string)
                            .transpose()?,
                        parameter.description,
                    ],
                )?;
            }

            for (index, step) in function.steps.iter().enumerate() {
                transaction.execute(
                    "INSERT INTO steps
                     (project_id, function_id, position, id, kind, calls_fn_id, title, code,
                      inputs_json, input_ids_json, output, detail)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                    params![
                        project_id,
                        function.id,
                        index as i64,
                        step.id,
                        step_kind_text(step.kind),
                        step.calls_fn_id,
                        step.title,
                        step.code,
                        serde_json::to_string(&step.inputs)?,
                        serde_json::to_string(&step.input_ids)?,
                        step.output,
                        step.detail,
                    ],
                )?;
            }

            for (index, caller) in function.called_by.iter().enumerate() {
                transaction.execute(
                    "INSERT INTO callers
                     (project_id, function_id, position, fn_id, name, module, call_site)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![
                        project_id,
                        function.id,
                        index as i64,
                        caller.fn_id,
                        caller.name,
                        caller.module,
                        caller.call_site,
                    ],
                )?;
            }

            for (index, error) in function.errors.iter().enumerate() {
                transaction.execute(
                    "INSERT INTO errors
                     (project_id, function_id, position, code, status, \"when\")
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        project_id,
                        function.id,
                        index as i64,
                        error.code,
                        error.status.map(i64::from),
                        error.when,
                    ],
                )?;
            }

            for (index, field) in function.returns.fields.iter().enumerate() {
                transaction.execute(
                    "INSERT INTO return_fields
                     (project_id, function_id, position, name, type)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        project_id,
                        function.id,
                        index as i64,
                        field.name,
                        field.type_,
                    ],
                )?;
            }
        }

        Ok(ProjectSummary {
            root,
            display_root,
            label: label.to_owned(),
            note: note.to_owned(),
            generated_at: graph.generated_at.clone(),
            function_count: graph.functions.len(),
            file_count,
            revision,
            updated_at: now,
        })
    }

    /// Creates the folder when missing and stores a blueprint without replacing a scanned graph.
    pub fn create_project(
        &self,
        path: &Path,
        blueprint: &ProjectBlueprint,
    ) -> Result<ProjectSummary> {
        // Normalize and validate first so no blank or unsafe value can reach storage.
        let blueprint = blueprint.normalized();
        blueprint.validate().map_err(anyhow::Error::msg)?;

        if !path.exists() {
            fs::create_dir_all(path)
                .with_context(|| format!("creating project directory {}", path.display()))?;
        }
        let canonical = fs::canonicalize(path)
            .with_context(|| format!("resolving project root {}", path.display()))?;
        if !canonical.is_dir() {
            bail!("project path {} is not a directory", canonical.display());
        }
        let root = root_text(&canonical);
        let display_root = canonical
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| ".".to_owned());
        let now = Utc::now().to_rfc3339();

        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let existing: Option<i64> = transaction
            .query_row("SELECT id FROM projects WHERE root = ?1", [&root], |row| {
                row.get(0)
            })
            .optional()?;

        // An existing scan keeps its graph; only the blueprint metadata is refreshed.
        let summary = match existing {
            Some(project_id) => {
                transaction.execute(
                    "UPDATE projects SET label = ?1, note = ?2, updated_at = ?3 WHERE id = ?4",
                    params![
                        blueprint.name,
                        blueprint.notes.as_deref().unwrap_or(""),
                        now,
                        project_id,
                    ],
                )?;
                let (stored_display, generated_at, function_count, file_count, revision) =
                    transaction.query_row(
                        "SELECT display_root, generated_at, function_count, file_count, revision
                         FROM projects WHERE id = ?1",
                        [project_id],
                        |row| {
                            Ok((
                                row.get::<_, String>(0)?,
                                row.get::<_, String>(1)?,
                                row.get::<_, i64>(2)?,
                                row.get::<_, i64>(3)?,
                                row.get::<_, i64>(4)?,
                            ))
                        },
                    )?;
                ProjectSummary {
                    root: root.clone(),
                    display_root: stored_display,
                    label: blueprint.name.clone(),
                    note: blueprint.notes.clone().unwrap_or_default(),
                    generated_at,
                    function_count: function_count.max(0) as usize,
                    file_count: file_count.max(0) as usize,
                    revision,
                    updated_at: now.clone(),
                }
            }
            None => {
                let graph = FnGraph {
                    tool: "fnscope".to_owned(),
                    schema_version: "1.0.0".to_owned(),
                    generated_at: now.clone(),
                    root_dir: root.clone(),
                    functions: Vec::new(),
                };
                self.upsert_graph_in(
                    &transaction,
                    Path::new(&root),
                    &display_root,
                    &blueprint.name,
                    blueprint.notes.as_deref().unwrap_or(""),
                    &graph,
                )?
            }
        };

        let project_id: i64 =
            transaction.query_row("SELECT id FROM projects WHERE root = ?1", [&root], |row| {
                row.get(0)
            })?;
        transaction.execute(
            "INSERT INTO blueprints
             (project_id, name, language, framework, database, notes, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(project_id) DO UPDATE SET
                name = excluded.name,
                language = excluded.language,
                framework = excluded.framework,
                database = excluded.database,
                notes = excluded.notes,
                updated_at = excluded.updated_at",
            params![
                project_id,
                blueprint.name,
                blueprint.language,
                blueprint.framework,
                blueprint.database,
                blueprint.notes,
                now,
            ],
        )?;
        transaction.commit()?;

        Ok(summary)
    }

    /// Reads the blueprint for a canonical project root.
    pub fn blueprint(&self, path: &Path) -> Result<Option<ProjectBlueprint>> {
        let key = canonical_root(path)?;
        let connection = self.lock();
        let blueprint = connection
            .query_row(
                "SELECT name, language, framework, database, notes
                 FROM blueprints
                 WHERE project_id = (SELECT id FROM projects WHERE root = ?1)",
                [&key],
                |row| {
                    Ok(ProjectBlueprint {
                        name: row.get(0)?,
                        language: row.get(1)?,
                        framework: row.get(2)?,
                        database: row.get(3)?,
                        notes: row.get(4)?,
                    })
                },
            )
            .optional()?;
        Ok(blueprint)
    }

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

    fn load_parameters(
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

    fn load_steps(
        &self,
        connection: &Connection,
        key: &str,
        function_id: &str,
    ) -> Result<Vec<Step>> {
        let mut statement = connection.prepare(
            "SELECT id, kind, calls_fn_id, title, code, inputs_json, input_ids_json, output, detail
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
            ))
        })?;
        let mut steps = Vec::new();
        for row in rows {
            let (id, kind, calls_fn_id, title, code, inputs_json, input_ids_json, output, detail) =
                row?;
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
            });
        }
        Ok(steps)
    }

    fn load_callers(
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

    fn load_errors(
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

    fn load_return_fields(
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

    /// Removes one project and every child row, including tables without a foreign key.
    pub fn forget(&self, root: &Path) -> Result<bool> {
        let key = canonical_root(root)?;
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
        transaction.execute("DELETE FROM projects WHERE id = ?1", [project_id])?;
        transaction.commit()?;
        Ok(true)
    }

    /// Loads the whole enrichment cache.
    pub fn load_enrich_cache(&self) -> Result<EnrichCache> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT ast_hash, description, step_titles_json, step_details_json, defaults_json, tags_json
             FROM enrich_cache",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
            ))
        })?;
        let mut entries = BTreeMap::new();
        for row in rows {
            let (ast_hash, description, step_titles, step_details, defaults, tags) = row?;
            entries.insert(
                ast_hash,
                EnrichEntry {
                    description,
                    step_titles: serde_json::from_str(&step_titles).unwrap_or_default(),
                    step_details: serde_json::from_str(&step_details).unwrap_or_default(),
                    defaults: serde_json::from_str(&defaults).unwrap_or_default(),
                    tags: serde_json::from_str(&tags).unwrap_or_default(),
                },
            );
        }
        Ok(EnrichCache {
            version: 1,
            entries,
        })
    }

    /// Upserts every supplied enrichment entry in one transaction.
    pub fn save_enrich_cache(&self, cache: &EnrichCache) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        for (ast_hash, entry) in &cache.entries {
            transaction.execute(
                "INSERT INTO enrich_cache
                 (ast_hash, description, step_titles_json, step_details_json, defaults_json,
                  tags_json, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(ast_hash) DO UPDATE SET
                    description = excluded.description,
                    step_titles_json = excluded.step_titles_json,
                    step_details_json = excluded.step_details_json,
                    defaults_json = excluded.defaults_json,
                    tags_json = excluded.tags_json,
                    updated_at = excluded.updated_at",
                params![
                    ast_hash,
                    entry.description,
                    serde_json::to_string(&entry.step_titles)?,
                    serde_json::to_string(&entry.step_details)?,
                    serde_json::to_string(&entry.defaults)?,
                    serde_json::to_string(&entry.tags)?,
                    now,
                ],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        self.connection
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Canonical project key: absolute, symlink-free, forward slashes.
pub fn canonical_root(path: &Path) -> Result<String> {
    let canonical = fs::canonicalize(path)
        .with_context(|| format!("resolving project root {}", path.display()))?;
    Ok(root_text(&canonical))
}

/// Converts a canonical path to the text stored in SQLite.
fn root_text(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    if let Some(rest) = text.strip_prefix("//?/UNC/") {
        format!("//{rest}")
    } else if let Some(rest) = text.strip_prefix("//?/") {
        rest.to_owned()
    } else {
        text
    }
}

/// Per-user database path for the current platform.
pub fn default_path() -> PathBuf {
    if let Some(path) = env::var_os("FNSCOPE_DB") {
        if !path.is_empty() {
            return PathBuf::from(path);
        }
    }
    if cfg!(target_os = "windows") {
        let base = env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .or_else(|| {
                env::var_os("USERPROFILE")
                    .map(|home| PathBuf::from(home).join("AppData").join("Local"))
            })
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("fnscope").join(DB_FILE)
    } else if cfg!(target_os = "macos") {
        let home = env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        home.join("Library")
            .join("Application Support")
            .join("fnscope")
            .join(DB_FILE)
    } else {
        let base = env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|path| !path.as_os_str().is_empty())
            .or_else(|| {
                env::var_os("HOME").map(|home| PathBuf::from(home).join(".local").join("share"))
            })
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("fnscope").join(DB_FILE)
    }
}

/// A live workspace server record, written beside the store so clients can find the port and process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveServer {
    /// Loopback port the workspace server is bound to.
    pub port: u16,
    /// Host process id owning the server, used to detect a stale record.
    pub pid: u32,
    /// Canonical database path the server owns, so a client can reject a split store.
    pub db: Option<PathBuf>,
}

/// Path of the active-server file: `server.json` for the default store, a per-database
/// name for an explicit `--db`, so two stores in one directory never overwrite each other.
pub fn active_server_path(db_path: Option<&Path>) -> PathBuf {
    let db = db_path.map(Path::to_path_buf).unwrap_or_else(default_path);
    let parent = db.parent().unwrap_or_else(|| Path::new("."));
    let is_default = db_path.is_none() || same_path(&db, &default_path());
    if is_default {
        parent.join("server.json")
    } else {
        let name = db
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("fnscope.db");
        parent.join(format!("{name}.server.json"))
    }
}

/// Compares two paths without requiring either file to exist.
fn same_path(left: &Path, right: &Path) -> bool {
    fn absolute(path: &Path) -> PathBuf {
        fs::canonicalize(path).unwrap_or_else(|_| {
            if path.is_absolute() {
                path.to_path_buf()
            } else {
                env::current_dir()
                    .map(|cwd| cwd.join(path))
                    .unwrap_or_else(|_| path.to_path_buf())
            }
        })
    }
    absolute(left) == absolute(right)
}

/// Writes the active-server record atomically, creating the parent directory when missing.
pub fn write_active_server(path: &Path, server: &ActiveServer) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).with_context(|| {
                format!("creating active-server directory {}", parent.display())
            })?;
        }
    }
    let mut value = serde_json::json!({ "port": server.port, "pid": server.pid });
    if let Some(db) = &server.db {
        value["db"] = serde_json::Value::String(db.to_string_lossy().into_owned());
    }
    let temp = path.with_file_name(format!(
        ".{}.tmp",
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("server.json")
    ));
    fs::write(&temp, value.to_string())
        .with_context(|| format!("writing active-server record {}", temp.display()))?;
    let _ = fs::remove_file(path);
    fs::rename(&temp, path)
        .with_context(|| format!("installing active-server record {}", path.display()))
}

/// Reads the active-server record: `Ok(None)` for a missing file, an error for a malformed one.
pub fn read_active_server(path: &Path) -> Result<Option<ActiveServer>> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => {
            return Err(err)
                .with_context(|| format!("reading active-server record {}", path.display()));
        }
    };
    let value: serde_json::Value = serde_json::from_str(&text)
        .with_context(|| format!("parsing active-server record {}", path.display()))?;
    let port = value
        .get("port")
        .and_then(|v| v.as_u64())
        .ok_or_else(|| anyhow::anyhow!("active-server record is missing a valid \"port\""))?;
    let pid = value
        .get("pid")
        .and_then(|v| v.as_u64())
        .ok_or_else(|| anyhow::anyhow!("active-server record is missing a valid \"pid\""))?;
    let port = u16::try_from(port)
        .map_err(|_| anyhow::anyhow!("active-server port {port} is out of range"))?;
    let pid = u32::try_from(pid)
        .map_err(|_| anyhow::anyhow!("active-server pid {pid} is out of range"))?;
    let db = value.get("db").and_then(|v| v.as_str()).map(PathBuf::from);
    Ok(Some(ActiveServer { port, pid, db }))
}

/// Removes the active-server record, ignoring a missing file.
pub fn remove_active_server(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => {
            Err(err).with_context(|| format!("removing active-server record {}", path.display()))
        }
    }
}

fn purity_text(purity: Purity) -> &'static str {
    match purity {
        Purity::Pure => "pure",
        Purity::SideEffect => "side-effect",
    }
}

fn parse_purity(value: &str) -> Result<Purity> {
    match value {
        "pure" => Ok(Purity::Pure),
        "side-effect" => Ok(Purity::SideEffect),
        other => bail!("unknown purity {other:?} in store"),
    }
}

fn step_kind_text(kind: StepKind) -> &'static str {
    match kind {
        StepKind::Call => "call",
        StepKind::Branch => "branch",
        StepKind::Transform => "transform",
        StepKind::Return => "return",
    }
}

fn parse_step_kind(value: &str) -> Result<StepKind> {
    match value {
        "call" => Ok(StepKind::Call),
        "branch" => Ok(StepKind::Branch),
        "transform" => Ok(StepKind::Transform),
        "return" => Ok(StepKind::Return),
        other => bail!("unknown step kind {other:?} in store"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fnscope_model::{EnrichEntry, ErrorSpec, ReturnField};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TestDir(PathBuf);

    impl TestDir {
        fn new(label: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "fnscope-store-{label}-{}-{nanos}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("create temp dir");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn sample_graph() -> FnGraph {
        FnGraph {
            tool: "fnscope".to_owned(),
            schema_version: "1.0.0".to_owned(),
            generated_at: "2026-12-02T08:00:00Z".to_owned(),
            root_dir: "demo".to_owned(),
            functions: vec![FnRecord {
                id: "demo-parse".to_owned(),
                name: "parse".to_owned(),
                module: "src".to_owned(),
                class_name: Some("Parser".to_owned()),
                file_path: "src/lib.rs".to_owned(),
                line: 12,
                ast_hash: format!("sha256:{}", "a".repeat(64)),
                version: "1.0.0".to_owned(),
                runtime: "universal".to_owned(),
                purity: Purity::SideEffect,
                timeout_ms: 150,
                permissions: vec!["fs:read".to_owned(), "net".to_owned()],
                description: "Parses a document.".to_owned(),
                tags: vec!["parser".to_owned()],
                called_by: vec![CallerRef {
                    fn_id: Some("demo-main".to_owned()),
                    name: "main".to_owned(),
                    module: "src".to_owned(),
                    call_site: "src/main.rs:8".to_owned(),
                }],
                parameters: vec![Parameter {
                    name: "input".to_owned(),
                    input_id: "demo-parse:input:input".to_owned(),
                    type_: "string".to_owned(),
                    required: true,
                    default_value: Some(serde_json::json!("hello")),
                    description: "Text to parse.".to_owned(),
                }],
                steps: vec![
                    Step {
                        id: "step-1".to_owned(),
                        kind: StepKind::Call,
                        calls_fn_id: Some("demo-read".to_owned()),
                        title: "Call read".to_owned(),
                        code: "let raw = read(input);".to_owned(),
                        inputs: vec!["input".to_owned()],
                        input_ids: vec!["demo-parse:input:input".to_owned()],
                        output: "raw".to_owned(),
                        detail: "Reads the input.".to_owned(),
                    },
                    Step {
                        id: "step-2".to_owned(),
                        kind: StepKind::Return,
                        calls_fn_id: None,
                        title: "Return parsed".to_owned(),
                        code: "return raw;".to_owned(),
                        inputs: vec!["raw".to_owned()],
                        input_ids: Vec::new(),
                        output: "parsed".to_owned(),
                        detail: "Returns the value.".to_owned(),
                    },
                ],
                returns: ReturnShape {
                    type_: "Document".to_owned(),
                    fields: vec![ReturnField {
                        name: "title".to_owned(),
                        type_: "string".to_owned(),
                    }],
                },
                errors: vec![ErrorSpec {
                    code: "empty".to_owned(),
                    status: Some(400),
                    when: "input is empty".to_owned(),
                }],
                source_code: "fn parse(input: &str) { ... }".to_owned(),
            }],
        }
    }

    #[test]
    fn graph_round_trips_through_normalized_tables() {
        let dir = TestDir::new("round-trip");
        let target = dir.path().join("project");
        fs::create_dir_all(&target).expect("create project");
        let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
        let graph = sample_graph();

        let summary = store
            .upsert_graph(&target, "demo", "Demo", "A demo project", &graph)
            .expect("upsert");
        assert_eq!(summary.revision, 1);
        assert_eq!(summary.function_count, 1);
        assert_eq!(summary.file_count, 1);

        let loaded = store.load_graph(&target).expect("load").expect("present");
        assert_eq!(loaded, graph);
        assert_eq!(store.revision(&summary.root).expect("revision"), Some(1));

        let second = store
            .upsert_graph(&target, "demo", "Demo", "A demo project", &graph)
            .expect("second upsert");
        assert_eq!(second.revision, 2);
        assert_eq!(store.list_projects().expect("list").len(), 1);
    }

    #[test]
    fn schema_one_store_gains_the_class_name_column() {
        let dir = TestDir::new("migrate-class-name");
        let path = dir.path().join("fnscope.db");
        {
            let connection = Connection::open(&path).expect("open raw connection");
            connection
                .execute_batch(
                    r#"
                    CREATE TABLE functions (
                        project_id INTEGER NOT NULL,
                        id TEXT NOT NULL,
                        position INTEGER NOT NULL,
                        name TEXT NOT NULL,
                        module TEXT NOT NULL,
                        file_path TEXT NOT NULL,
                        line INTEGER NOT NULL,
                        ast_hash TEXT NOT NULL,
                        version TEXT NOT NULL,
                        runtime TEXT NOT NULL,
                        purity TEXT NOT NULL,
                        timeout_ms INTEGER NOT NULL,
                        description TEXT NOT NULL,
                        source_code TEXT NOT NULL,
                        returns_type TEXT NOT NULL,
                        permissions_json TEXT NOT NULL,
                        tags_json TEXT NOT NULL,
                        PRIMARY KEY (project_id, id)
                    );
                    "#,
                )
                .expect("create schema-one functions table");
        }

        let store = Store::open(&path).expect("migrate the store");
        let target = dir.path().join("project");
        fs::create_dir_all(&target).expect("create project");
        let graph = sample_graph();
        store
            .upsert_graph(&target, "demo", "Demo", "", &graph)
            .expect("upsert after migration");
        let loaded = store.load_graph(&target).expect("load").expect("present");
        assert_eq!(
            loaded.functions[0].class_name.as_deref(),
            Some("Parser"),
            "the new column must survive insert and select"
        );
        assert_eq!(
            loaded.functions[0].parameters[0].input_id, "demo-parse:input:input",
            "the input id must survive insert and select"
        );
        assert_eq!(
            loaded.functions[0].steps[0].input_ids,
            vec!["demo-parse:input:input".to_owned()],
            "the step input links must survive insert and select"
        );
    }

    #[test]
    fn cache_entries_are_shared_and_upserted() {
        let dir = TestDir::new("cache");
        let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
        let mut cache = EnrichCache::default();
        cache.entries.insert(
            format!("sha256:{}", "b".repeat(64)),
            EnrichEntry {
                description: Some("Parses things.".to_owned()),
                step_titles: vec!["Read".to_owned()],
                step_details: vec!["Reads input.".to_owned()],
                defaults: BTreeMap::from([("input".to_owned(), serde_json::json!("hello"))]),
                tags: vec!["parser".to_owned()],
            },
        );
        store.save_enrich_cache(&cache).expect("save cache");
        assert_eq!(store.load_enrich_cache().expect("load cache"), cache);
    }

    #[test]
    fn forget_removes_only_the_named_project() {
        let dir = TestDir::new("forget");
        let first = dir.path().join("first");
        let second = dir.path().join("second");
        fs::create_dir_all(&first).expect("first");
        fs::create_dir_all(&second).expect("second");
        let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
        store
            .upsert_graph(&first, "first", "", "", &sample_graph())
            .expect("first upsert");
        store
            .upsert_graph(&second, "second", "", "", &sample_graph())
            .expect("second upsert");

        assert!(store.forget(&first).expect("forget"));
        assert!(store.load_graph(&first).expect("load").is_none());
        assert!(store.load_graph(&second).expect("load").is_some());
        assert!(!store.forget(&first).expect("second forget"));
    }

    fn sample_blueprint() -> ProjectBlueprint {
        ProjectBlueprint {
            name: "orders".to_owned(),
            language: "Rust".to_owned(),
            framework: Some("Axum".to_owned()),
            database: Some("SurrealDB".to_owned()),
            notes: Some("orders API".to_owned()),
        }
    }

    #[test]
    fn create_project_makes_a_missing_directory_and_an_empty_graph() {
        let dir = TestDir::new("create-missing");
        let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
        let target = dir.path().join("nested").join("deep").join("demo");

        let summary = store
            .create_project(&target, &sample_blueprint())
            .expect("create project");
        assert!(
            target.is_dir(),
            "the missing nested directory must be created"
        );
        assert_eq!(summary.function_count, 0);
        assert_eq!(summary.file_count, 0);
        assert_eq!(summary.label, "orders");

        let graph = store.load_graph(&target).expect("load").expect("present");
        assert!(graph.functions.is_empty());
        assert_eq!(graph.tool, "fnscope");
        assert_eq!(graph.schema_version, "1.0.0");

        let loaded = store
            .blueprint(&target)
            .expect("blueprint")
            .expect("present");
        assert_eq!(loaded, sample_blueprint());
    }

    #[test]
    fn blueprint_round_trips_and_survives_a_rescan() {
        let dir = TestDir::new("blueprint-rescan");
        let target = dir.path().join("project");
        fs::create_dir_all(&target).expect("create project");
        let store = Store::open(dir.path().join("fnscope.db")).expect("open store");

        store
            .create_project(&target, &sample_blueprint())
            .expect("create");

        // A later scan replaces the graph but must never touch the blueprint.
        store
            .upsert_graph(&target, "project", "orders", "", &sample_graph())
            .expect("rescan");

        assert_eq!(
            store
                .blueprint(&target)
                .expect("blueprint")
                .expect("present"),
            sample_blueprint(),
            "the blueprint must survive a rescan"
        );
        let graph = store.load_graph(&target).expect("load").expect("present");
        assert_eq!(graph.functions.len(), 1);
    }

    #[test]
    fn create_project_preserves_an_existing_scanned_graph() {
        let dir = TestDir::new("create-existing-graph");
        let target = dir.path().join("project");
        fs::create_dir_all(&target).expect("create project");
        let store = Store::open(dir.path().join("fnscope.db")).expect("open store");

        store
            .upsert_graph(&target, "project", "orders", "", &sample_graph())
            .expect("scan");
        let mut changed = sample_blueprint();
        changed.framework = Some("Actix".to_owned());
        store.create_project(&target, &changed).expect("create");

        let graph = store.load_graph(&target).expect("load").expect("present");
        assert_eq!(
            graph.functions.len(),
            1,
            "creating a blueprint must never erase an existing scan"
        );
        assert_eq!(
            store
                .blueprint(&target)
                .expect("blueprint")
                .expect("present")
                .framework
                .as_deref(),
            Some("Actix"),
            "the blueprint still updates"
        );
    }

    #[test]
    fn forget_removes_child_rows_without_foreign_keys() {
        let dir = TestDir::new("forget-children");
        let target = dir.path().join("project");
        fs::create_dir_all(&target).expect("create project");
        let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
        store
            .upsert_graph(&target, "project", "orders", "", &sample_graph())
            .expect("scan");
        let key = canonical_root(&target).expect("canonical root");
        let project_id: i64 = {
            let connection = store.lock();
            connection
                .query_row("SELECT id FROM projects WHERE root = ?1", [&key], |row| {
                    row.get(0)
                })
                .expect("project id")
        };

        assert!(store.forget(&target).expect("forget"));

        let connection = Connection::open(store.path()).expect("reopen store");
        for table in [
            "parameters",
            "steps",
            "callers",
            "errors",
            "return_fields",
            "blueprints",
            "functions",
        ] {
            let count: i64 = connection
                .query_row(
                    &format!("SELECT COUNT(*) FROM {table} WHERE project_id = ?1"),
                    [project_id],
                    |row| row.get(0),
                )
                .expect("count child rows");
            assert_eq!(count, 0, "{table} must not keep orphan rows");
        }
    }

    #[test]
    fn schema_three_store_gains_the_blueprints_table() {
        let dir = TestDir::new("migrate-blueprints");
        let path = dir.path().join("fnscope.db");
        {
            let connection = Connection::open(&path).expect("open raw connection");
            connection
                .execute_batch(
                    r#"
                    CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                    INSERT INTO meta (key, value) VALUES ('schema_version', '3');
                    CREATE TABLE projects (
                        id INTEGER PRIMARY KEY AUTOINCREMENT,
                        root TEXT NOT NULL UNIQUE,
                        display_root TEXT NOT NULL,
                        label TEXT NOT NULL DEFAULT '',
                        note TEXT NOT NULL DEFAULT '',
                        tool TEXT NOT NULL,
                        schema_version TEXT NOT NULL,
                        generated_at TEXT NOT NULL,
                        function_count INTEGER NOT NULL,
                        file_count INTEGER NOT NULL,
                        revision INTEGER NOT NULL DEFAULT 1,
                        updated_at TEXT NOT NULL
                    );
                    "#,
                )
                .expect("create schema-three tables");
        }

        let store = Store::open(&path).expect("migrate the store");
        let connection = store.lock();
        let blueprints_table: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master
                 WHERE type = 'table' AND name = 'blueprints'",
                [],
                |row| row.get(0),
            )
            .expect("count blueprints table");
        assert_eq!(
            blueprints_table, 1,
            "migration must add the blueprints table"
        );
        let version: String = connection
            .query_row(
                "SELECT value FROM meta WHERE key = 'schema_version'",
                [],
                |row| row.get(0),
            )
            .expect("read schema version");
        assert_eq!(version, "4", "the schema version must bump to 4");
        drop(connection);

        let target = dir.path().join("project");
        fs::create_dir_all(&target).expect("create project");
        assert!(
            store.blueprint(&target).expect("blueprint").is_none(),
            "a migrated database has no blueprint rows"
        );
    }

    #[test]
    fn forget_removes_the_blueprint_row() {
        let dir = TestDir::new("forget-blueprint");
        let target = dir.path().join("project");
        let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
        store
            .create_project(&target, &sample_blueprint())
            .expect("create");
        assert!(store.blueprint(&target).expect("blueprint").is_some());

        assert!(store.forget(&target).expect("forget"));
        assert!(
            store.blueprint(&target).expect("blueprint").is_none(),
            "forget must cascade to the blueprint row"
        );
    }

    #[test]
    fn active_server_round_trips_and_removes() {
        let dir = TestDir::new("active-server");
        let path = dir.path().join("server.json");
        let server = ActiveServer {
            port: 4310,
            pid: 42,
            db: Some(dir.path().join("fnscope.db")),
        };

        write_active_server(&path, &server).expect("write");
        assert_eq!(
            read_active_server(&path).expect("read"),
            Some(server.clone()),
            "the record must round-trip"
        );

        remove_active_server(&path).expect("remove");
        assert!(
            read_active_server(&path).expect("read").is_none(),
            "a removed record must read as None"
        );
        remove_active_server(&path).expect("remove again is Ok");
    }

    #[test]
    fn active_server_path_sits_beside_the_database() {
        let dir = TestDir::new("active-server-path");
        let db = dir.path().join("fnscope.db");

        let explicit = active_server_path(Some(&db));
        assert_eq!(explicit, dir.path().join("fnscope.db.server.json"));
        assert_eq!(
            explicit.file_name().and_then(|n| n.to_str()),
            Some("fnscope.db.server.json"),
            "a custom database gets its own marker"
        );

        // The default path keeps the plain server.json name.
        let default = active_server_path(None);
        let default_db = default_path();
        assert_eq!(
            default.file_name().and_then(|n| n.to_str()),
            Some("server.json")
        );
        assert_eq!(default.parent(), default_db.parent());
        assert_eq!(active_server_path(Some(&default_db)), default);

        // A database literally named server.json never collides with the marker.
        let collision = active_server_path(Some(Path::new("server.json")));
        assert_eq!(
            collision.file_name().and_then(|name| name.to_str()),
            Some("server.json.server.json")
        );
    }
}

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
    /// Creates every table and records the schema revision.
    pub(crate) fn migrate(&self) -> Result<()> {
        let connection = self.lock();
        connection.execute_batch(include_str!("schema.sql"))?;
        // Schema 20: concepts became project-local skills. Move old rows and columns in place
        // so every existing goal/concept database survives the upgrade.
        // Schema 35: session history is keyed by (project, owner, engine) so an
        // engine swap keeps the old session row and transcript intact.
        connection.execute_batch(
            "DROP INDEX IF EXISTS agent_sessions_owner;
             CREATE UNIQUE INDEX IF NOT EXISTS agent_sessions_engine_owner
                 ON agent_sessions(project_scope_id, owner_key, engine_id)
                 WHERE owner_key IS NOT NULL;",
        )?;
        let has_old_skills_table: i64 = connection.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'concepts'",
            [],
            |row| row.get(0),
        )?;
        if has_old_skills_table > 0 {
            connection.execute_batch(
                r#"
                INSERT OR REPLACE INTO skills
                    (project_id, id, name, description, instructions, created_at, updated_at)
                SELECT project_id, id, name, description, instructions, created_at, updated_at
                FROM concepts;
                DROP TABLE concepts;
                "#,
            )?;
        }
        let plan_columns: Vec<String> = connection
            .prepare("PRAGMA table_info(plans)")?
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if plan_columns.iter().any(|name| name == "concept_id") {
            connection.execute_batch("ALTER TABLE plans RENAME COLUMN concept_id TO skill_id")?;
        }
        let state_columns: Vec<String> = connection
            .prepare("PRAGMA table_info(project_goal_state)")?
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if state_columns.iter().any(|name| name == "active_concept_id") {
            connection.execute_batch(
                "ALTER TABLE project_goal_state RENAME COLUMN active_concept_id TO active_skill_id",
            )?;
        }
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
                "draft_fn_steps",
                "code",
                "ALTER TABLE draft_fn_steps ADD COLUMN code TEXT NOT NULL DEFAULT ''",
            ),
            (
                "draft_fn_steps",
                "language",
                "ALTER TABLE draft_fn_steps ADD COLUMN language TEXT NOT NULL DEFAULT ''",
            ),
            (
                "steps",
                "input_ids_json",
                "ALTER TABLE steps ADD COLUMN input_ids_json TEXT NOT NULL DEFAULT '[]'",
            ),
            (
                "schemas",
                "origin",
                "ALTER TABLE schemas ADD COLUMN origin TEXT NOT NULL DEFAULT 'authored'",
            ),
            (
                "schemas",
                "source_file",
                "ALTER TABLE schemas ADD COLUMN source_file TEXT",
            ),
            (
                "schema_relations",
                "source_field",
                "ALTER TABLE schema_relations ADD COLUMN source_field TEXT",
            ),
            (
                "fn_schema_edges",
                "target_kind",
                "ALTER TABLE fn_schema_edges ADD COLUMN target_kind TEXT NOT NULL DEFAULT 'schema'",
            ),
            (
                "fn_schema_edges",
                "target_id",
                "ALTER TABLE fn_schema_edges ADD COLUMN target_id TEXT NOT NULL DEFAULT ''",
            ),
            ("steps", "line", "ALTER TABLE steps ADD COLUMN line INTEGER"),
            (
                "steps",
                "end_line",
                "ALTER TABLE steps ADD COLUMN end_line INTEGER",
            ),
            (
                "steps",
                "code_hash",
                "ALTER TABLE steps ADD COLUMN code_hash TEXT",
            ),
            (
                "assistant_messages",
                "reply_to_seq",
                "ALTER TABLE assistant_messages ADD COLUMN reply_to_seq INTEGER",
            ),
            (
                "assistant_messages",
                "reply_snippet",
                "ALTER TABLE assistant_messages ADD COLUMN reply_snippet TEXT",
            ),
            (
                "assistant_messages",
                "model",
                "ALTER TABLE assistant_messages ADD COLUMN model TEXT",
            ),
            (
                "assistant_messages",
                "usage_json",
                "ALTER TABLE assistant_messages ADD COLUMN usage_json TEXT",
            ),
            (
                "assistant_messages",
                "duration_ms",
                "ALTER TABLE assistant_messages ADD COLUMN duration_ms INTEGER",
            ),
            (
                "assistant_messages",
                "origin",
                "ALTER TABLE assistant_messages ADD COLUMN origin TEXT",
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
        let agent_events_have_session = connection
            .prepare("PRAGMA table_info(agent_events)")?
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?
            .iter()
            .any(|name| name == "session_id");
        if !agent_events_have_session {
            // Schema 18: namespace execution scopes/events/traces by assistant session
            // so `s2` in two projects can never overwrite or broadcast into each other.
            connection.pragma_update(None, "foreign_keys", "OFF")?;
            let transaction = connection.unchecked_transaction()?;
            transaction.execute_batch(
                r#"
                CREATE TABLE agent_scopes_v18 (
                    session_id TEXT NOT NULL REFERENCES assistant_sessions(id) ON DELETE CASCADE,
                    id TEXT NOT NULL,
                    assistant_seq INTEGER NOT NULL,
                    parent_scope_id TEXT,
                    mode TEXT NOT NULL,
                    status TEXT NOT NULL,
                    title TEXT NOT NULL DEFAULT '',
                    opened_at TEXT NOT NULL,
                    sealed_at TEXT,
                    seal_reason TEXT,
                    PRIMARY KEY (session_id, id)
                );
                INSERT INTO agent_scopes_v18
                    (session_id, id, assistant_seq, parent_scope_id, mode, status, title,
                     opened_at, sealed_at, seal_reason)
                SELECT session_id, id, assistant_seq, parent_scope_id, mode, status, title,
                       opened_at, sealed_at, seal_reason
                FROM agent_scopes;
                CREATE TABLE agent_events_v18 (
                    id TEXT PRIMARY KEY,
                    session_id TEXT NOT NULL,
                    scope_id TEXT NOT NULL,
                    seq INTEGER NOT NULL,
                    kind TEXT NOT NULL,
                    call_id TEXT,
                    payload_json TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    UNIQUE(session_id, scope_id, seq),
                    FOREIGN KEY (session_id, scope_id)
                        REFERENCES agent_scopes_v18(session_id, id) ON DELETE CASCADE
                );
                INSERT INTO agent_events_v18
                    (id, session_id, scope_id, seq, kind, call_id, payload_json, created_at)
                SELECT e.id, s.session_id, e.scope_id, e.seq, e.kind, e.call_id, e.payload_json, e.created_at
                FROM agent_events e
                JOIN agent_scopes s ON s.id = e.scope_id;
                CREATE TABLE agent_traces_v18 (
                    session_id TEXT NOT NULL,
                    scope_id TEXT NOT NULL,
                    seq INTEGER NOT NULL,
                    stage TEXT NOT NULL,
                    message TEXT NOT NULL,
                    data_json TEXT,
                    created_at TEXT NOT NULL,
                    PRIMARY KEY (session_id, scope_id, seq),
                    FOREIGN KEY (session_id, scope_id)
                        REFERENCES agent_scopes_v18(session_id, id) ON DELETE CASCADE
                );
                INSERT INTO agent_traces_v18
                    (session_id, scope_id, seq, stage, message, data_json, created_at)
                SELECT s.session_id, t.scope_id, t.seq, t.stage, t.message, t.data_json, t.created_at
                FROM agent_traces t
                JOIN agent_scopes s ON s.id = t.scope_id;
                DROP TABLE agent_events;
                DROP TABLE agent_traces;
                DROP TABLE agent_scopes;
                ALTER TABLE agent_scopes_v18 RENAME TO agent_scopes;
                ALTER TABLE agent_events_v18 RENAME TO agent_events;
                ALTER TABLE agent_traces_v18 RENAME TO agent_traces;
                CREATE INDEX agent_scopes_session ON agent_scopes(session_id, assistant_seq);
                CREATE INDEX agent_events_scope_seq ON agent_events(session_id, scope_id, seq);
                CREATE INDEX agent_traces_scope_seq ON agent_traces(session_id, scope_id, seq);
                "#,
            )?;
            transaction.commit()?;
            connection.pragma_update(None, "foreign_keys", "ON")?;
        }
        let assistant_sessions_have_owner = connection
            .prepare("PRAGMA table_info(assistant_sessions)")?
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?
            .iter()
            .any(|name| name == "owner_key");
        if !assistant_sessions_have_owner {
            // Schema 28: one session per `(scope_id, owner_key)` so a persistent
            // watcher session can coexist with the human thread. Existing rows
            // belong to the human and migrate as `main`.
            connection.pragma_update(None, "foreign_keys", "OFF")?;
            let transaction = connection.unchecked_transaction()?;
            transaction.execute_batch(
                r#"
                CREATE TABLE assistant_sessions_v28 (
                    id TEXT PRIMARY KEY,
                    scope_id TEXT NOT NULL,
                    owner_key TEXT NOT NULL DEFAULT 'main',
                    culture_notes TEXT NOT NULL DEFAULT '',
                    compaction_mode TEXT NOT NULL DEFAULT 'deterministic',
                    token_ceiling INTEGER NOT NULL DEFAULT 200000,
                    focus_seq INTEGER NOT NULL DEFAULT 0,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    UNIQUE(scope_id, owner_key)
                );
                INSERT INTO assistant_sessions_v28
                    (id, scope_id, owner_key, culture_notes, compaction_mode,
                     token_ceiling, focus_seq, created_at, updated_at)
                SELECT id, scope_id, 'main', culture_notes, compaction_mode,
                       token_ceiling, focus_seq, created_at, updated_at
                FROM assistant_sessions;
                DROP TABLE assistant_sessions;
                ALTER TABLE assistant_sessions_v28 RENAME TO assistant_sessions;
                "#,
            )?;
            transaction.commit()?;
            connection.pragma_update(None, "foreign_keys", "ON")?;
        }
        // Schema 30: explicit author kind plus optional sub-anchor columns on
        // annotations. Existing rows belong to their recorded author and carry
        // no anchor, so both columns are additive ALTERs.
        let annotation_columns: Vec<String> = connection
            .prepare("PRAGMA table_info(annotations)")?
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let has_author_kind = annotation_columns.iter().any(|name| name == "author_kind");
        let has_anchor_json = annotation_columns.iter().any(|name| name == "anchor_json");
        if !has_author_kind {
            connection.execute_batch(
                "ALTER TABLE annotations ADD COLUMN author_kind TEXT NOT NULL DEFAULT 'user';
                 UPDATE annotations SET author_kind = CASE WHEN author = 'agent' THEN 'agent' ELSE 'user' END;",
            )?;
        }
        if !has_anchor_json {
            connection.execute_batch("ALTER TABLE annotations ADD COLUMN anchor_json TEXT;")?;
        }
        // Schema 34: planning links (goal quotes, strategy and work links). Every
        // column is additive so existing rows load with empty links/defaults.
        let columns_for = |table: &str| -> Result<Vec<String>> {
            Ok(connection
                .prepare(&format!("PRAGMA table_info({table})"))?
                .query_map([], |row| row.get::<_, String>(1))?
                .collect::<rusqlite::Result<Vec<_>>>()?)
        };
        for (table, column, ddl) in [
            (
                "plan_patches",
                "goal_refs_json",
                "ALTER TABLE plan_patches ADD COLUMN goal_refs_json TEXT NOT NULL DEFAULT '[]'",
            ),
            (
                "annotations",
                "plan_id",
                "ALTER TABLE annotations ADD COLUMN plan_id TEXT",
            ),
            (
                "annotations",
                "patch_id",
                "ALTER TABLE annotations ADD COLUMN patch_id TEXT",
            ),
            (
                "change_blueprints",
                "plan_id",
                "ALTER TABLE change_blueprints ADD COLUMN plan_id TEXT",
            ),
            (
                "change_blueprints",
                "patch_id",
                "ALTER TABLE change_blueprints ADD COLUMN patch_id TEXT",
            ),
            (
                "change_blueprints",
                "strategy_id",
                "ALTER TABLE change_blueprints ADD COLUMN strategy_id TEXT NOT NULL DEFAULT ''",
            ),
            (
                "project_goal_state",
                "active_strategy_id",
                "ALTER TABLE project_goal_state ADD COLUMN active_strategy_id TEXT NOT NULL DEFAULT 'feature-pipeline'",
            ),
            (
                "ask_user_questions",
                "answers_json",
                "ALTER TABLE ask_user_questions ADD COLUMN answers_json TEXT",
            ),
        ] {
            if !columns_for(table)?.iter().any(|name| name == column) {
                connection.execute_batch(ddl)?;
            }
        }
        // Schema 38: archived custom skills and explicit strategy-selection marker.
        if !columns_for("skills")?.iter().any(|name| name == "archived") {
            connection.execute_batch(
                "ALTER TABLE skills ADD COLUMN archived INTEGER NOT NULL DEFAULT 0",
            )?;
        }
        if !columns_for("project_goal_state")?
            .iter()
            .any(|name| name == "active_strategy_explicit")
        {
            connection.execute_batch(
                "ALTER TABLE project_goal_state ADD COLUMN active_strategy_explicit INTEGER NOT NULL DEFAULT 0",
            )?;
        }
        // Schema 39: explicit target-session owner metadata on waits/questions and
        // the append-only work receipt/cadence ledger tables. Existing rows inherit
        // the owning assistant session's owner key (main for legacy rows).
        for (table, column, ddl) in [
            (
                "session_waits",
                "owner_key",
                "ALTER TABLE session_waits ADD COLUMN owner_key TEXT NOT NULL DEFAULT 'main'",
            ),
            (
                "ask_user_questions",
                "owner_key",
                "ALTER TABLE ask_user_questions ADD COLUMN owner_key TEXT NOT NULL DEFAULT 'main'",
            ),
        ] {
            if !columns_for(table)?.iter().any(|name| name == column) {
                connection.execute_batch(ddl)?;
            }
        }
        for table in ["session_waits", "ask_user_questions"] {
            connection.execute_batch(&format!(
                "UPDATE {table}
                 SET owner_key = COALESCE(
                     (SELECT owner_key FROM assistant_sessions
                      WHERE id = {table}.assistant_session_id),
                     'main')"
            ))?;
        }
        // Created after the v17 -> v18 rebuild because legacy event/trace tables lack session_id.
        connection.execute_batch(
            r#"
            CREATE INDEX IF NOT EXISTS agent_events_scope_seq
                ON agent_events(session_id, scope_id, seq);
            CREATE INDEX IF NOT EXISTS agent_traces_scope_seq
                ON agent_traces(session_id, scope_id, seq);
            "#,
        )?;
        // Backfill the discriminator/id columns for stores created before D-34.
        connection.execute(
            "UPDATE fn_schema_edges
             SET target_kind = CASE WHEN COALESCE(target_kind, '') = '' THEN 'schema' ELSE target_kind END,
                 target_id = CASE WHEN COALESCE(target_id, '') = '' THEN target_schema_id ELSE target_id END",
            [],
        )?;
        // Carry pre-kernel OpenCode session bindings into the generic engine table.
        connection.execute(
            "INSERT OR IGNORE INTO engine_sessions
                 (engine_id, assistant_session_id, external_session_id, directory, created_at, updated_at)
             SELECT 'opencode', assistant_session_id, opencode_session_id, directory, created_at, updated_at
             FROM opencode_sessions",
            [],
        )?;
        super::watcher_builtins::seed_builtin_watchers(&connection)?;
        connection.execute(
            "INSERT INTO meta (key, value) VALUES ('schema_version', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [STORE_SCHEMA_VERSION.to_string()],
        )?;
        Ok(())
    }
}

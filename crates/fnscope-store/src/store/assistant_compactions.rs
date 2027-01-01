//! Conversation compaction checkpoints persisted beside the message archive.
//!
//! Full messages stay in `assistant_messages`; a compaction row only remembers
//! the summary and the highest seq it replaces so prompt assembly can skip it.

use crate::*;
use anyhow::{bail, Context, Result};
use chrono::Utc;
use rusqlite::{params, OptionalExtension};

/// Shared column order for `assistant_compactions` reads.
const COMPACTION_COLUMNS: &str = "id, assistant_session_id, project_scope_id, owner_key, \
    through_seq, reason, status, summary, tokens_before, tokens_after, keep_tokens, model, \
    created_at, completed_at";

/// Maps one `assistant_compactions` row in the shared column order.
pub(crate) fn map_assistant_compaction(
    row: &rusqlite::Row<'_>,
) -> rusqlite::Result<AssistantCompaction> {
    Ok(AssistantCompaction {
        id: row.get(0)?,
        assistant_session_id: row.get(1)?,
        project_scope_id: row.get(2)?,
        owner_key: row.get(3)?,
        through_seq: row.get(4)?,
        reason: row.get(5)?,
        status: row.get(6)?,
        summary: row.get(7)?,
        tokens_before: row.get(8)?,
        tokens_after: row.get(9)?,
        keep_tokens: row.get(10)?,
        model: row.get(11)?,
        created_at: row.get(12)?,
        completed_at: row.get(13)?,
    })
}

impl Store {
    /// Inserts a new running compaction row and returns the stored copy.
    pub fn insert_assistant_compaction(
        &self,
        compaction: &AssistantCompaction,
    ) -> Result<AssistantCompaction> {
        if !matches!(compaction.reason.as_str(), "auto" | "manual" | "overflow") {
            bail!("unknown compaction reason: {}", compaction.reason);
        }
        if compaction.through_seq < 0 {
            bail!("compaction through_seq must not be negative");
        }
        if compaction.keep_tokens < 0 {
            bail!("compaction keep_tokens must not be negative");
        }
        let mut next = compaction.clone();
        if next.id.trim().is_empty() {
            next.id = new_assistant_id("ac");
        }
        if next.status.trim().is_empty() {
            next.status = "running".to_owned();
        }
        if next.owner_key.trim().is_empty() {
            next.owner_key = MAIN_SESSION_OWNER.to_owned();
        }
        if next.created_at.trim().is_empty() {
            next.created_at = Utc::now().to_rfc3339();
        }
        next.completed_at = None;
        let connection = self.lock();
        connection.execute(
            "INSERT INTO assistant_compactions
                 (id, assistant_session_id, project_scope_id, owner_key, through_seq, reason,
                  status, summary, tokens_before, tokens_after, keep_tokens, model, created_at,
                  completed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, NULL)",
            params![
                next.id,
                next.assistant_session_id,
                next.project_scope_id,
                next.owner_key,
                next.through_seq,
                next.reason,
                next.status,
                next.summary,
                next.tokens_before,
                next.tokens_after,
                next.keep_tokens,
                next.model,
                next.created_at,
            ],
        )?;
        Ok(next)
    }

    /// Marks one compaction completed with its summary and final token estimate.
    pub fn complete_assistant_compaction(
        &self,
        id: &str,
        summary: &str,
        tokens_after: i64,
    ) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let connection = self.lock();
        let changed = connection.execute(
            "UPDATE assistant_compactions
             SET status = 'completed', summary = ?2, tokens_after = ?3, completed_at = ?4
             WHERE id = ?1",
            params![id, summary, tokens_after, &now],
        )?;
        if changed == 0 {
            bail!("unknown assistant compaction: {id}");
        }
        Ok(())
    }

    /// Marks one compaction failed; the error text is kept in `summary` for diagnosis.
    pub fn fail_assistant_compaction(&self, id: &str, error: &str) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let connection = self.lock();
        let changed = connection.execute(
            "UPDATE assistant_compactions
             SET status = 'failed', summary = ?2, completed_at = ?3
             WHERE id = ?1",
            params![id, error, &now],
        )?;
        if changed == 0 {
            bail!("unknown assistant compaction: {id}");
        }
        Ok(())
    }

    /// Returns the newest completed checkpoint for a session, when one exists.
    pub fn latest_completed_assistant_compaction(
        &self,
        assistant_session_id: &str,
    ) -> Result<Option<AssistantCompaction>> {
        let connection = self.lock();
        Ok(connection
            .query_row(
                &format!(
                    "SELECT {COMPACTION_COLUMNS} FROM assistant_compactions
                     WHERE assistant_session_id = ?1 AND status = 'completed'
                     ORDER BY through_seq DESC, created_at DESC, id DESC LIMIT 1"
                ),
                [assistant_session_id],
                map_assistant_compaction,
            )
            .optional()?)
    }

    /// Lists every compaction row for one session oldest-first.
    pub fn list_assistant_compactions(
        &self,
        assistant_session_id: &str,
    ) -> Result<Vec<AssistantCompaction>> {
        let connection = self.lock();
        let mut statement = connection.prepare(&format!(
            "SELECT {COMPACTION_COLUMNS} FROM assistant_compactions
             WHERE assistant_session_id = ?1 ORDER BY created_at ASC, id ASC"
        ))?;
        let rows = statement.query_map([assistant_session_id], map_assistant_compaction)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Reads one compaction row by id, mainly for tests and diagnostics.
    pub fn get_assistant_compaction(&self, id: &str) -> Result<Option<AssistantCompaction>> {
        let connection = self.lock();
        Ok(connection
            .query_row(
                &format!("SELECT {COMPACTION_COLUMNS} FROM assistant_compactions WHERE id = ?1"),
                [id],
                map_assistant_compaction,
            )
            .optional()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_db(label: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "fnscope-compaction-store-{label}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("temp dir");
        dir.join("fnscope.db")
    }

    fn sample(session_id: &str, through_seq: i64) -> AssistantCompaction {
        AssistantCompaction {
            assistant_session_id: session_id.to_owned(),
            project_scope_id: "/projects/demo".to_owned(),
            owner_key: "main".to_owned(),
            through_seq,
            reason: "auto".to_owned(),
            status: "running".to_owned(),
            tokens_before: 50_000,
            keep_tokens: 15_000,
            model: Some("test/model".to_owned()),
            ..AssistantCompaction::default()
        }
    }

    #[test]
    fn schema_36_compaction_rows_round_trip_complete_fail_and_list() {
        let db = temp_db("crud");
        let store = Store::open(&db).expect("open store");
        let version: String = store
            .lock()
            .query_row(
                "SELECT value FROM meta WHERE key = 'schema_version'",
                [],
                |row| row.get(0),
            )
            .expect("schema version");
        assert_eq!(version, "38");
        let session = store
            .get_or_create_assistant_session("/projects/demo")
            .expect("session");

        let first = store
            .insert_assistant_compaction(&sample(&session.id, 4))
            .expect("insert first");
        assert!(first.id.starts_with("ac_"));
        assert_eq!(first.status, "running");
        assert!(first.completed_at.is_none());
        store
            .complete_assistant_compaction(&first.id, "## Objective\n- Ship compaction", 12_000)
            .expect("complete");
        let loaded = store
            .get_assistant_compaction(&first.id)
            .expect("read")
            .expect("row");
        assert_eq!(loaded.status, "completed");
        assert_eq!(loaded.summary, "## Objective\n- Ship compaction");
        assert_eq!(loaded.tokens_after, 12_000);
        assert!(loaded.completed_at.is_some());

        let second = store
            .insert_assistant_compaction(&sample(&session.id, 8))
            .expect("insert second");
        store
            .fail_assistant_compaction(&second.id, "provider unavailable")
            .expect("fail");
        let failed = store
            .get_assistant_compaction(&second.id)
            .expect("read failed")
            .expect("row");
        assert_eq!(failed.status, "failed");
        assert_eq!(failed.summary, "provider unavailable");
        assert!(failed.completed_at.is_some());

        let latest = store
            .latest_completed_assistant_compaction(&session.id)
            .expect("latest")
            .expect("completed row");
        assert_eq!(latest.id, first.id);
        let listed = store.list_assistant_compactions(&session.id).expect("list");
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].id, first.id);
        assert_eq!(listed[1].id, second.id);
        drop(store);
        let _ = fs::remove_dir_all(db.parent().expect("dir"));
    }

    #[test]
    fn compaction_rows_cascade_on_session_delete_and_do_not_break_old_stores() {
        let db = temp_db("migrate");
        {
            let connection = rusqlite::Connection::open(&db).expect("seed old db");
            connection
                .execute_batch(
                    "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                     INSERT INTO meta (key, value) VALUES ('schema_version', '35');
                     CREATE TABLE assistant_sessions (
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
                     );",
                )
                .expect("old schema");
        }
        let store = Store::open(&db).expect("migrate old store");
        let session = store
            .get_or_create_assistant_session("/projects/migrate")
            .expect("session");
        let row = store
            .insert_assistant_compaction(&sample(&session.id, 2))
            .expect("insert after migration");
        store
            .complete_assistant_compaction(&row.id, "summary", 100)
            .expect("complete");
        assert!(store
            .delete_assistant_session_for_owner("/projects/migrate", "main")
            .expect("delete session"));
        assert!(store
            .list_assistant_compactions(&session.id)
            .expect("list")
            .is_empty());
        drop(store);
        let _ = fs::remove_dir_all(db.parent().expect("dir"));
    }

    #[test]
    fn insert_rejects_unknown_reason_and_negative_budget() {
        let db = temp_db("validate");
        let store = Store::open(&db).expect("open store");
        let session = store
            .get_or_create_assistant_session("/projects/validate")
            .expect("session");
        let mut bad_reason = sample(&session.id, 1);
        bad_reason.reason = "magic".to_owned();
        assert!(store.insert_assistant_compaction(&bad_reason).is_err());
        let mut bad_keep = sample(&session.id, 1);
        bad_keep.keep_tokens = -1;
        assert!(store.insert_assistant_compaction(&bad_keep).is_err());
        let missing = AssistantCompaction {
            assistant_session_id: "as_missing".to_owned(),
            ..sample("as_missing", 1)
        };
        let _ = missing;
        drop(store);
        let _ = fs::remove_dir_all(db.parent().expect("dir"));
    }
}

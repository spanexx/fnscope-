//! Crash-safe turn journal, recovery helpers and suspended-turn listing.

use super::durability_journal::{
    bound_terminal_payload, delete_turn_journal, is_terminal_journal_step, redact_journal_value,
    write_terminal_turn_summary,
};
use crate::*;
use anyhow::{bail, Context, Result};
use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde_json::Value;

/// One append-only journal step for a durable turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DurabilityJournalEntry {
    /// Stable `jrn_<hex>` identity.
    pub id: String,
    /// Canonical project root.
    pub project_scope_id: String,
    /// Assistant session that owns the turn, when bound.
    pub assistant_session_id: Option<String>,
    /// Durable turn id (`trn_<hex>`).
    pub turn_id: String,
    /// Event kind, e.g. `started`, `checkpoint`, `suspended`, `resumed`.
    pub kind: String,
    /// Lifecycle status at the journal step.
    pub status: String,
    /// JSON checkpoint payload.
    pub checkpoint_json: String,
    /// Creation instant.
    pub created_at: String,
}

fn map_journal(row: &rusqlite::Row<'_>) -> rusqlite::Result<DurabilityJournalEntry> {
    Ok(DurabilityJournalEntry {
        id: row.get(0)?,
        project_scope_id: row.get(1)?,
        assistant_session_id: row.get(2)?,
        turn_id: row.get(3)?,
        kind: row.get(4)?,
        status: row.get(5)?,
        checkpoint_json: row.get(6)?,
        created_at: row.get(7)?,
    })
}

impl Store {
    /// Appends one redacted durable turn checkpoint and compacts terminal steps.
    pub fn append_durability_journal(
        &self,
        project_scope_id: &str,
        assistant_session_id: Option<&str>,
        turn_id: &str,
        kind: &str,
        status: &str,
        checkpoint: &Value,
    ) -> Result<DurabilityJournalEntry> {
        if kind.trim().is_empty() || status.trim().is_empty() {
            bail!("durability journal kind and status must not be empty");
        }
        let id = new_assistant_id("jrn");
        let now = Utc::now().to_rfc3339();
        let mut safe_checkpoint = checkpoint.clone();
        redact_journal_value(&mut safe_checkpoint);
        if is_terminal_journal_step(kind, status) {
            bound_terminal_payload(&mut safe_checkpoint, status);
        }
        let payload = safe_checkpoint.to_string();
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        transaction.execute(
            "INSERT INTO durability_journal
                 (id, project_scope_id, assistant_session_id, turn_id, kind, status,
                  checkpoint_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                &id,
                project_scope_id,
                assistant_session_id,
                turn_id,
                kind,
                status,
                &payload,
                &now
            ],
        )?;
        if is_terminal_journal_step(kind, status) {
            transaction.execute(
                "DELETE FROM durability_journal WHERE turn_id = ?1 AND id != ?2",
                params![turn_id, &id],
            )?;
        }
        transaction.commit()?;
        Ok(DurabilityJournalEntry {
            id,
            project_scope_id: project_scope_id.to_owned(),
            assistant_session_id: assistant_session_id.map(str::to_owned),
            turn_id: turn_id.to_owned(),
            kind: kind.to_owned(),
            status: status.to_owned(),
            checkpoint_json: payload,
            created_at: now,
        })
    }

    /// Lists one turn's journal steps oldest-first.
    pub fn list_durability_journal(&self, turn_id: &str) -> Result<Vec<DurabilityJournalEntry>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id, project_scope_id, assistant_session_id, turn_id, kind, status,
                    checkpoint_json, created_at
             FROM durability_journal WHERE turn_id = ?1
             ORDER BY created_at ASC, id ASC",
        )?;
        let rows = statement.query_map([turn_id], map_journal)?;
        let mut entries = Vec::new();
        for row in rows {
            entries.push(row?);
        }
        Ok(entries)
    }

    /// Returns the newest checkpoint payload for one turn, when any exists.
    pub fn latest_turn_checkpoint(&self, turn_id: &str) -> Result<Option<Value>> {
        Ok(self
            .list_durability_journal(turn_id)?
            .into_iter()
            .rev()
            .find_map(|entry| serde_json::from_str(&entry.checkpoint_json).ok()))
    }

    /// Lists one project's turns with a given status, newest first.
    pub fn list_turns_by_status(
        &self,
        project_scope_id: &str,
        status: &str,
    ) -> Result<Vec<TurnRecord>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id, project_scope_id, owner_key, origin, owner_kind, status,
                    queued_at, started_at, finished_at, assistant_session_id,
                    user_seq, assistant_seq, scope_id, error, updated_at
             FROM turns WHERE project_scope_id = ?1 AND status = ?2
             ORDER BY updated_at DESC, id DESC",
        )?;
        let rows = statement.query_map(params![project_scope_id, status], map_turn_record)?;
        let mut turns = Vec::new();
        for row in rows {
            turns.push(row?);
        }
        Ok(turns)
    }

    /// Parks every turn left queued/running by a dead process as `suspended`.
    ///
    /// Recovery deliberately never re-executes a stale turn: the caller gets the
    /// rows back and can resume read-only work or discard destructive work with
    /// explicit user consent. State is written in one transaction with a
    /// journal step so the checkpoint cannot be lost between the turn and log.
    pub fn suspend_dangling_turns(&self) -> Result<Vec<TurnRecord>> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let now = Utc::now().to_rfc3339();
        let rows = {
            let mut statement = transaction.prepare(
                "SELECT id, project_scope_id, owner_key, origin, owner_kind, status,
                        queued_at, started_at, finished_at, assistant_session_id,
                        user_seq, assistant_seq, scope_id, error, updated_at
                 FROM turns WHERE status IN ('queued', 'running')
                 ORDER BY queued_at ASC, id ASC",
            )?;
            let mapped = statement.query_map([], map_turn_record)?;
            let mut turns = Vec::new();
            for row in mapped {
                turns.push(row?);
            }
            turns
        };
        for turn in &rows {
            transaction.execute(
                "UPDATE turns SET
                     status = 'suspended',
                     finished_at = COALESCE(finished_at, ?1),
                     error = COALESCE(error, 'server restarted while the turn was active'),
                     updated_at = ?1
                 WHERE id = ?2",
                params![&now, &turn.id],
            )?;
            let checkpoint = serde_json::json!({
                "summary": "Turn was in flight when the server stopped and was parked for explicit recovery.",
                "previousStatus": turn.status,
                "ownerKey": turn.owner_key,
                "ownerKind": turn.owner_kind,
                "sessionId": turn.assistant_session_id,
                "scopeId": turn.scope_id,
                "interruptedAt": now,
            });
            transaction.execute(
                "INSERT INTO durability_journal
                     (id, project_scope_id, assistant_session_id, turn_id, kind, status,
                      checkpoint_json, created_at)
                 VALUES (?1, ?2, ?3, ?4, 'suspended', 'suspended', ?5, ?6)",
                params![
                    new_assistant_id("jrn"),
                    &turn.project_scope_id,
                    &turn.assistant_session_id,
                    &turn.id,
                    checkpoint.to_string(),
                    &now
                ],
            )?;
        }
        transaction.commit()?;
        let mut suspended = Vec::with_capacity(rows.len());
        for mut turn in rows {
            turn.status = "suspended".to_owned();
            if turn.finished_at.is_none() {
                turn.finished_at = Some(now.clone());
            }
            if turn.error.is_none() {
                turn.error = Some("server restarted while the turn was active".to_owned());
            }
            turn.updated_at = now.clone();
            suspended.push(turn);
        }
        Ok(suspended)
    }

    /// Explicitly discards one suspended turn; the caller owns the approval decision.
    pub fn discard_turn(&self, id: &str, reason: &str) -> Result<()> {
        let connection = self.lock();
        let now = Utc::now().to_rfc3339();
        let changed = connection.execute(
            "UPDATE turns SET status = 'cancelled', finished_at = COALESCE(finished_at, ?2),
                 error = ?3, updated_at = ?2
             WHERE id = ?1 AND status = 'suspended'",
            params![id, &now, reason],
        )?;
        if changed == 0 {
            let exists: Option<String> = connection
                .query_row("SELECT status FROM turns WHERE id = ?1", [id], |row| {
                    row.get(0)
                })
                .optional()?;
            match exists {
                Some(status) => bail!("turn {id} is not suspended (current status: {status})"),
                None => bail!("unknown turn: {id}"),
            }
        }
        delete_turn_journal(&connection, id)?;
        write_terminal_turn_summary(&connection, id, "cancelled", Some(reason))?;
        Ok(())
    }

    /// True when a turn is in a terminal or parked state that must not be auto-run.
    pub fn turn_is_parked(&self, id: &str) -> Result<bool> {
        let connection = self.lock();
        let status: Option<String> = connection
            .query_row("SELECT status FROM turns WHERE id = ?1", [id], |row| {
                row.get(0)
            })
            .optional()?;
        Ok(matches!(
            status.as_deref(),
            Some("suspended" | "cancelled" | "completed" | "failed" | "interrupted")
        ))
    }

    /// Reads the checkpoint summary used by the recovery UI.
    pub fn turn_recovery_summary(&self, turn_id: &str) -> Result<Option<String>> {
        let Some(value) = self.latest_turn_checkpoint(turn_id)? else {
            return Ok(None);
        };
        if let Some(summary) = value.get("summary").and_then(Value::as_str) {
            return Ok(Some(summary.to_owned()));
        }
        let request = value.get("request");
        let question = request
            .and_then(|request| request.get("question"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|question| !question.is_empty());
        let origin = value
            .get("origin")
            .and_then(Value::as_str)
            .or_else(|| {
                request
                    .and_then(|request| request.get("origin"))
                    .and_then(Value::as_str)
            })
            .map(str::trim)
            .filter(|origin| !origin.is_empty());
        let mut summary = match question {
            Some(question) => format!(
                "Parked turn checkpoint: {}",
                question.chars().take(240).collect::<String>()
            ),
            None => "Parked turn checkpoint is available for explicit review.".to_owned(),
        };
        if let Some(origin) = origin {
            summary.push_str(&format!(" (origin: {origin})"));
        }
        Ok(Some(summary))
    }
}

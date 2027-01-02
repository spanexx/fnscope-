//! Durable waits, user questions, sub-agent messages and Code Mode REPL snapshots.

use crate::*;
use anyhow::{bail, Result};
use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde_json::Value;

/// One persisted event-driven wait belonging to a session/turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionWaitRecord {
    pub id: String,
    pub project_scope_id: String,
    pub assistant_session_id: String,
    pub owner_key: String,
    pub turn_id: String,
    pub wait_kind: String,
    pub predicate_json: String,
    pub status: String,
    pub wake_payload_json: Option<String>,
    pub due_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// One structured question waiting for a user's answer (or already answered).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskUserQuestionRecord {
    pub id: String,
    pub project_scope_id: String,
    pub assistant_session_id: String,
    pub owner_key: String,
    pub turn_id: String,
    pub question_json: String,
    pub status: String,
    pub answer_text: Option<String>,
    pub answer_choice: Option<String>,
    pub answers_json: Option<String>,
    pub created_at: String,
    pub answered_at: Option<String>,
}

/// One queued message sent to a durable sub-agent session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubagentMessageRecord {
    pub id: String,
    pub project_scope_id: String,
    pub parent_session_id: String,
    pub child_session_id: String,
    pub turn_id: Option<String>,
    pub sender: String,
    pub text: String,
    pub status: String,
    pub created_at: String,
    pub delivered_at: Option<String>,
}

/// Maximum stored REPL snapshot size; larger snapshots are skipped.
pub const MAX_REPL_SNAPSHOT_BYTES: usize = 512 * 1024;

/// Persisted Code Mode REPL state for one session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplSnapshotRecord {
    pub session_id: String,
    pub project_scope_id: String,
    pub engine_id: String,
    pub snapshot_json: String,
    pub bytes: i64,
    pub updated_at: String,
}

/// Deletes one assistant session's builtin and engine-prefixed snapshot rows.
pub(crate) fn delete_repl_snapshots_for_session_on(
    connection: &rusqlite::Connection,
    session_id: &str,
) -> Result<usize> {
    Ok(connection.execute(
        "DELETE FROM repl_snapshots
         WHERE session_id = ?1
            OR (length(session_id) > length(?1)
                AND substr(session_id, length(session_id) - length(?1) + 1) = ?1
                AND substr(session_id, length(session_id) - length(?1), 1) = ':')",
        [session_id],
    )?)
}

fn map_wait(row: &rusqlite::Row<'_>) -> rusqlite::Result<SessionWaitRecord> {
    Ok(SessionWaitRecord {
        id: row.get(0)?,
        project_scope_id: row.get(1)?,
        assistant_session_id: row.get(2)?,
        owner_key: row.get(3)?,
        turn_id: row.get(4)?,
        wait_kind: row.get(5)?,
        predicate_json: row.get(6)?,
        status: row.get(7)?,
        wake_payload_json: row.get(8)?,
        due_at: row.get(9)?,
        created_at: row.get(10)?,
        updated_at: row.get(11)?,
    })
}

fn map_subagent_message(row: &rusqlite::Row<'_>) -> rusqlite::Result<SubagentMessageRecord> {
    Ok(SubagentMessageRecord {
        id: row.get(0)?,
        project_scope_id: row.get(1)?,
        parent_session_id: row.get(2)?,
        child_session_id: row.get(3)?,
        turn_id: row.get(4)?,
        sender: row.get(5)?,
        text: row.get(6)?,
        status: row.get(7)?,
        created_at: row.get(8)?,
        delivered_at: row.get(9)?,
    })
}

impl Store {
    /// Persists a wait predicate; the wake engine owns firing and status transitions.
    pub fn create_session_wait(
        &self,
        project_scope_id: &str,
        assistant_session_id: &str,
        turn_id: &str,
        wait_kind: &str,
        predicate: &Value,
        due_at: Option<&str>,
    ) -> Result<SessionWaitRecord> {
        let id = new_assistant_id("wat");
        let now = Utc::now().to_rfc3339();
        let predicate_json = predicate.to_string();
        let connection = self.lock();
        let owner_key = session_owner_key_in(&connection, assistant_session_id)?;
        connection.execute(
            "INSERT INTO session_waits
                 (id, project_scope_id, assistant_session_id, owner_key, turn_id, wait_kind,
                  predicate_json, status, due_at, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'waiting', ?8, ?9, ?9)",
            params![
                &id,
                project_scope_id,
                assistant_session_id,
                &owner_key,
                turn_id,
                wait_kind,
                &predicate_json,
                due_at,
                &now
            ],
        )?;
        Ok(SessionWaitRecord {
            id,
            project_scope_id: project_scope_id.to_owned(),
            assistant_session_id: assistant_session_id.to_owned(),
            owner_key,
            turn_id: turn_id.to_owned(),
            wait_kind: wait_kind.to_owned(),
            predicate_json,
            status: "waiting".to_owned(),
            wake_payload_json: None,
            due_at: due_at.map(str::to_owned),
            created_at: now.clone(),
            updated_at: now,
        })
    }

    /// Lists active waits oldest-first for startup recovery and scheduling.
    pub fn list_session_waits(&self, status: &str) -> Result<Vec<SessionWaitRecord>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id, project_scope_id, assistant_session_id, owner_key, turn_id, wait_kind,
                    predicate_json, status, wake_payload_json, due_at, created_at, updated_at
             FROM session_waits WHERE status = ?1 ORDER BY created_at ASC, id ASC",
        )?;
        let rows = statement.query_map([status], map_wait)?;
        let mut waits = Vec::new();
        for row in rows {
            waits.push(row?);
        }
        Ok(waits)
    }

    /// Reads one wait by id.
    pub fn get_session_wait(&self, id: &str) -> Result<Option<SessionWaitRecord>> {
        let connection = self.lock();
        Ok(connection
            .query_row(
                "SELECT id, project_scope_id, assistant_session_id, owner_key, turn_id, wait_kind,
                        predicate_json, status, wake_payload_json, due_at, created_at, updated_at
                 FROM session_waits WHERE id = ?1",
                [id],
                map_wait,
            )
            .optional()?)
    }

    /// Atomically finishes one waiting predicate; returns false when another worker won.
    pub fn finish_session_wait(
        &self,
        id: &str,
        status: &str,
        wake_payload: Option<&Value>,
    ) -> Result<bool> {
        if !matches!(status, "fired" | "cancelled" | "failed" | "expired") {
            bail!("unknown wait terminal status: {status}");
        }
        let now = Utc::now().to_rfc3339();
        let payload = wake_payload.map(Value::to_string);
        let connection = self.lock();
        let changed = connection.execute(
            "UPDATE session_waits SET status = ?2, wake_payload_json = ?3, updated_at = ?4
             WHERE id = ?1 AND status = 'waiting'",
            params![id, status, payload, &now],
        )?;
        Ok(changed > 0)
    }

    /// Enqueues one durable message for a sub-agent session.
    pub fn enqueue_subagent_message(
        &self,
        project_scope_id: &str,
        parent_session_id: &str,
        child_session_id: &str,
        turn_id: Option<&str>,
        sender: &str,
        text: &str,
    ) -> Result<SubagentMessageRecord> {
        let id = new_assistant_id("sbm");
        let now = Utc::now().to_rfc3339();
        let connection = self.lock();
        connection.execute(
            "INSERT INTO subagent_messages
                 (id, project_scope_id, parent_session_id, child_session_id, turn_id,
                  sender, text, status, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'queued', ?8)",
            params![
                &id,
                project_scope_id,
                parent_session_id,
                child_session_id,
                turn_id,
                sender,
                text,
                &now
            ],
        )?;
        Ok(SubagentMessageRecord {
            id,
            project_scope_id: project_scope_id.to_owned(),
            parent_session_id: parent_session_id.to_owned(),
            child_session_id: child_session_id.to_owned(),
            turn_id: turn_id.map(str::to_owned),
            sender: sender.to_owned(),
            text: text.to_owned(),
            status: "queued".to_owned(),
            created_at: now,
            delivered_at: None,
        })
    }

    /// Lists messages for one sub-agent, oldest-first.
    pub fn list_subagent_messages(
        &self,
        child_session_id: &str,
    ) -> Result<Vec<SubagentMessageRecord>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id, project_scope_id, parent_session_id, child_session_id, turn_id,
                    sender, text, status, created_at, delivered_at
             FROM subagent_messages WHERE child_session_id = ?1
             ORDER BY created_at ASC, id ASC",
        )?;
        let rows = statement.query_map([child_session_id], map_subagent_message)?;
        let mut messages = Vec::new();
        for row in rows {
            messages.push(row?);
        }
        Ok(messages)
    }

    /// Marks a queued sub-agent message delivered.
    pub fn deliver_subagent_message(&self, id: &str) -> Result<bool> {
        let now = Utc::now().to_rfc3339();
        let connection = self.lock();
        let changed = connection.execute(
            "UPDATE subagent_messages SET status = 'delivered', delivered_at = ?2
             WHERE id = ?1 AND status = 'queued'",
            params![id, &now],
        )?;
        Ok(changed > 0)
    }

    /// Stores or replaces one session's Code Mode REPL snapshot within the size cap.
    pub fn put_repl_snapshot(
        &self,
        session_id: &str,
        project_scope_id: &str,
        engine_id: &str,
        snapshot_json: &str,
    ) -> Result<()> {
        if snapshot_json.len() > MAX_REPL_SNAPSHOT_BYTES {
            bail!(
                "REPL snapshot is {} bytes; the limit is {MAX_REPL_SNAPSHOT_BYTES}",
                snapshot_json.len()
            );
        }
        let now = Utc::now().to_rfc3339();
        let connection = self.lock();
        connection.execute(
            "INSERT INTO repl_snapshots
                 (session_id, project_scope_id, engine_id, snapshot_json, bytes, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(session_id) DO UPDATE SET
                 project_scope_id = excluded.project_scope_id,
                 engine_id = excluded.engine_id,
                 snapshot_json = excluded.snapshot_json,
                 bytes = excluded.bytes,
                 updated_at = excluded.updated_at",
            params![
                session_id,
                project_scope_id,
                engine_id,
                snapshot_json,
                snapshot_json.len() as i64,
                &now
            ],
        )?;
        Ok(())
    }

    /// Reads one session's persisted REPL snapshot.
    pub fn get_repl_snapshot(&self, session_id: &str) -> Result<Option<ReplSnapshotRecord>> {
        let connection = self.lock();
        Ok(connection
            .query_row(
                "SELECT session_id, project_scope_id, engine_id, snapshot_json, bytes, updated_at
                 FROM repl_snapshots WHERE session_id = ?1",
                [session_id],
                |row| {
                    Ok(ReplSnapshotRecord {
                        session_id: row.get(0)?,
                        project_scope_id: row.get(1)?,
                        engine_id: row.get(2)?,
                        snapshot_json: row.get(3)?,
                        bytes: row.get(4)?,
                        updated_at: row.get(5)?,
                    })
                },
            )
            .optional()?)
    }

    /// Deletes one exact snapshot row key (used for the builtin session key).
    pub fn delete_repl_snapshot(&self, session_id: &str) -> Result<()> {
        let connection = self.lock();
        connection.execute(
            "DELETE FROM repl_snapshots WHERE session_id = ?1",
            [session_id],
        )?;
        Ok(())
    }

    /// Deletes every engine snapshot row belonging to one assistant session.
    pub fn delete_repl_snapshots_for_session(&self, session_id: &str) -> Result<usize> {
        let connection = self.lock();
        delete_repl_snapshots_for_session_on(&connection, session_id)
    }
}

#[cfg(test)]
#[path = "target_session_tests.rs"]
mod target_session_tests;

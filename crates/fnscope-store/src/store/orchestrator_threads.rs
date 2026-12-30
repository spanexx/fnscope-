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
    pub turn_id: String,
    pub question_json: String,
    pub status: String,
    pub answer_text: Option<String>,
    pub answer_choice: Option<String>,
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

fn map_wait(row: &rusqlite::Row<'_>) -> rusqlite::Result<SessionWaitRecord> {
    Ok(SessionWaitRecord {
        id: row.get(0)?,
        project_scope_id: row.get(1)?,
        assistant_session_id: row.get(2)?,
        turn_id: row.get(3)?,
        wait_kind: row.get(4)?,
        predicate_json: row.get(5)?,
        status: row.get(6)?,
        wake_payload_json: row.get(7)?,
        due_at: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

fn map_question(row: &rusqlite::Row<'_>) -> rusqlite::Result<AskUserQuestionRecord> {
    Ok(AskUserQuestionRecord {
        id: row.get(0)?,
        project_scope_id: row.get(1)?,
        assistant_session_id: row.get(2)?,
        turn_id: row.get(3)?,
        question_json: row.get(4)?,
        status: row.get(5)?,
        answer_text: row.get(6)?,
        answer_choice: row.get(7)?,
        created_at: row.get(8)?,
        answered_at: row.get(9)?,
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
        connection.execute(
            "INSERT INTO session_waits
                 (id, project_scope_id, assistant_session_id, turn_id, wait_kind,
                  predicate_json, status, due_at, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'waiting', ?7, ?8, ?8)",
            params![
                &id,
                project_scope_id,
                assistant_session_id,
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
            "SELECT id, project_scope_id, assistant_session_id, turn_id, wait_kind,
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
                "SELECT id, project_scope_id, assistant_session_id, turn_id, wait_kind,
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

    /// Persists one structured question for the current turn.
    pub fn create_ask_user_question(
        &self,
        project_scope_id: &str,
        assistant_session_id: &str,
        turn_id: &str,
        question: &Value,
    ) -> Result<AskUserQuestionRecord> {
        let id = new_assistant_id("ask");
        let now = Utc::now().to_rfc3339();
        let question_json = question.to_string();
        let connection = self.lock();
        connection.execute(
            "INSERT INTO ask_user_questions
                 (id, project_scope_id, assistant_session_id, turn_id, question_json,
                  status, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 'pending', ?6)",
            params![
                &id,
                project_scope_id,
                assistant_session_id,
                turn_id,
                &question_json,
                &now
            ],
        )?;
        Ok(AskUserQuestionRecord {
            id,
            project_scope_id: project_scope_id.to_owned(),
            assistant_session_id: assistant_session_id.to_owned(),
            turn_id: turn_id.to_owned(),
            question_json,
            status: "pending".to_owned(),
            answer_text: None,
            answer_choice: None,
            created_at: now,
            answered_at: None,
        })
    }

    /// Lists questions for one session, oldest-first.
    pub fn list_ask_user_questions(
        &self,
        assistant_session_id: &str,
    ) -> Result<Vec<AskUserQuestionRecord>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id, project_scope_id, assistant_session_id, turn_id, question_json,
                    status, answer_text, answer_choice, created_at, answered_at
             FROM ask_user_questions WHERE assistant_session_id = ?1
             ORDER BY created_at ASC, id ASC",
        )?;
        let rows = statement.query_map([assistant_session_id], map_question)?;
        let mut questions = Vec::new();
        for row in rows {
            questions.push(row?);
        }
        Ok(questions)
    }

    /// Reads one question by id.
    pub fn get_ask_user_question(&self, id: &str) -> Result<Option<AskUserQuestionRecord>> {
        let connection = self.lock();
        Ok(connection
            .query_row(
                "SELECT id, project_scope_id, assistant_session_id, turn_id, question_json,
                        status, answer_text, answer_choice, created_at, answered_at
                 FROM ask_user_questions WHERE id = ?1",
                [id],
                map_question,
            )
            .optional()?)
    }

    /// Records an answer once; returns false if already answered or missing.
    pub fn answer_ask_user_question(
        &self,
        id: &str,
        answer_text: &str,
        answer_choice: Option<&str>,
    ) -> Result<bool> {
        let now = Utc::now().to_rfc3339();
        let connection = self.lock();
        let changed = connection.execute(
            "UPDATE ask_user_questions SET status = 'answered', answer_text = ?2,
                 answer_choice = ?3, answered_at = ?4
             WHERE id = ?1 AND status = 'pending'",
            params![id, answer_text, answer_choice, &now],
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

    /// Stores or replaces one session's Code Mode REPL snapshot.
    pub fn put_repl_snapshot(
        &self,
        session_id: &str,
        project_scope_id: &str,
        engine_id: &str,
        snapshot_json: &str,
    ) -> Result<()> {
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

    /// Deletes one session's REPL snapshot (used when a session is closed/reset).
    pub fn delete_repl_snapshot(&self, session_id: &str) -> Result<()> {
        let connection = self.lock();
        connection.execute(
            "DELETE FROM repl_snapshots WHERE session_id = ?1",
            [session_id],
        )?;
        Ok(())
    }
}

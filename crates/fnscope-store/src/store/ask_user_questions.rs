//! Durable structured-question lifecycle: create, list, answer, reject and supersede.

use crate::*;
use anyhow::Result;
use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde_json::Value;

const QUESTION_COLUMNS: &str =
    "id, project_scope_id, assistant_session_id, owner_key, turn_id, question_json, \
     status, answer_text, answer_choice, answers_json, created_at, answered_at";

fn map_question(row: &rusqlite::Row<'_>) -> rusqlite::Result<AskUserQuestionRecord> {
    Ok(AskUserQuestionRecord {
        id: row.get(0)?,
        project_scope_id: row.get(1)?,
        assistant_session_id: row.get(2)?,
        owner_key: row.get(3)?,
        turn_id: row.get(4)?,
        question_json: row.get(5)?,
        status: row.get(6)?,
        answer_text: row.get(7)?,
        answer_choice: row.get(8)?,
        answers_json: row.get(9)?,
        created_at: row.get(10)?,
        answered_at: row.get(11)?,
    })
}

impl Store {
    /// Persists one grouped question request and supersedes older pending asks in the session.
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
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let owner_key = session_owner_key_in(&tx, assistant_session_id)?;
        tx.execute(
            "UPDATE ask_user_questions SET status = 'superseded', answered_at = ?2
             WHERE assistant_session_id = ?1 AND status = 'pending'",
            params![assistant_session_id, &now],
        )?;
        tx.execute(
            "INSERT INTO ask_user_questions
                 (id, project_scope_id, assistant_session_id, owner_key, turn_id, question_json,
                  status, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'pending', ?7)",
            params![
                &id,
                project_scope_id,
                assistant_session_id,
                &owner_key,
                turn_id,
                &question_json,
                &now
            ],
        )?;
        tx.commit()?;
        Ok(AskUserQuestionRecord {
            id,
            project_scope_id: project_scope_id.to_owned(),
            assistant_session_id: assistant_session_id.to_owned(),
            owner_key,
            turn_id: turn_id.to_owned(),
            question_json,
            status: "pending".to_owned(),
            answer_text: None,
            answer_choice: None,
            answers_json: None,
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
        let mut statement = connection.prepare(&format!(
            "SELECT {QUESTION_COLUMNS} FROM ask_user_questions
             WHERE assistant_session_id = ?1 ORDER BY created_at ASC, id ASC"
        ))?;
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
                &format!("SELECT {QUESTION_COLUMNS} FROM ask_user_questions WHERE id = ?1"),
                [id],
                map_question,
            )
            .optional()?)
    }

    /// Records the legacy single-string answer once; returns false if no longer pending.
    pub fn answer_ask_user_question(
        &self,
        id: &str,
        answer_text: &str,
        answer_choice: Option<&str>,
    ) -> Result<bool> {
        self.answer_ask_user_questions(id, None, answer_text, answer_choice)
    }

    /// Atomically answers a pending request; returns false when another caller won the race.
    pub fn answer_ask_user_questions(
        &self,
        id: &str,
        answers_json: Option<&str>,
        answer_text: &str,
        answer_choice: Option<&str>,
    ) -> Result<bool> {
        let now = Utc::now().to_rfc3339();
        let connection = self.lock();
        let changed = connection.execute(
            "UPDATE ask_user_questions SET status = 'answered', answer_text = ?2,
                 answer_choice = ?3, answers_json = ?4, answered_at = ?5
             WHERE id = ?1 AND status = 'pending'",
            params![id, answer_text, answer_choice, answers_json, &now],
        )?;
        Ok(changed > 0)
    }

    /// Restores a pending question when the continuation turn could not be started.
    pub fn reopen_ask_user_question(&self, id: &str) -> Result<bool> {
        let connection = self.lock();
        let changed = connection.execute(
            "UPDATE ask_user_questions SET status = 'pending', answer_text = NULL,
                 answer_choice = NULL, answers_json = NULL, answered_at = NULL
             WHERE id = ?1 AND status = 'answered'",
            [id],
        )?;
        Ok(changed > 0)
    }

    /// Marks one pending request rejected (dismissed); returns false when already settled.
    pub fn reject_ask_user_question(&self, id: &str, reason: Option<&str>) -> Result<bool> {
        let now = Utc::now().to_rfc3339();
        let connection = self.lock();
        let changed = connection.execute(
            "UPDATE ask_user_questions SET status = 'rejected', answer_text = ?2,
                 answered_at = ?3 WHERE id = ?1 AND status = 'pending'",
            params![id, reason, &now],
        )?;
        Ok(changed > 0)
    }

    /// Clears older pending questions in a session once one request is settled.
    pub fn supersede_pending_ask_user_questions(
        &self,
        assistant_session_id: &str,
        except_id: Option<&str>,
    ) -> Result<usize> {
        let now = Utc::now().to_rfc3339();
        let connection = self.lock();
        let changed = connection.execute(
            "UPDATE ask_user_questions SET status = 'superseded', answered_at = ?2
             WHERE assistant_session_id = ?1 AND status = 'pending'
               AND (?3 IS NULL OR id <> ?3)",
            params![assistant_session_id, &now, except_id],
        )?;
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn question_store_claims_answers_once_and_supersedes_stale_pending_rows() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("fnscope-question-store-{stamp}.db"));
        let store = Store::open(&path).expect("open");
        let first = store
            .create_ask_user_question(
                "/projects/q",
                "as_q",
                "trn_1",
                &json!({"questions":[{"question":"One?","header":"One","options":[]}]}),
            )
            .expect("first");
        let second = store
            .create_ask_user_question(
                "/projects/q",
                "as_q",
                "trn_2",
                &json!({"questions":[{"question":"Two?","header":"Two","options":[]}]}),
            )
            .expect("second");
        assert_eq!(
            store
                .get_ask_user_question(&first.id)
                .expect("get")
                .expect("row")
                .status,
            "superseded"
        );
        let encoded = r#"[["Yes"],["custom","second"]]"#;
        assert!(store
            .answer_ask_user_questions(&second.id, Some(encoded), "Yes", Some("Yes"))
            .expect("answer"));
        assert!(!store
            .answer_ask_user_questions(&second.id, Some(encoded), "No", None)
            .expect("second answer refused"));
        let stored = store
            .get_ask_user_question(&second.id)
            .expect("get")
            .expect("row");
        assert_eq!(stored.status, "answered");
        assert_eq!(stored.answers_json.as_deref(), Some(encoded));
        assert!(store.reopen_ask_user_question(&second.id).expect("reopen"));
        let reopened = store
            .get_ask_user_question(&second.id)
            .expect("get")
            .expect("row");
        assert_eq!(reopened.status, "pending");
        assert!(reopened.answers_json.is_none());
        assert!(store
            .reject_ask_user_question(&second.id, None)
            .expect("reject"));
        assert_eq!(
            store
                .get_ask_user_question(&second.id)
                .expect("get")
                .expect("row")
                .status,
            "rejected"
        );
        let _ = std::fs::remove_file(path);
    }
}

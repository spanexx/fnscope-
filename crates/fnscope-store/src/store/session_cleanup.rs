//! Session-scoped cleanup for watcher resets and project-forget preparation.

use crate::*;
use anyhow::Result;
use rusqlite::{params, OptionalExtension};

impl Store {
    /// Lists assistant session ids belonging to a scope key or its derived scope id.
    pub fn assistant_session_ids_for_scope(&self, scope_id: &str) -> Result<Vec<String>> {
        let derived = scope_id_for_root(scope_id);
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id FROM assistant_sessions
             WHERE scope_id = ?1 OR scope_id = ?2
             ORDER BY created_at ASC, id ASC",
        )?;
        let rows = statement.query_map(params![scope_id, &derived], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Lists REPL snapshot keys persisted for one project scope or derived scope id.
    pub fn repl_snapshot_keys_for_project(&self, project_scope_id: &str) -> Result<Vec<String>> {
        let derived = scope_id_for_root(project_scope_id);
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT session_id FROM repl_snapshots
             WHERE project_scope_id = ?1 OR project_scope_id = ?2",
        )?;
        let rows = statement.query_map(params![project_scope_id, &derived], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Deletes one `(scope, owner)` session and every derived work row for its owner tree.
    pub fn delete_assistant_session_for_owner(
        &self,
        scope_id: &str,
        owner_key: &str,
    ) -> Result<bool> {
        let owner_key = normalize_session_owner(owner_key)?;
        let derived_scope = scope_id_for_root(scope_id);
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let tx = &transaction;

        let session_id: Option<String> = tx
            .query_row(
                "SELECT id FROM assistant_sessions WHERE scope_id = ?1 AND owner_key = ?2",
                params![scope_id, &owner_key],
                |row| row.get(0),
            )
            .optional()?;
        let session_id = session_id.unwrap_or_default();

        let agent_ids: Vec<String> = {
            let mut statement = tx.prepare(
                "WITH RECURSIVE owned(id) AS (
                    SELECT id FROM agent_sessions
                    WHERE project_scope_id IN (?1, ?2)
                      AND (owner_key = ?3
                           OR (?4 <> '' AND parent_session_id = ?4))
                    UNION
                    SELECT a.id FROM agent_sessions a
                    JOIN owned o ON a.parent_session_id = o.id
                 )
                 SELECT id FROM owned",
            )?;
            let rows = statement.query_map(
                params![scope_id, &derived_scope, &owner_key, &session_id],
                |row| row.get::<_, String>(0),
            )?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };

        let mut cleaned = 0usize;
        for id in &agent_ids {
            cleaned += tx.execute("DELETE FROM worker_assignments WHERE session_id = ?1", [id])?;
            cleaned += tx.execute("DELETE FROM worker_leases WHERE session_id = ?1", [id])?;
            cleaned += tx.execute(
                "DELETE FROM subagent_messages
                 WHERE child_session_id = ?1 OR parent_session_id = ?1",
                [id],
            )?;
            cleaned += tx.execute("DELETE FROM agent_sessions WHERE id = ?1", [id])?;
        }

        let mut snapshot_sessions = agent_ids.clone();
        if !session_id.is_empty() {
            snapshot_sessions.push(session_id.clone());
        }
        for id in &snapshot_sessions {
            cleaned += tx.execute(
                "DELETE FROM repl_snapshots
                 WHERE session_id = ?1
                    OR substr(session_id, -length(?1) - 1) = ':' || ?1",
                [id],
            )?;
        }

        let turn_ids: Vec<String> = {
            let mut statement = tx.prepare(
                "SELECT id FROM turns
                 WHERE (?1 <> '' AND assistant_session_id = ?1)
                    OR (project_scope_id IN (?2, ?3) AND owner_key = ?4)",
            )?;
            let rows = statement.query_map(
                params![&session_id, scope_id, &derived_scope, &owner_key],
                |row| row.get::<_, String>(0),
            )?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        for id in &turn_ids {
            cleaned += tx.execute("DELETE FROM durability_journal WHERE turn_id = ?1", [id])?;
            cleaned += tx.execute("DELETE FROM turns WHERE id = ?1", [id])?;
        }
        if !session_id.is_empty() {
            cleaned += tx.execute(
                "DELETE FROM durability_journal WHERE assistant_session_id = ?1",
                [&session_id],
            )?;
        }

        for table in ["session_waits", "ask_user_questions"] {
            cleaned += tx.execute(
                &format!(
                    "DELETE FROM {table}
                     WHERE (?1 <> '' AND assistant_session_id = ?1)
                        OR (project_scope_id IN (?2, ?3) AND owner_key = ?4)"
                ),
                params![&session_id, scope_id, &derived_scope, &owner_key],
            )?;
        }

        if !session_id.is_empty() {
            cleaned += tx.execute(
                "DELETE FROM subagent_messages
                 WHERE parent_session_id = ?1 OR child_session_id = ?1",
                [&session_id],
            )?;
            cleaned += tx.execute(
                "DELETE FROM work_receipts
                 WHERE project_scope_id IN (?1, ?2)
                   AND (actor = ?3 OR payload_json LIKE '%' || ?3 || '%')",
                params![scope_id, &derived_scope, &session_id],
            )?;
        }
        cleaned += tx.execute(
            "DELETE FROM work_receipts
             WHERE project_scope_id IN (?1, ?2) AND actor = ?3",
            params![scope_id, &derived_scope, &owner_key],
        )?;
        for id in &agent_ids {
            cleaned += tx.execute(
                "DELETE FROM work_receipts
                 WHERE project_scope_id IN (?1, ?2)
                   AND payload_json LIKE '%' || ?3 || '%'",
                params![scope_id, &derived_scope, id],
            )?;
        }

        if !session_id.is_empty() {
            for table in [
                "agent_events",
                "agent_traces",
                "agent_scopes",
                "assistant_compactions",
                "session_inbox",
                "assistant_messages",
                "agent_permission_rules",
            ] {
                let column = match table {
                    "assistant_compactions" | "session_inbox" => "assistant_session_id",
                    _ => "session_id",
                };
                cleaned += tx.execute(
                    &format!("DELETE FROM {table} WHERE {column} = ?1"),
                    [&session_id],
                )?;
            }
            cleaned += tx.execute(
                "DELETE FROM opencode_sessions WHERE assistant_session_id = ?1",
                [&session_id],
            )?;
            cleaned += tx.execute(
                "DELETE FROM engine_sessions WHERE assistant_session_id = ?1",
                [&session_id],
            )?;
        }

        let deleted = tx.execute(
            "DELETE FROM assistant_sessions
             WHERE scope_id IN (?1, ?2) AND owner_key = ?3",
            params![scope_id, &derived_scope, &owner_key],
        )?;
        transaction.commit()?;
        Ok(deleted > 0 || cleaned > 0)
    }
}

#[cfg(test)]
#[path = "cleanup_tests.rs"]
mod tests;

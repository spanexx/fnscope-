//! OpenCode child-session registration and terminal status bookkeeping.
//!
//! Leaves parent turn translation in `opencode.rs`; this module owns only the
//! mapping from OpenCode task children to durable `agent_sessions` rows.

use super::*;

impl TurnState {
    /// Links one OpenCode child session to its own fnscope scope and tree row.
    ///
    /// The child keeps a separate emitter, so its thoughts and tools land in
    /// `s<parent>.<k>` and never leak into the parent's final answer.
    pub(super) fn register_child(
        &mut self,
        child_id: &str,
        call_id: &str,
        input: &Value,
        emitter: &mut Emitter,
    ) {
        if self.child_sessions.contains_key(child_id) {
            return;
        }
        let Some(assistant_seq) = emitter
            .scope_id
            .strip_prefix('s')
            .and_then(|rest| rest.split('.').next())
            .and_then(|seq| seq.parse::<i64>().ok())
        else {
            return;
        };
        self.next_child += 1;
        let child_scope = format!("{}.{}", emitter.scope_id, self.next_child);
        let label = input
            .get("description")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .unwrap_or("Sub-agent")
            .to_owned();
        let _ = emitter.store.open_agent_scope(
            &child_scope,
            &emitter.session_id,
            assistant_seq,
            Some(&emitter.scope_id),
            "build",
            &label,
        );
        let now = chrono::Utc::now().to_rfc3339();
        if let Ok(row) = emitter
            .store
            .register_agent_session(&fnscope_store::AgentSession {
                id: String::new(),
                project_scope_id: self.project_scope_id.clone(),
                session_kind: "subagent".to_owned(),
                parent_session_id: None,
                parent_action_id: Some(call_id.to_owned()),
                owner_key: Some(format!("subagent:{child_id}")),
                engine_id: "opencode".to_owned(),
                external_session_id: Some(child_id.to_owned()),
                event_scope_id: child_scope.clone(),
                label,
                interaction_mode: "read_only".to_owned(),
                model: None,
                thinking: None,
                status: "running".to_owned(),
                created_at: now.clone(),
                updated_at: now,
            })
        {
            self.child_rows.insert(child_id.to_owned(), row.id);
        }
        self.child_sessions.insert(child_id.to_owned(), child_scope);
    }

    /// Records the terminal state on a child row when its task tool closes.
    pub(super) fn set_child_status(&self, store: &Store, child_id: &str, status: &str) {
        let Some(row_id) = self.child_rows.get(child_id) else {
            return;
        };
        let _ = store.update_agent_session(
            &self.project_scope_id,
            row_id,
            Some(status),
            None,
            None,
            None,
        );
    }

    /// Parks every child row still active when the parent turn ends.
    pub(super) fn finish_child_rows(&self, store: &Store, status: &str) {
        for row_id in self.child_rows.values() {
            let _ = store.update_agent_session(
                &self.project_scope_id,
                row_id,
                Some(status),
                None,
                None,
                None,
            );
        }
    }
}

//! Read helpers shared by planning and implementation-flow watchers.

use crate::*;
use anyhow::Result;
use serde_json::Value;

impl Store {
    /// Latest `TasksUpdated` payload for any assistant session in this project.
    pub fn latest_project_tasks(&self, root: &Path) -> Result<Option<Value>> {
        let key = canonical_root(root)?;
        let connection = self.lock();
        let payload: Option<String> = connection
            .query_row(
                "SELECT e.payload_json FROM agent_events e
                 JOIN assistant_sessions a ON a.id = e.session_id
                 WHERE a.scope_id = ?1 AND e.kind = 'TasksUpdated'
                 ORDER BY e.created_at DESC, e.seq DESC
                 LIMIT 1",
                [key],
                |row| row.get(0),
            )
            .optional()?;
        Ok(payload.and_then(|text| serde_json::from_str::<Value>(&text).ok()))
    }
}

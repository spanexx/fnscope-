//! Read-only model-facing clock and work-receipt query (`clock.get`).

use std::sync::Arc;

use fnscope_agent::{Tool, ToolCall, ToolRegistry, ToolResult, ToolSpec};
use fnscope_store::Store;
use serde_json::json;

/// Registers `clock.get` with the project scope its snapshot should describe.
pub(crate) fn register(registry: &mut ToolRegistry, store: Arc<Store>, project_scope_id: String) {
    registry.register(Box::new(ClockTool {
        store,
        project_scope_id,
    }));
}

struct ClockTool {
    store: Arc<Store>,
    project_scope_id: String,
}

impl Tool for ClockTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "clock.get",
            "Read the current local/UTC time, elapsed deltas from the latest work receipts \
             (edits, passing tests, watcher nudges, human input, worker runs) and cadence \
             counters for this project and globally.",
            &[],
        )
    }

    fn execute(&self, _call: &ToolCall) -> ToolResult {
        match self.store.clock_snapshot(&self.project_scope_id) {
            Ok(snapshot) => {
                let summary = format!(
                    "clock {} ({} receipt kinds, {} counters)",
                    snapshot.now,
                    snapshot.receipts.len(),
                    snapshot.counters.len()
                );
                let data = serde_json::to_value(&snapshot).unwrap_or_else(|_| json!({}));
                ToolResult::done(summary, data)
            }
            Err(error) => ToolResult::failed(format!("could not read the clock snapshot: {error}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fnscope_store::{RECEIPT_LAST_EDIT, RECEIPT_LAST_USER_INPUT};
    use serde_json::json;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn clock_tool_returns_receipts_and_counters_without_writing() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("fnscope-clock-tool-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let store = Arc::new(Store::open(dir.join("fnscope.db")).expect("store"));
        let project = dir.to_string_lossy().to_string();
        store
            .append_work_receipt(
                &project,
                RECEIPT_LAST_EDIT,
                Some("agent"),
                "wrote src/a.ts",
                &json!({ "path": "src/a.ts" }),
            )
            .expect("edit receipt");
        store
            .append_work_receipt(
                &project,
                RECEIPT_LAST_USER_INPUT,
                Some("human"),
                "fix it",
                &json!({}),
            )
            .expect("input receipt");
        let tool = ClockTool {
            store: Arc::clone(&store),
            project_scope_id: project.clone(),
        };
        let result = tool.execute(&ToolCall {
            id: "call-clock".to_owned(),
            name: "clock.get".to_owned(),
            args: json!({}),
        });
        assert!(result.ok, "{}", result.summary);
        assert_eq!(result.data["scopeKey"], project);
        assert_eq!(result.data["receipts"].as_array().map(Vec::len), Some(2));
        assert_eq!(result.data["receipts"][0]["kind"], RECEIPT_LAST_EDIT);
        assert!(result.data["counters"]
            .as_array()
            .is_some_and(|rows| rows.iter().any(|row| row["counterKey"] == "receipts.total")));
        assert_eq!(
            store
                .list_work_receipts(Some(&project), None, 10)
                .expect("list")
                .len(),
            2
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}

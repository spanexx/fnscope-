//! Native strategy tools: list, read and select the active implementation flow.

use fnscope_agent::{Tool, ToolCall, ToolResult, ToolSpec};
use fnscope_store::Store;
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;

/// One strategy tool bound to a project root and store.
pub struct StrategyTool {
    name: &'static str,
    root: PathBuf,
    store: Arc<Store>,
}

impl StrategyTool {
    /// Builds one strategy tool for the canonical catalog name.
    pub fn new(name: &'static str, root: impl Into<PathBuf>, store: Arc<Store>) -> Self {
        Self {
            name,
            root: root.into(),
            store,
        }
    }
}

impl Tool for StrategyTool {
    fn spec(&self) -> ToolSpec {
        super::goal_spec::spec(self.name)
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let root = self.root.as_path();
        let strategy_id = call
            .args
            .get("strategyId")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty());
        match self.name {
            "strategy.list" => {
                let state = match self.store.goal_state(root) {
                    Ok(state) => state,
                    Err(error) => {
                        return ToolResult::failed(format!("could not read goal state: {error}"))
                    }
                };
                let manifest = match self.store.strategy_manifest_status(root) {
                    Ok(manifest) => manifest,
                    Err(error) => {
                        return ToolResult::failed(format!(
                            "could not read strategy manifest: {error}"
                        ))
                    }
                };
                let archived = match self.store.list_archived_skills(root) {
                    Ok(skills) => skills,
                    Err(error) => {
                        return ToolResult::failed(format!(
                            "could not list archived skills: {error}"
                        ))
                    }
                };
                match self.store.list_execution_strategies(root) {
                    Ok(strategies) => ToolResult::done(
                        format!(
                            "{} strategy(ies); active {}; manifest {}",
                            strategies.len(),
                            state.active_strategy_id,
                            if manifest.valid { "valid" } else { "invalid" }
                        ),
                        json!({
                            "strategies": strategies,
                            "activeStrategyId": state.active_strategy_id,
                            "manifest": manifest,
                            "archivedSkills": archived
                        }),
                    ),
                    Err(error) => ToolResult::failed(format!("could not list strategies: {error}")),
                }
            }
            "strategy.get" => {
                let id = match strategy_id {
                    Some(id) => id.to_owned(),
                    None => match self.store.goal_state(root) {
                        Ok(state) => state.active_strategy_id,
                        Err(error) => {
                            return ToolResult::failed(format!(
                                "could not read goal state: {error}"
                            ))
                        }
                    },
                };
                let manifest = match self.store.strategy_manifest_status(root) {
                    Ok(manifest) => manifest,
                    Err(error) => {
                        return ToolResult::failed(format!(
                            "could not read strategy manifest: {error}"
                        ))
                    }
                };
                match self.store.get_execution_strategy(root, &id) {
                    Ok(Some(strategy)) => ToolResult::done(
                        format!("strategy {} ({})", strategy.name, strategy.id),
                        json!({ "strategy": strategy, "manifest": manifest }),
                    ),
                    Ok(None) => ToolResult::failed(format!("unknown strategy: {id}")),
                    Err(error) => ToolResult::failed(format!("could not read strategy: {error}")),
                }
            }
            "strategy.select" => {
                let Some(id) = strategy_id else {
                    return ToolResult::failed("strategyId is required");
                };
                match self.store.set_active_strategy(root, id) {
                    Ok(state) => {
                        let strategy = self
                            .store
                            .get_execution_strategy(root, &state.active_strategy_id)
                            .ok()
                            .flatten();
                        let manifest = self.store.strategy_manifest_status(root).ok();
                        ToolResult::done(
                            format!("active strategy is now {}", state.active_strategy_id),
                            json!({
                                "state": state,
                                "strategy": strategy,
                                "manifest": manifest
                            }),
                        )
                    }
                    Err(error) => ToolResult::failed(format!("could not select strategy: {error}")),
                }
            }
            other => ToolResult::failed(format!("unknown strategy tool: {other}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fnscope_agent::Tool;
    use fnscope_model::ProjectBlueprint;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    fn temp_project() -> (PathBuf, Arc<Store>) {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "fnscope-strategy-tool-{}-{stamp}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).expect("project dir");
        let store = Arc::new(Store::open(dir.join("fnscope.db")).expect("store"));
        store
            .create_project(
                &dir,
                &ProjectBlueprint {
                    name: "demo".to_owned(),
                    language: "Rust".to_owned(),
                    framework: None,
                    database: None,
                    notes: None,
                },
            )
            .expect("project");
        (dir, store)
    }

    fn call(name: &str, args: serde_json::Value) -> ToolCall {
        ToolCall {
            id: "call".to_owned(),
            name: name.to_owned(),
            args,
        }
    }

    #[test]
    fn strategy_tools_expose_routes_manifest_archived_and_select() {
        let (root, store) = temp_project();
        store
            .create_skill(&root, "Team plan", "Team", "Plan body.")
            .expect("skill");
        let yaml = "schemaVersion: 1\nid: team-flow\nname: Team Flow\nroutes:\n  new_feature:\n    skill: team-plan\n    required_docs: [GRILL, PRD-TRD, IMPL]\n  bug_or_gap:\n    skill: surgical-change\n    sync_docs: true\nsupporting_skills: [team-plan, tdd]\n";
        store.save_strategy_manifest(&root, yaml).expect("manifest");
        let list = StrategyTool::new("strategy.list", &root, Arc::clone(&store))
            .execute(&call("strategy.list", json!({})));
        assert!(list.ok, "{}", list.summary);
        assert_eq!(list.data["activeStrategyId"], "team-flow");
        assert_eq!(list.data["manifest"]["valid"], true);
        assert_eq!(list.data["manifest"]["source"], "project");
        assert!(list.data["archivedSkills"].is_array());
        let team = list.data["strategies"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"] == "team-flow")
            .expect("manifest strategy");
        assert_eq!(team["routes"]["new_feature"]["skill"], "team-plan");
        assert_eq!(team["routes"]["new_feature"]["required_docs"][0], "GRILL");
        assert_eq!(team["supportingSkills"][1], "tdd");

        let get = StrategyTool::new("strategy.get", &root, Arc::clone(&store))
            .execute(&call("strategy.get", json!({ "strategyId": "team-flow" })));
        assert!(get.ok, "{}", get.summary);
        assert_eq!(
            get.data["strategy"]["routes"]["new_feature"]["skill"],
            "team-plan"
        );
        assert_eq!(get.data["manifest"]["source"], "project");
        assert_eq!(
            get.data["manifest"]["missingSkills"]
                .as_array()
                .unwrap()
                .len(),
            0
        );

        let selected =
            StrategyTool::new("strategy.select", &root, Arc::clone(&store)).execute(&call(
                "strategy.select",
                json!({ "strategyId": "surgical-change" }),
            ));
        assert!(selected.ok, "{}", selected.summary);
        assert_eq!(
            selected.data["state"]["activeStrategyId"],
            "surgical-change"
        );
        assert_eq!(selected.data["strategy"]["id"], "surgical-change");
        assert_eq!(selected.data["manifest"]["source"], "project");
    }
}

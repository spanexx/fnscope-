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
                match self.store.list_execution_strategies(root) {
                    Ok(strategies) => ToolResult::done(
                        format!(
                            "{} strategy(ies); active {}",
                            strategies.len(),
                            state.active_strategy_id
                        ),
                        json!({
                            "strategies": strategies,
                            "activeStrategyId": state.active_strategy_id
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
                match self.store.get_execution_strategy(root, &id) {
                    Ok(Some(strategy)) => ToolResult::done(
                        format!("strategy {}", strategy.name),
                        json!({ "strategy": strategy }),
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
                    Ok(state) => ToolResult::done(
                        format!("active strategy is now {}", state.active_strategy_id),
                        json!({ "state": state }),
                    ),
                    Err(error) => ToolResult::failed(format!("could not select strategy: {error}")),
                }
            }
            other => ToolResult::failed(format!("unknown strategy tool: {other}")),
        }
    }
}

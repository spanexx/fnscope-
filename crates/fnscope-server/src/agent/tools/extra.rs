//! Strategy and Change Blueprint tools appended to the goal tool group.

use fnscope_agent::Tool;
use fnscope_store::Store;
use std::path::PathBuf;
use std::sync::Arc;

/// Registers the inbuilt strategy and change tools on the shared surface.
pub(super) fn extra_tools(root: PathBuf, store: Arc<Store>) -> Vec<Box<dyn Tool>> {
    let mut tools: Vec<Box<dyn Tool>> = ["strategy.list", "strategy.get", "strategy.select"]
        .into_iter()
        .map(|name| {
            Box::new(super::strategy::StrategyTool::new(
                name,
                root.clone(),
                Arc::clone(&store),
            )) as Box<dyn Tool>
        })
        .collect();
    tools.extend(
        ["change.list", "change.get", "change.preview"]
            .into_iter()
            .map(|name| {
                Box::new(super::change::ChangeTool::new(
                    name,
                    root.clone(),
                    Arc::clone(&store),
                )) as Box<dyn Tool>
            }),
    );
    tools
}

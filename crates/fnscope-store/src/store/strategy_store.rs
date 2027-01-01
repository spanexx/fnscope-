//! Execution strategy catalog: built-ins, `.agents/strategy.yaml` and legacy JSON.

use crate::*;
use anyhow::Result;
use fnscope_model::{
    builtin_strategies, is_builtin_strategy_id, strategy_from_manifest, ExecutionStrategy,
    DEFAULT_STRATEGY_ID, PIPELINE_STRATEGY_ID,
};

/// Valid legacy `.agents/strategies/*.json` executions, compatible with old projects.
pub(crate) fn legacy_strategies(root: &Path) -> Vec<ExecutionStrategy> {
    let base = canonical_root(root).unwrap_or_else(|_| root.display().to_string());
    let dir = PathBuf::from(base).join(".agents").join("strategies");
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|item| item.path()))
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("json"))
        .collect();
    files.sort();
    let mut strategies: Vec<ExecutionStrategy> = Vec::new();
    for path in files {
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(mut strategy) = serde_json::from_str::<ExecutionStrategy>(&text) else {
            continue;
        };
        let id = strategy.id.trim().to_owned();
        if id.is_empty()
            || !id
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
            || strategy.name.trim().is_empty()
            || strategy.instructions.trim().is_empty()
            || is_builtin_strategy_id(&id)
            || strategies.iter().any(|item| item.id == id)
        {
            continue;
        }
        strategy.id = id;
        if strategy.kind.trim().is_empty() {
            strategy.kind = "pipeline".to_owned();
        }
        if strategy.workflow.is_empty() {
            strategy.workflow = vec!["guarded-change".to_owned()];
        }
        strategy.builtin = false;
        strategy.source = "legacy".to_owned();
        strategies.push(strategy);
    }
    strategies
}

/// Ids of valid legacy JSON strategies, used by active-strategy precedence.
pub(crate) fn legacy_strategy_ids(root: &Path) -> Vec<String> {
    legacy_strategies(root)
        .into_iter()
        .map(|strategy| strategy.id)
        .collect()
}

impl Store {
    /// Lists code-owned strategies, a valid project manifest, then legacy JSON strategies.
    pub fn list_execution_strategies(&self, root: &Path) -> Result<Vec<ExecutionStrategy>> {
        let mut strategies = builtin_strategies();
        let status = self.manifest_status_for(root, true)?;
        if status.valid && status.source == "project" {
            if let Some(manifest) = &status.manifest {
                if !strategies.iter().any(|item| item.id == manifest.id) {
                    strategies.push(strategy_from_manifest(manifest));
                }
            }
        }
        for strategy in legacy_strategies(root) {
            if strategies.iter().any(|item| item.id == strategy.id) {
                continue;
            }
            strategies.push(strategy);
        }
        Ok(strategies)
    }

    /// Resolves one strategy by id, including the active manifest and legacy JSON.
    pub fn get_execution_strategy(
        &self,
        root: &Path,
        strategy_id: &str,
    ) -> Result<Option<ExecutionStrategy>> {
        let id = strategy_id.trim();
        if id.is_empty() {
            return Ok(Some(fnscope_model::feature_pipeline_strategy()));
        }
        Ok(self
            .list_execution_strategies(root)?
            .into_iter()
            .find(|item| item.id == id))
    }

    /// True when the strategy id is built-in, manifest-backed or a valid legacy manifest.
    pub fn strategy_known(&self, root: &Path, strategy_id: &str) -> bool {
        let id = strategy_id.trim();
        !id.is_empty()
            && self
                .get_execution_strategy(root, id)
                .ok()
                .flatten()
                .is_some()
    }

    /// Selects the project's active implementation strategy after validating it exists.
    pub fn set_active_strategy(&self, root: &Path, strategy_id: &str) -> Result<GoalState> {
        let id = strategy_id.trim();
        let (chosen, explicit) = if id.is_empty() {
            (DEFAULT_STRATEGY_ID.to_owned(), false)
        } else {
            if !self.strategy_known(root, id) {
                anyhow::bail!("unknown execution strategy: {id}");
            }
            (id.to_owned(), true)
        };
        let state = self.write_active_strategy(root, &chosen, explicit)?;
        self.effective_goal_state_for(root, state, explicit)
    }
}

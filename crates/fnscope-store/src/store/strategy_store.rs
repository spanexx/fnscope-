//! Execution strategy catalog: built-in plugins plus project `.agents/strategies/*.json`.

use crate::*;
use anyhow::Result;
use fnscope_model::{builtin_strategies, ExecutionStrategy, DEFAULT_STRATEGY_ID};

impl Store {
    /// Lists code-owned strategies first, then valid custom project manifests.
    pub fn list_execution_strategies(&self, root: &Path) -> Result<Vec<ExecutionStrategy>> {
        let mut strategies = builtin_strategies();
        let base = canonical_root(root).unwrap_or_else(|_| root.display().to_string());
        let dir = PathBuf::from(base).join(".agents").join("strategies");
        let Ok(entries) = fs::read_dir(&dir) else {
            return Ok(strategies);
        };
        let mut files: Vec<PathBuf> = entries
            .filter_map(|entry| entry.ok().map(|item| item.path()))
            .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("json"))
            .collect();
        files.sort();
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
            strategies.push(strategy);
        }
        Ok(strategies)
    }

    /// Resolves one strategy by id, including custom project manifests.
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

    /// True when the strategy id is built-in or a valid custom manifest.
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
        let id = if id.is_empty() {
            DEFAULT_STRATEGY_ID
        } else {
            id
        };
        if !self.strategy_known(root, id) {
            anyhow::bail!("unknown execution strategy: {id}");
        }
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let project_id = Self::project_id_in(&tx, root)?;
        let mut state = Self::load_goal_state(&tx, project_id)?;
        state.active_strategy_id = id.to_owned();
        let now = Utc::now().to_rfc3339();
        Self::write_goal_state(&tx, project_id, &state, &now)?;
        tx.commit()?;
        Ok(state)
    }
}

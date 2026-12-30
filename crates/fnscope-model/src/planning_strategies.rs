//! Inbuilt execution strategy plugins and their materialized skill packs.

use super::{SkillRecord, PIPELINE_STRATEGY_ID, SURGICAL_STRATEGY_ID};
use serde::{Deserialize, Serialize};

/// One detachable implementation workflow plugin (skill pack + steps + watcher mode).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionStrategy {
    /// Stable URL-safe id; also the materialized skill folder/id for builtins.
    #[serde(default)]
    pub id: String,
    /// Display name.
    #[serde(default)]
    pub name: String,
    /// Short description shown in settings and strategy lists.
    #[serde(default)]
    pub description: String,
    /// Instruction pack visible to coding agents.
    #[serde(default)]
    pub instructions: String,
    /// `pipeline` or `surgical`.
    #[serde(default)]
    pub kind: String,
    /// Default watcher mode paired with this strategy.
    #[serde(default = "default_strategy_mode")]
    pub watcher_mode: String,
    /// Ordered workflow steps the flow watcher checks.
    #[serde(default)]
    pub workflow: Vec<String>,
    /// True only for code-owned builtins.
    #[serde(default)]
    pub builtin: bool,
}

/// Default watcher mode for strategy manifests that omit it.
fn default_strategy_mode() -> String {
    "nudge".to_owned()
}

/// The inbuilt multi-step strategy: quoted goal -> plan patch -> tasks -> change.
pub fn feature_pipeline_strategy() -> ExecutionStrategy {
    ExecutionStrategy {
        id: PIPELINE_STRATEGY_ID.to_owned(),
        name: "Feature Pipeline".to_owned(),
        description: "Locked goal to quoted plan patch, linked tasks, guarded Change Blueprint and verified resolution.".to_owned(),
        instructions: "Implement new capabilities and multi-patch work with the feature pipeline.\n\
1. Read the approved goal and its deterministic areas; never edit the goal directly.\n\
2. Save ordered plan patches with plan.upsert, quoting each goal area in goalRefs and linking real schemaIds/draftIds/dependsOn; never mark a patch done while its schemaIds/draftIds are empty if the Blueprint has records.\n\
3. Before implementing a patch, mark it in_progress and write tasks with planId and patchId links.\n\
4. Route every code edit through a guarded Change Blueprint with strategyId \"feature-pipeline\", planId and patchId (exact oldText, replacement and baseHash).\n\
5. Apply only after baseHash verification, rescan (workspace.scanProject + blueprint.listSchemas), resolve linked annotations and backfill real scanned schemaIds/draftIds via plan.upsert, then mark the patch done.\n\
6. The flow watcher runs read-only checks; fix its findings before moving on.".to_owned(),
        kind: "pipeline".to_owned(),
        watcher_mode: "nudge".to_owned(),
        workflow: vec![
            "goal".to_owned(),
            "quoted-plan-patch".to_owned(),
            "linked-tasks".to_owned(),
            "guarded-change".to_owned(),
            "verified-resolution".to_owned(),
        ],
        builtin: true,
    }
}

/// The inbuilt surgical strategy for small fixes, drift and annotation-driven edits.
pub fn surgical_change_strategy() -> ExecutionStrategy {
    ExecutionStrategy {
        id: SURGICAL_STRATEGY_ID.to_owned(),
        name: "Surgical Change".to_owned(),
        description: "Small targeted fix through a guarded Change Blueprint linked to a plan patch and annotation.".to_owned(),
        instructions: "Use the surgical-change workflow for small scoped fixes, bugs, drift and annotation-driven edits.\n\
1. Identify the linked plan patch (planId/patchId) and the annotation or drift item; keep scope minimal.\n\
2. Create one guarded Change Blueprint with strategyId \"surgical-change\", planId, patchId and annotationIds; exact oldText, replacement and baseHash only.\n\
3. Preview validates the hunk; apply re-checks baseHash, writes, rescans and resolves linked annotations.\n\
4. Update linked task items and keep the patch status truthful; attach stored schemaIds/draftIds (rescan and backfill code-first work via workspace.scanProject + blueprint.listSchemas) before marking the patch done, and the flow watcher will nudge if links or flow are skipped.".to_owned(),
        kind: "surgical".to_owned(),
        watcher_mode: "nudge".to_owned(),
        workflow: vec![
            "annotation-or-drift".to_owned(),
            "guarded-change".to_owned(),
            "verified-resolution".to_owned(),
        ],
        builtin: true,
    }
}

/// Every code-owned execution strategy in display order.
pub fn builtin_strategies() -> Vec<ExecutionStrategy> {
    vec![feature_pipeline_strategy(), surgical_change_strategy()]
}

/// Resolves a code-owned strategy by id; empty means the default pipeline.
pub fn builtin_strategy(id: &str) -> Option<ExecutionStrategy> {
    let id = id.trim();
    if id.is_empty() || id == PIPELINE_STRATEGY_ID {
        return Some(feature_pipeline_strategy());
    }
    builtin_strategies().into_iter().find(|item| item.id == id)
}

/// True when `id` names a code-owned strategy.
pub fn is_builtin_strategy_id(id: &str) -> bool {
    let id = id.trim();
    id == PIPELINE_STRATEGY_ID || id == SURGICAL_STRATEGY_ID
}

/// Builtin strategy instruction packs exposed as read-only skills.
pub fn strategy_skills() -> Vec<SkillRecord> {
    builtin_strategies()
        .into_iter()
        .map(|strategy| SkillRecord {
            id: strategy.id,
            name: strategy.name,
            description: strategy.description,
            instructions: strategy.instructions,
            builtin: true,
            created_at: String::new(),
            updated_at: String::new(),
        })
        .collect()
}

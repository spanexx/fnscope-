//! Inbuilt execution strategy plugins and their materialized skill packs.

use super::{
    bundled_skill_record, bundled_skill_records, default_strategy_manifest,
    strategy_manifest_instructions, SkillRecord, StrategyManifest, StrategyRoutes,
    PIPELINE_STRATEGY_ID, SURGICAL_STRATEGY_ID,
};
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
    /// Active route definitions exposed by the manifest or default workflow.
    #[serde(default, skip_serializing_if = "StrategyRoutes::is_empty")]
    pub routes: StrategyRoutes,
    /// Supporting skill slugs declared alongside the routes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub supporting_skills: Vec<String>,
    /// Where this strategy came from: `builtin`, `project` or `legacy`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
}

/// Default watcher mode for strategy manifests that omit it.
fn default_strategy_mode() -> String {
    "nudge".to_owned()
}

/// Default pipeline workflow steps kept for the flow watcher.
fn pipeline_workflow() -> Vec<String> {
    vec![
        "goal".to_owned(),
        "quoted-plan-patch".to_owned(),
        "linked-tasks".to_owned(),
        "guarded-change".to_owned(),
        "verified-resolution".to_owned(),
    ]
}

/// The inbuilt multi-step strategy backed by the local `feature-pipeline` skill.
pub fn feature_pipeline_strategy() -> ExecutionStrategy {
    let skill = bundled_skill_record(PIPELINE_STRATEGY_ID).unwrap_or_default();
    let manifest = default_strategy_manifest();
    ExecutionStrategy {
        id: PIPELINE_STRATEGY_ID.to_owned(),
        name: "Feature Pipeline".to_owned(),
        description: skill.description,
        instructions: skill.instructions,
        kind: "pipeline".to_owned(),
        watcher_mode: "nudge".to_owned(),
        workflow: pipeline_workflow(),
        builtin: true,
        routes: manifest.routes,
        supporting_skills: manifest.supporting_skills,
        source: "builtin".to_owned(),
    }
}

/// The inbuilt surgical strategy backed by the local `surgical-change` skill.
pub fn surgical_change_strategy() -> ExecutionStrategy {
    let skill = bundled_skill_record(SURGICAL_STRATEGY_ID).unwrap_or_default();
    let manifest = default_strategy_manifest();
    ExecutionStrategy {
        id: SURGICAL_STRATEGY_ID.to_owned(),
        name: "Surgical Change".to_owned(),
        description: skill.description,
        instructions: skill.instructions,
        kind: "surgical".to_owned(),
        watcher_mode: "nudge".to_owned(),
        workflow: vec![
            "annotation-or-drift".to_owned(),
            "guarded-change".to_owned(),
            "verified-resolution".to_owned(),
        ],
        builtin: true,
        routes: manifest.routes,
        supporting_skills: manifest.supporting_skills,
        source: "builtin".to_owned(),
    }
}

/// Builds the selectable strategy record for a project `.agents/strategy.yaml`.
pub fn strategy_from_manifest(manifest: &StrategyManifest) -> ExecutionStrategy {
    ExecutionStrategy {
        id: manifest.id.clone(),
        name: manifest.name.trim().to_owned(),
        description: manifest.description.trim().to_owned(),
        instructions: strategy_manifest_instructions(manifest),
        kind: "pipeline".to_owned(),
        watcher_mode: "nudge".to_owned(),
        workflow: pipeline_workflow(),
        builtin: false,
        routes: manifest.routes.clone(),
        supporting_skills: manifest.supporting_skills.clone(),
        source: "project".to_owned(),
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

/// Builtin workflow skills exposed as read-only skills.
///
/// Includes the local strategy skill packs (feature-pipeline, surgical-change)
/// and every local skill they reference so route resolution never depends on
/// files outside the binary.
pub fn strategy_skills() -> Vec<SkillRecord> {
    bundled_skill_records()
}

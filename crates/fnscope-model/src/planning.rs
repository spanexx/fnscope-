//! Goal, skill, plan and execution-strategy model types with deterministic helpers.

use serde::{Deserialize, Serialize};

#[path = "planning_areas.rs"]
mod planning_areas;
#[path = "planning_bundled_skills.rs"]
mod planning_bundled_skills;
#[path = "planning_manifest.rs"]
mod planning_manifest;
#[path = "planning_strategies.rs"]
mod planning_strategies;
#[cfg(test)]
#[path = "planning_tests.rs"]
mod planning_tests;
#[path = "watcher_intent_parse.rs"]
mod watcher_intent_parse;
#[cfg(test)]
#[path = "watcher_intent_tests.rs"]
mod watcher_intent_tests;
#[path = "watcher_intents.rs"]
mod watcher_intents;
pub use planning_areas::*;
pub use planning_bundled_skills::*;
pub use planning_manifest::*;
pub use planning_strategies::*;
pub use watcher_intent_parse::*;
pub use watcher_intents::*;

/// Default execution strategy used by every new project.
pub const DEFAULT_STRATEGY_ID: &str = "feature-pipeline";
/// Built-in multi-step implementation strategy id.
pub const PIPELINE_STRATEGY_ID: &str = "feature-pipeline";
/// Built-in small-fix implementation strategy id.
pub const SURGICAL_STRATEGY_ID: &str = "surgical-change";
/// Built-in Planning Watcher profile id (mode nudge by default).
pub const PLANNING_WATCHER_ID: &str = "builtin-planning";
/// Built-in implementation-flow compliance watcher profile id.
pub const FLOW_WATCHER_ID: &str = "builtin-flow";

/// True when `id` names a code-owned built-in watcher profile.
pub fn is_builtin_watcher_id(id: &str) -> bool {
    let id = id.trim();
    id == PLANNING_WATCHER_ID || id == FLOW_WATCHER_ID
}

/// Persistent user-owned project goal; `revision` points at the current approved revision.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GoalRecord {
    /// Stable `goal_<hex>` id.
    #[serde(default)]
    pub id: String,
    /// Short goal title.
    #[serde(default)]
    pub title: String,
    /// Full intent describing the outcome the user wants.
    #[serde(default)]
    pub intent: String,
    /// User constraints and non-goals kept with the goal.
    #[serde(default)]
    pub constraints: Vec<String>,
    /// Current approved revision number.
    #[serde(default)]
    pub revision: i64,
    /// Creation instant.
    #[serde(default)]
    pub created_at: String,
    /// Last update instant.
    #[serde(default)]
    pub updated_at: String,
}

/// One immutable goal revision; proposals stay `proposed` until the user decides.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GoalRevision {
    /// Stable `rev_<hex>` id.
    #[serde(default)]
    pub id: String,
    /// Owning goal id.
    #[serde(default)]
    pub goal_id: String,
    /// Monotonic revision number within one goal.
    #[serde(default)]
    pub revision: i64,
    /// Proposed or approved title.
    #[serde(default)]
    pub title: String,
    /// Proposed or approved intent.
    #[serde(default)]
    pub intent: String,
    /// Proposed or approved constraints.
    #[serde(default)]
    pub constraints: Vec<String>,
    /// `approved`, `proposed` or `rejected`.
    #[serde(default)]
    pub status: String,
    /// `user` or `agent`.
    #[serde(default)]
    pub author: String,
    /// Optional edit note.
    #[serde(default)]
    pub note: String,
    /// Creation instant.
    #[serde(default)]
    pub created_at: String,
}

/// Detachable planning skill; `builtin-default` is provided by code, others are per project.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SkillRecord {
    /// Stable id; `builtin-default` for the shipped skill.
    #[serde(default)]
    pub id: String,
    /// Display name.
    #[serde(default)]
    pub name: String,
    /// Short description of the planning method.
    #[serde(default)]
    pub description: String,
    /// Full instructions injected into every agent turn when this skill is active.
    #[serde(default)]
    pub instructions: String,
    /// True only for the code-owned default skill.
    #[serde(default)]
    pub builtin: bool,
    /// True when a detached/replaced strategy archived this project skill.
    #[serde(default)]
    pub archived: bool,
    /// Creation instant; empty for the builtin skill.
    #[serde(default)]
    pub created_at: String,
    /// Last update instant; empty for the builtin skill.
    #[serde(default)]
    pub updated_at: String,
}

/// Project-level active goal, skill and implementation strategy pointers.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GoalState {
    /// Currently active goal id, when the project has one.
    #[serde(default)]
    pub active_goal_id: Option<String>,
    /// Currently active skill id.
    #[serde(default = "default_skill_id")]
    pub active_skill_id: String,
    /// Currently active execution strategy id.
    #[serde(default = "default_strategy_id")]
    pub active_strategy_id: String,
}

impl Default for GoalState {
    fn default() -> Self {
        Self {
            active_goal_id: None,
            active_skill_id: default_skill_id(),
            active_strategy_id: default_strategy_id(),
        }
    }
}

/// Supplies the builtin skill id when older payloads omit it.
fn default_skill_id() -> String {
    super::DEFAULT_SKILL_ID.to_owned()
}

/// Supplies the default strategy id when older payloads omit it.
fn default_strategy_id() -> String {
    DEFAULT_STRATEGY_ID.to_owned()
}

/// One ordered planning patch inside a plan; references real blueprint records.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlanPatch {
    /// Stable `patch_<hex>` id; generated when omitted.
    #[serde(default)]
    pub id: String,
    /// One-line patch title.
    #[serde(default)]
    pub title: String,
    /// What this patch changes and why it follows from the goal.
    #[serde(default)]
    pub summary: String,
    /// `planned`, `in_progress` or `done`.
    #[serde(default = "default_patch_status")]
    pub status: String,
    /// Schemas this patch creates or changes.
    #[serde(default)]
    pub schema_ids: Vec<String>,
    /// Draft functions this patch creates or changes.
    #[serde(default)]
    pub draft_ids: Vec<String>,
    /// Patch ids that must land before this one.
    #[serde(default)]
    pub depends_on: Vec<String>,
    /// Quoted references to approved goal areas this patch implements.
    #[serde(default)]
    pub goal_refs: Vec<GoalRef>,
}

/// Default patch status for inputs that omit it.
fn default_patch_status() -> String {
    "planned".to_owned()
}

/// A goal-driven plan made of ordered patches; stored per goal and skill.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlanRecord {
    /// Stable `plan_<hex>` id; generated when omitted.
    #[serde(default)]
    pub id: String,
    /// Goal this plan was built from.
    #[serde(default)]
    pub goal_id: String,
    /// Goal revision the plan targets.
    #[serde(default)]
    pub goal_revision: i64,
    /// Skill used to produce the plan.
    #[serde(default)]
    pub skill_id: String,
    /// Plan title.
    #[serde(default)]
    pub title: String,
    /// Short summary of the route through the patches.
    #[serde(default)]
    pub summary: String,
    /// Ordered plan patches.
    #[serde(default)]
    pub patches: Vec<PlanPatch>,
    /// Creation instant.
    #[serde(default)]
    pub created_at: String,
    /// Last update instant.
    #[serde(default)]
    pub updated_at: String,
}

/// Everything the store knows about the active goal, skill and latest plan.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GoalContext {
    /// Active goal/skill pointers.
    #[serde(default)]
    pub state: GoalState,
    /// Active approved goal, when any.
    #[serde(default)]
    pub goal: Option<GoalRecord>,
    /// Active skill record (falls back to the builtin default).
    #[serde(default)]
    pub skill: SkillRecord,
    /// Latest plan for the active goal, when any.
    #[serde(default)]
    pub plan: Option<PlanRecord>,
    /// Pending agent edit proposals for the active goal.
    #[serde(default)]
    pub proposals: Vec<GoalRevision>,
    /// Every goal in the project.
    #[serde(default)]
    pub goals: Vec<GoalRecord>,
    /// Builtin plus custom skills.
    #[serde(default)]
    pub skills: Vec<SkillRecord>,
    /// Effective active execution strategy (builtin or `.agents/strategy.yaml`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strategy: Option<ExecutionStrategy>,
    /// Active manifest status, including default fallback and validation errors.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strategy_manifest: Option<StrategyManifestStatus>,
}

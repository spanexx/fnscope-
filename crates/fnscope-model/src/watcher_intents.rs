//! Pure watcher intent extraction and state-freshness projections.
//!
//! Two watchers can phrase the same patch work differently. This module maps
//! their verdicts onto one canonical intent key and a state fingerprint so the
//! server coordinator can dedupe and revalidate before spending a turn.

use super::{goal_area_covered, goal_areas, GoalContext, GoalRecord, PlanRecord};
use serde::{Deserialize, Serialize};

/// Intent kind for work on one plan patch.
pub const WATCHER_KIND_PATCH: &str = "patch";
/// Intent kind for one uncovered goal area.
pub const WATCHER_KIND_GOAL_COVERAGE: &str = "goal-coverage";
/// Intent kind for plan staleness or a missing plan.
pub const WATCHER_KIND_PLAN: &str = "plan";
/// Fallback intent kind for freeform prompts with no typed target.
pub const WATCHER_KIND_FREEFORM: &str = "freeform";

/// Canonical work item proposed by one watcher verdict.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WatcherIntent {
    /// Canonical stable key (`patch:<planId>:<patchId>`, `freeform:<hash>`, ...).
    pub key: String,
    /// Intent kind: patch, goal-coverage, plan or freeform.
    pub kind: String,
    /// Target id (patch id, goal area id, plan id or empty for freeform).
    pub target_id: String,
    /// Owning plan id when the target is plan/patch scoped.
    pub plan_id: String,
    /// Action hint: implement, link-blueprint, update-plan, review or freeform.
    pub action: String,
    /// Normalized prompt that will be dispatched if the claim stays fresh.
    pub prompt: String,
    /// State fingerprint captured when the intent was proposed.
    pub observed: String,
    /// Higher priority wins coalescing (deterministic flow findings over planning).
    pub priority: i32,
    /// Watcher profile that produced the intent.
    pub source_watcher_id: String,
}

/// Freshness of a proposed intent against the current goal/plan snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WatcherFreshness {
    /// Work is still needed and the observed state is current.
    Fresh,
    /// Work is already done or covered; never auto-dispatch it again.
    Satisfied(String),
    /// State changed or target vanished since the prompt was prepared.
    Stale(String),
}

impl WatcherFreshness {
    /// True only when the coordinator may schedule or dispatch this intent.
    pub fn is_fresh(&self) -> bool {
        matches!(self, Self::Fresh)
    }

    /// Short machine token used in visible stop notices and claim outcomes.
    pub fn reason(&self) -> &'static str {
        match self {
            Self::Fresh => "fresh",
            Self::Satisfied(_) => "satisfied",
            Self::Stale(_) => "stale",
        }
    }

    /// Human explanation for a non-fresh classification.
    pub fn detail(&self) -> String {
        match self {
            Self::Fresh => String::new(),
            Self::Satisfied(message) | Self::Stale(message) => message.clone(),
        }
    }
}

/// Snapshot of the active goal and latest plan used for fingerprinting.
#[derive(Clone, Debug, Default)]
pub struct WatcherStateView {
    goal: Option<GoalRecord>,
    plan: Option<PlanRecord>,
}

impl WatcherStateView {
    /// Captures the fields that determine whether watcher work is still needed.
    pub fn from_context(context: &GoalContext) -> Self {
        Self {
            goal: context.goal.clone(),
            plan: context.plan.clone(),
        }
    }

    /// Computes the current state fingerprint for one intent target.
    pub fn fingerprint(&self, intent: &WatcherIntent) -> String {
        self.fingerprint_for(&intent.kind, &intent.target_id, &intent.plan_id)
    }

    /// Classifies a proposed intent as fresh, satisfied or stale.
    pub fn freshness(&self, intent: &WatcherIntent) -> WatcherFreshness {
        match intent.kind.as_str() {
            WATCHER_KIND_PATCH => self.patch_freshness(intent),
            WATCHER_KIND_GOAL_COVERAGE => self.coverage_freshness(intent),
            WATCHER_KIND_PLAN => self.plan_freshness(intent),
            _ => self.freeform_freshness(intent),
        }
    }

    fn patch_freshness(&self, intent: &WatcherIntent) -> WatcherFreshness {
        let Some(plan) = &self.plan else {
            return WatcherFreshness::Stale("the active plan no longer exists".to_owned());
        };
        if !intent.plan_id.is_empty() && plan.id != intent.plan_id {
            return WatcherFreshness::Stale("the active plan changed".to_owned());
        }
        let Some(patch) = plan
            .patches
            .iter()
            .find(|patch| patch.id == intent.target_id)
        else {
            return WatcherFreshness::Stale("the target patch no longer exists".to_owned());
        };
        if patch.status == "done" {
            return WatcherFreshness::Satisfied(format!("patch `{}` is already done", patch.id));
        }
        if self.fingerprint(intent) != intent.observed {
            return WatcherFreshness::Stale(
                "plan or patch state changed after this prompt was prepared".to_owned(),
            );
        }
        WatcherFreshness::Fresh
    }

    fn coverage_freshness(&self, intent: &WatcherIntent) -> WatcherFreshness {
        let Some(goal) = &self.goal else {
            return WatcherFreshness::Stale("the approved goal no longer exists".to_owned());
        };
        let areas = goal_areas(goal);
        let Some(area) = areas.iter().find(|area| area.id == intent.target_id) else {
            return WatcherFreshness::Stale("the target goal area no longer exists".to_owned());
        };
        let covered = self.plan.as_ref().is_some_and(|plan| {
            plan.patches
                .iter()
                .any(|patch| goal_area_covered(area, &patch.goal_refs))
        });
        if covered {
            return WatcherFreshness::Satisfied(format!(
                "goal area `{}` is already covered by a plan patch",
                area.id
            ));
        }
        if self.fingerprint(intent) != intent.observed {
            return WatcherFreshness::Stale(
                "goal or plan state changed after this prompt was prepared".to_owned(),
            );
        }
        WatcherFreshness::Fresh
    }

    fn plan_freshness(&self, intent: &WatcherIntent) -> WatcherFreshness {
        if let (Some(goal), Some(plan)) = (&self.goal, &self.plan) {
            if intent.action == "update-plan" && plan.goal_revision == goal.revision {
                return WatcherFreshness::Satisfied(
                    "the plan already targets the active goal revision".to_owned(),
                );
            }
        }
        if self.fingerprint(intent) != intent.observed {
            return WatcherFreshness::Stale(
                "goal or plan state changed after this prompt was prepared".to_owned(),
            );
        }
        WatcherFreshness::Fresh
    }

    fn freeform_freshness(&self, intent: &WatcherIntent) -> WatcherFreshness {
        if self.fingerprint(intent) != intent.observed {
            return WatcherFreshness::Stale(
                "project state changed after this prompt was prepared".to_owned(),
            );
        }
        WatcherFreshness::Fresh
    }

    fn fingerprint_for(&self, kind: &str, target_id: &str, plan_id: &str) -> String {
        let goal_id = self
            .goal
            .as_ref()
            .map(|goal| goal.id.as_str())
            .unwrap_or("");
        let goal_revision = self
            .goal
            .as_ref()
            .map(|goal| goal.revision)
            .unwrap_or(0)
            .to_string();
        let mut parts: Vec<String> = vec![
            kind.to_owned(),
            target_id.to_owned(),
            plan_id.to_owned(),
            goal_id.to_owned(),
            goal_revision,
        ];
        if let Some(goal) = &self.goal {
            parts.push(goal.title.clone());
            parts.push(goal.intent.clone());
            parts.extend(goal.constraints.iter().cloned());
        }
        if let Some(plan) = &self.plan {
            parts.push(plan.id.clone());
            parts.push(plan.goal_id.clone());
            parts.push(plan.goal_revision.to_string());
            parts.push(plan.updated_at.clone());
            parts.push(plan.title.clone());
            parts.push(plan.summary.clone());
            for patch in &plan.patches {
                parts.push(patch.id.clone());
                parts.push(patch.title.clone());
                parts.push(patch.summary.clone());
                parts.push(patch.status.clone());
                parts.push(patch.schema_ids.join(","));
                parts.push(patch.draft_ids.join(","));
                parts.push(patch.depends_on.join(","));
                for reference in &patch.goal_refs {
                    parts.push(reference.quote.clone());
                    parts.push(reference.area_id.clone().unwrap_or_default());
                }
            }
        }
        let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
        hash_parts(&refs)
    }
}

/// Stable FNV-1a hash of a normalized freeform prompt.
pub fn prompt_hash(prompt: &str) -> String {
    let normalized = prompt
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    hash_parts(&[normalized.as_str()])
}

fn hash_parts(parts: &[&str]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for part in parts {
        for byte in part.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash ^= 0xff;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

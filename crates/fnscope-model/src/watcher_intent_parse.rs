//! Canonical watcher intent extraction from verdict findings and prompts.

use super::watcher_intents::{
    prompt_hash, WatcherIntent, WatcherStateView, WATCHER_KIND_FREEFORM,
    WATCHER_KIND_GOAL_COVERAGE, WATCHER_KIND_PATCH, WATCHER_KIND_PLAN,
};
use super::{GoalContext, PlanPatch, PlanRecord};

/// Builds one canonical intent from a watcher verdict, findings and context.
pub fn watcher_intent(
    source_watcher_id: &str,
    finding_keys: &[(String, String)],
    next_prompt: &str,
    context: &GoalContext,
) -> WatcherIntent {
    let prompt = next_prompt.trim().to_owned();
    let priority = intent_priority(source_watcher_id, finding_keys);
    let plan = context.plan.as_ref();
    let mut intent = if let Some((patch, plan_id)) = infer_patch_target(plan, finding_keys, &prompt)
    {
        WatcherIntent {
            key: format!("{}:{plan_id}:{}", WATCHER_KIND_PATCH, patch.id),
            kind: WATCHER_KIND_PATCH.to_owned(),
            target_id: patch.id.clone(),
            plan_id,
            action: action_for(&patch.id, &prompt),
            prompt: prompt.clone(),
            observed: String::new(),
            priority,
            source_watcher_id: source_watcher_id.to_owned(),
        }
    } else if let Some(area_id) = uncovered_area_target(finding_keys) {
        WatcherIntent {
            key: format!(
                "{}:{}:{area_id}",
                WATCHER_KIND_GOAL_COVERAGE,
                context.goal.as_ref().map(|goal| goal.revision).unwrap_or(0)
            ),
            kind: WATCHER_KIND_GOAL_COVERAGE.to_owned(),
            target_id: area_id,
            plan_id: plan.map(|item| item.id.clone()).unwrap_or_default(),
            action: "link-blueprint".to_owned(),
            prompt: prompt.clone(),
            observed: String::new(),
            priority,
            source_watcher_id: source_watcher_id.to_owned(),
        }
    } else if let Some(plan_intent) = plan_target(finding_keys, plan) {
        WatcherIntent {
            priority,
            prompt: prompt.clone(),
            observed: String::new(),
            source_watcher_id: source_watcher_id.to_owned(),
            ..plan_intent
        }
    } else {
        WatcherIntent {
            key: format!("{}:{}", WATCHER_KIND_FREEFORM, prompt_hash(&prompt)),
            kind: WATCHER_KIND_FREEFORM.to_owned(),
            target_id: String::new(),
            plan_id: plan.map(|item| item.id.clone()).unwrap_or_default(),
            action: "freeform".to_owned(),
            prompt: prompt.clone(),
            observed: String::new(),
            priority,
            source_watcher_id: source_watcher_id.to_owned(),
        }
    };
    let view = WatcherStateView::from_context(context);
    intent.observed = view.fingerprint(&intent);
    intent
}

fn intent_priority(source_watcher_id: &str, finding_keys: &[(String, String)]) -> i32 {
    let severity = finding_keys
        .iter()
        .map(|(_, severity)| match severity.as_str() {
            "error" => 30,
            "warn" => 20,
            _ => 10,
        })
        .max()
        .unwrap_or(10);
    let has_deterministic = finding_keys.iter().any(|(key, _)| {
        key.starts_with("flow-") || key.starts_with("planning-") || key.starts_with("patches-")
    });
    let bonus = match source_watcher_id {
        crate::FLOW_WATCHER_ID if has_deterministic => 6,
        crate::FLOW_WATCHER_ID => 4,
        crate::PLANNING_WATCHER_ID if has_deterministic => 2,
        crate::PLANNING_WATCHER_ID => 1,
        _ => 0,
    };
    severity + bonus
}

fn infer_patch_target<'a>(
    plan: Option<&'a PlanRecord>,
    finding_keys: &[(String, String)],
    prompt: &str,
) -> Option<(&'a PlanPatch, String)> {
    let plan = plan?;
    for (key, _) in finding_keys {
        if let Some((_, suffix)) = key.rsplit_once(':') {
            if let Some(patch) = plan.patches.iter().find(|patch| patch.id == suffix) {
                return Some((patch, plan.id.clone()));
            }
        }
    }
    let lower = prompt.to_ascii_lowercase();
    let mut best: Option<(usize, &PlanPatch)> = None;
    for patch in &plan.patches {
        let mut score = 0usize;
        if prompt.contains(&patch.id) {
            score = score.max(100 + patch.id.len());
        }
        let title = patch.title.trim().to_ascii_lowercase();
        if title.chars().count() >= 4 && lower.contains(&title) {
            score = score.max(50 + title.chars().count());
        }
        if let Some(index) = patch_ordinal(&lower) {
            if plan.patches.get(index) == Some(patch) {
                score = score.max(30);
            }
        }
        if score > 0 && best.is_none_or(|(current, _)| score > current) {
            best = Some((score, patch));
        }
    }
    best.map(|(_, patch)| (patch, plan.id.clone()))
}

fn patch_ordinal(lower: &str) -> Option<usize> {
    let bytes = lower.as_bytes();
    let mut search_from = 0usize;
    while let Some(relative) = lower[search_from..].find("patch") {
        let mut index = search_from + relative + "patch".len();
        while index < bytes.len()
            && (bytes[index].is_ascii_whitespace() || matches!(bytes[index], b'#' | b'_' | b'-'))
        {
            index += 1;
        }
        let start = index;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
        if index > start {
            if let Ok(number) = lower[start..index].parse::<usize>() {
                if number >= 1 && number <= 64 {
                    return Some(number - 1);
                }
            }
        }
        search_from += relative + "patch".len();
    }
    None
}

fn uncovered_area_target(finding_keys: &[(String, String)]) -> Option<String> {
    for (key, _) in finding_keys {
        if let Some(area_id) = key.strip_prefix("planning-goal-uncovered:") {
            let area_id = area_id.trim();
            if !area_id.is_empty() {
                return Some(area_id.to_owned());
            }
        }
    }
    None
}

fn plan_target(
    finding_keys: &[(String, String)],
    plan: Option<&PlanRecord>,
) -> Option<WatcherIntent> {
    let key = finding_keys
        .iter()
        .map(|(key, _)| key.as_str())
        .find(|key| {
            matches!(
                *key,
                "planning-plan-stale" | "planning-plan-missing" | "planning-goal-missing"
            )
        })?;
    let action = if key == "planning-plan-stale" {
        "update-plan"
    } else if key == "planning-plan-missing" {
        "create-plan"
    } else {
        "review-goal"
    };
    let plan_id = plan.map(|item| item.id.clone()).unwrap_or_default();
    Some(WatcherIntent {
        key: format!(
            "{}:{}:{}",
            WATCHER_KIND_PLAN,
            plan.map(|item| item.goal_revision).unwrap_or(0),
            if plan_id.is_empty() { key } else { &plan_id }
        ),
        kind: WATCHER_KIND_PLAN.to_owned(),
        target_id: if plan_id.is_empty() {
            key.to_owned()
        } else {
            plan_id.clone()
        },
        plan_id,
        action: action.to_owned(),
        prompt: String::new(),
        observed: String::new(),
        priority: 0,
        source_watcher_id: String::new(),
    })
}

fn action_for(patch_id: &str, prompt: &str) -> String {
    let lower = prompt.to_ascii_lowercase();
    let _ = patch_id;
    if lower.contains("review") || lower.contains("audit") {
        "review".to_owned()
    } else if lower.contains("goalref")
        || lower.contains("goal ref")
        || lower.contains("quoted goal")
        || (lower.contains("link") && lower.contains("blueprint"))
    {
        "link-blueprint".to_owned()
    } else if lower.contains("update plan") || lower.contains("plan.upsert") {
        "update-plan".to_owned()
    } else {
        "implement".to_owned()
    }
}

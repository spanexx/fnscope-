//! Server adapter connecting watcher runs and claims to pure intent freshness.

use super::presence::CountdownClaim;
use super::types::WatcherRun;
use crate::workspace::ScopeConfig;
use fnscope_model::{
    watcher_intent, GoalContext, WatcherFreshness, WatcherIntent, WatcherStateView,
};
use fnscope_store::{Store, WatcherClaim, WatcherProfile};
use std::path::Path;

/// Builds one canonical intent from a watcher run result and current context.
pub(crate) fn intent_from_run(
    profile_id: &str,
    run: &WatcherRun,
    prompt: &str,
    context: &GoalContext,
) -> WatcherIntent {
    let finding_keys: Vec<(String, String)> = run
        .findings
        .iter()
        .map(|finding| (finding.key.clone(), finding.severity.clone()))
        .collect();
    watcher_intent(profile_id, &finding_keys, prompt, context)
}

/// Copies claim metadata into the presence countdown payload.
pub(crate) fn claim_meta(claim: &WatcherClaim) -> CountdownClaim {
    CountdownClaim {
        claim_id: claim.claim_id.clone(),
        generation: claim.generation,
        intent_key: claim.intent_key.clone(),
        kind: claim.kind.clone(),
        target_id: claim.target_id.clone(),
        plan_id: claim.plan_id.clone(),
        action: claim.action.clone(),
        observed: claim.state_fingerprint.clone(),
        priority: claim.priority,
        source_watcher_id: claim.source_watcher_id.clone(),
    }
}

/// Evaluates freshness of one countdown claim against the live goal/plan state.
pub(crate) fn freshness_for_claim(
    store: &Store,
    scope: &ScopeConfig,
    meta: &CountdownClaim,
) -> WatcherFreshness {
    let intent = WatcherIntent {
        key: meta.intent_key.clone(),
        kind: meta.kind.clone(),
        target_id: meta.target_id.clone(),
        plan_id: meta.plan_id.clone(),
        action: meta.action.clone(),
        prompt: String::new(),
        observed: meta.observed.clone(),
        priority: meta.priority,
        source_watcher_id: meta.source_watcher_id.clone(),
    };
    freshness_for_intent(store, scope, &intent)
}

/// Evaluates freshness of one built intent against the live goal/plan state.
pub(crate) fn freshness_for_intent(
    store: &Store,
    scope: &ScopeConfig,
    intent: &WatcherIntent,
) -> WatcherFreshness {
    let Some(root) = scope.project_root.as_deref() else {
        return WatcherFreshness::Stale("project root is unavailable".to_owned());
    };
    match store.goal_context(Path::new(root)) {
        Ok(context) => WatcherStateView::from_context(&context).freshness(intent),
        Err(error) => WatcherFreshness::Stale(format!("could not read goal/plan state: {error}")),
    }
}

/// Maps a non-fresh classification onto the visible stop reason and message.
pub(crate) fn freshness_stop(freshness: &WatcherFreshness) -> (String, String) {
    match freshness {
        WatcherFreshness::Fresh => ("fresh".to_owned(), String::new()),
        WatcherFreshness::Satisfied(detail) => {
            ("satisfied".to_owned(), format!("Skipped: {detail}."))
        }
        WatcherFreshness::Stale(detail) => ("stale".to_owned(), format!("Superseded: {detail}.")),
    }
}

/// Human label for a watcher profile id, falling back to the id itself.
pub(crate) fn watcher_label(profiles: &[WatcherProfile], watcher_id: &str) -> String {
    profiles
        .iter()
        .find(|profile| profile.id == watcher_id)
        .map(|profile| profile.name.trim())
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| watcher_id.to_owned())
}

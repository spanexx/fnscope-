//! Durable watcher run persistence: findings, scope streaks and fail-closed halts.

use super::checks::{run_checks, verdict_for};
use super::types::{finding, WatcherFinding, WatcherRun, WatcherVerdict};
use super::util::clip_chars;
use super::verdict::{
    combine_verdict, merge_findings, stop_repeated_prompt, stop_unchanged_findings,
};
use crate::workspace::ScopeConfig;
use fnscope_store::{OpenFinding, Store, WatcherProfile, WatcherScopeState};
use std::collections::BTreeSet;
use std::path::Path;

/// Persists one run's findings, resolving keys the run no longer reports.
pub fn store_findings(
    store: &Store,
    scope_id: &str,
    watcher_id: &str,
    findings: &[WatcherFinding],
) -> anyhow::Result<()> {
    let keep: BTreeSet<&str> = findings.iter().map(|item| item.key.as_str()).collect();
    for old in store.list_open_findings(scope_id, Some(watcher_id))? {
        if !keep.contains(old.finding_key.as_str()) {
            store.resolve_open_finding(scope_id, watcher_id, &old.finding_key)?;
        }
    }
    let now = chrono::Utc::now().to_rfc3339();
    let rows: Vec<OpenFinding> = findings
        .iter()
        .map(|item| OpenFinding {
            project_scope_id: scope_id.to_owned(),
            watcher_id: watcher_id.to_owned(),
            finding_key: item.key.clone(),
            severity: item.severity.clone(),
            title: item.title.clone(),
            detail: item.detail.clone(),
            created_at: now.clone(),
            resolved_at: None,
        })
        .collect();
    store.upsert_open_findings(scope_id, watcher_id, &rows)?;
    Ok(())
}

/// Compact one-line status shown in the supervisor strip and settings list.
fn finding_summary(verdict: &str, rationale: &str, findings: &[WatcherFinding]) -> String {
    let text = if !rationale.trim().is_empty() {
        rationale.trim().to_owned()
    } else if let Some(first) = findings.first() {
        first.title.clone()
    } else {
        String::new()
    };
    if text.is_empty() {
        verdict.to_owned()
    } else {
        format!("{verdict}: {text}")
    }
}

/// True when an automatic wake is allowed for an enabled watcher under its turn cap.
pub fn auto_wake_allowed(profile: &WatcherProfile, state: Option<&WatcherScopeState>) -> bool {
    let Some(state) = state else {
        return false;
    };
    profile.enabled
        && state.enabled
        && state.consecutive_turns < profile.max_consecutive_turns.max(1)
}

/// Persists one completed verdict and advances the watcher scope state.
///
/// Automatic wakes enable the scope row and count a consecutive turn; a manual
/// check preserves enablement and the streak while still storing findings/session.
pub(super) fn persist_verdict(
    store: &Store,
    scope: &ScopeConfig,
    profile: &WatcherProfile,
    deterministic: &WatcherVerdict,
    parsed: &WatcherVerdict,
    previous_prompt: Option<&str>,
    session_id: Option<&str>,
    manual: bool,
) -> anyhow::Result<WatcherRun> {
    let previous_findings: Vec<WatcherFinding> = store
        .list_open_findings(&scope.id, Some(&profile.id))?
        .into_iter()
        .map(|row| finding(&row.severity, row.finding_key, row.title, row.detail))
        .collect();
    let combined = stop_unchanged_findings(
        stop_repeated_prompt(
            combine_verdict(profile, deterministic, parsed),
            previous_prompt,
        ),
        &previous_findings,
        !manual,
    );
    let existing = store.get_watcher_scope_state(&scope.id, &profile.id)?;
    store_findings(store, &scope.id, &profile.id, &combined.findings)?;
    let turns = if manual {
        existing
            .as_ref()
            .map(|state| state.consecutive_turns)
            .unwrap_or(0)
    } else {
        store.set_watcher_scope_enabled(&scope.id, &profile.id, true)?;
        existing
            .as_ref()
            .map(|state| state.consecutive_turns)
            .unwrap_or(0)
            + 1
    };
    let stored_session = session_id.map(str::to_owned).or_else(|| {
        existing
            .as_ref()
            .and_then(|state| state.last_session_id.clone())
    });
    let last_finding = clip_chars(
        &finding_summary(&combined.verdict, &combined.rationale, &combined.findings),
        160,
    );
    if manual {
        store.record_watcher_manual_run(
            &scope.id,
            &profile.id,
            stored_session.as_deref(),
            turns,
            Some(&last_finding),
        )?;
    } else {
        store.record_watcher_scope_run(
            &scope.id,
            &profile.id,
            stored_session.as_deref(),
            turns,
            Some(&last_finding),
        )?;
    }
    crate::agent::clock_hooks::record_watcher_nudge(
        store,
        scope.project_root.as_deref(),
        &scope.id,
        &profile.id,
        &combined.verdict,
        &combined.rationale,
        combined.next_prompt.is_some(),
    );
    Ok(WatcherRun {
        ok: true,
        verdict: combined.verdict,
        rationale: combined.rationale,
        next_prompt: combined.next_prompt,
        findings: combined.findings,
        session_id: session_id.map(str::to_owned),
    })
}

/// Records a fail-closed halt without running a model turn (blocked engine or turn limit).
///
/// Manual blocked checks preserve project enablement and the turn streak just
/// like a completed manual verdict; automatic paths keep enabling as before.
pub fn record_blocked_wake(
    store: &Store,
    scope: &ScopeConfig,
    profile: &WatcherProfile,
    key: &str,
    title: &str,
    rationale: &str,
    manual: bool,
) -> anyhow::Result<WatcherRun> {
    let deterministic_findings = match scope.project_root.as_deref() {
        Some(root) => run_checks(store, Path::new(root), profile).unwrap_or_default(),
        None => Vec::new(),
    };
    let blocked = finding(
        "error",
        key.to_owned(),
        title.to_owned(),
        rationale.to_owned(),
    );
    let findings = merge_findings(&deterministic_findings, &[blocked]);
    let mut verdict = verdict_for(profile, &findings);
    verdict.verdict = "halt".to_owned();
    verdict.rationale = rationale.to_owned();
    let existing = store.get_watcher_scope_state(&scope.id, &profile.id)?;
    store_findings(store, &scope.id, &profile.id, &findings)?;
    if !manual {
        store.set_watcher_scope_enabled(&scope.id, &profile.id, true)?;
    }
    let session_id = existing
        .as_ref()
        .and_then(|state| state.last_session_id.clone());
    let turns = existing
        .as_ref()
        .map(|state| state.consecutive_turns)
        .unwrap_or(0);
    let last_finding = clip_chars(
        &finding_summary(&verdict.verdict, &verdict.rationale, &findings),
        160,
    );
    if manual {
        store.record_watcher_manual_run(
            &scope.id,
            &profile.id,
            session_id.as_deref(),
            turns,
            Some(&last_finding),
        )?;
    } else {
        store.record_watcher_scope_run(
            &scope.id,
            &profile.id,
            session_id.as_deref(),
            turns,
            Some(&last_finding),
        )?;
    }
    Ok(WatcherRun {
        ok: true,
        verdict: "halt".to_owned(),
        rationale: verdict.rationale,
        next_prompt: verdict.next_prompt,
        findings,
        session_id,
    })
}

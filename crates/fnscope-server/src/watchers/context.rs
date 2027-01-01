//! Watcher turn context, archived question and fail-closed verdict helpers.

use super::types::{finding, WatcherFinding, WatcherTrigger, WatcherVerdict, TURN_FAILED_KEY};
use super::util::{clip_chars, clip_excerpt};
use crate::workspace::ScopeConfig;
use fnscope_store::{Store, WatcherProfile};
use std::path::Path;

/// Builds the bounded per-turn context: deterministic findings, prior open findings, goal.
pub(super) fn build_watcher_context(
    store: &Store,
    scope: &ScopeConfig,
    root: &Path,
    profile: &WatcherProfile,
    trigger: &WatcherTrigger,
    deterministic: &[WatcherFinding],
) -> String {
    let mut context = String::new();
    let project = if scope.label.trim().is_empty() {
        scope.id.as_str()
    } else {
        scope.label.trim()
    };
    context.push_str(&format!("Project: {project}\n"));
    match trigger {
        WatcherTrigger::Manual => {
            context.push_str("Trigger: manual watcher check.\n");
        }
        WatcherTrigger::FinalSeal { answer } => {
            context.push_str("Trigger: the latest Project Conductor turn sealed clean (final).\n");
            if !answer.trim().is_empty() {
                context.push_str("Latest Project Conductor final reply (excerpt):\n");
                context.push_str(&clip_excerpt(answer.trim(), 4_000));
                context.push('\n');
            }
        }
        WatcherTrigger::HumanChat { .. } => {
            context.push_str(
                "Trigger: a human sent a direct message in this watcher session. Answer them; \
                 do not emit a JSON verdict.\n",
            );
        }
    }
    context.push_str("\nDeterministic check findings (zero-token, always included):\n");
    if deterministic.is_empty() {
        context.push_str("- none\n");
    } else {
        for item in deterministic {
            context.push_str(&format!(
                "- [{}] {}: {} ({})\n",
                item.severity, item.title, item.detail, item.key
            ));
        }
    }
    if let Ok(open) = store.list_open_findings(&scope.id, Some(&profile.id)) {
        if !open.is_empty() {
            context.push_str(
                "\nPreviously open findings for this watcher (repeat those still true):\n",
            );
            for item in open.iter().take(12) {
                context.push_str(&format!(
                    "- [{}] {}: {} ({})\n",
                    item.severity, item.title, item.detail, item.finding_key
                ));
            }
            if open.len() > 12 {
                context.push_str(&format!("- …{} more open finding(s)\n", open.len() - 12));
            }
        }
    }
    if let Ok(counts) = store.annotation_counts(root) {
        context.push_str(&format!("\nActive annotations: {}.\n", counts.active));
    }
    if let Ok(goal) = store.goal_context(root) {
        let rendered = crate::agent::goal_context::render(&goal);
        let rendered = rendered.trim();
        if !rendered.is_empty() {
            context.push('\n');
            context.push_str(&clip_chars(rendered, 6_000));
            context.push('\n');
        }
    }
    context
}

/// Question archived in the watcher session; volatile details live in context only.
pub(super) fn watcher_question(trigger: &WatcherTrigger) -> String {
    match trigger {
        WatcherTrigger::Manual => {
            "Manual watcher check: review the project state now and return the JSON verdict."
                .to_owned()
        }
        WatcherTrigger::FinalSeal { .. } => {
            "The Project Conductor turn just sealed clean; review the project state and return the \
             JSON verdict."
                .to_owned()
        }
        WatcherTrigger::HumanChat { message } => message.clone(),
    }
}

/// Fail-closed verdict when the watcher model turn did not seal final.
pub(super) fn failed_turn_verdict(reason: &str, detail: &str) -> WatcherVerdict {
    WatcherVerdict {
        verdict: "halt".to_owned(),
        next_prompt: None,
        rationale: format!("Watcher turn ended with `{reason}`; halted for safety."),
        findings: vec![finding(
            "error",
            TURN_FAILED_KEY.to_owned(),
            "Watcher turn did not finish cleanly".to_owned(),
            detail.to_owned(),
        )],
    }
}

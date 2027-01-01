//! Deterministic zero-token watcher checks and verdict escalation rules.

use super::types::{finding, WatcherFinding, WatcherVerdict};
use fnscope_store::{Store, WatcherProfile};
use std::path::Path;

/// Runs the zero-token checks over the project's schemas, drafts and history.
///
/// The five check families come from the shared internal inspection builder so
/// watcher findings, the Blueprint Issues modal and `workspace.inspectBlueprint`
/// always report the same keys, severities and explanations.
pub fn run_checks(
    store: &Store,
    root: &Path,
    profile: &WatcherProfile,
) -> anyhow::Result<Vec<WatcherFinding>> {
    let snapshot = store.blueprint_snapshot(root)?;
    let unreviewed = store
        .list_project_changes(root, true, 50)
        .map(|(_, changes)| changes.len())
        .unwrap_or(0);
    let active_annotations = store
        .annotation_counts(root)
        .map(|counts| counts.active)
        .unwrap_or(0);
    let inspection = fnscope_core::inspect_blueprint(&snapshot, unreviewed, active_annotations, "");
    let mut findings: Vec<WatcherFinding> = inspection
        .issues
        .into_iter()
        .map(|issue| {
            let severity = match issue.severity.as_str() {
                "error" => "error",
                "warning" => "warn",
                _ => "info",
            };
            let title = match issue.target_kind.as_str() {
                "schema" | "draft" => format!(
                    "{}: {}",
                    issue.title,
                    issue
                        .target_name
                        .as_deref()
                        .filter(|name| !name.trim().is_empty())
                        .unwrap_or(issue.target_id.as_str())
                ),
                _ => issue.title,
            };
            finding(severity, issue.id, title, issue.detail)
        })
        .collect();
    match profile.id.as_str() {
        fnscope_model::PLANNING_WATCHER_ID => {
            findings.extend(super::planning_checks::planning_findings(store, root));
        }
        fnscope_model::FLOW_WATCHER_ID => {
            findings.extend(super::flow_checks::flow_findings(store, root));
        }
        _ => {}
    }
    Ok(findings)
}

/// Turns findings into a verdict; audit-only watchers never stage a prompt.
///
/// Info-only notes are informational and never escalate into a prompt: the
/// Project Conductor cannot act on items such as unreviewed ledger rows or active
/// user annotations, so a nudge for them would loop forever.
pub fn verdict_for(profile: &WatcherProfile, findings: &[WatcherFinding]) -> WatcherVerdict {
    let errors = findings
        .iter()
        .filter(|finding| finding.severity == "error")
        .count();
    let warnings = findings
        .iter()
        .filter(|finding| finding.severity == "warn")
        .count();
    let notes = findings.len().saturating_sub(errors + warnings);
    let verdict = if errors > 0 {
        "halt"
    } else if warnings > 0 {
        "nudge"
    } else {
        "complete"
    };
    let rationale = match verdict {
        "halt" => format!("{errors} blocking finding(s); fix them before continuing."),
        "nudge" => format!("{warnings} warning(s) and {notes} note(s) worth a look."),
        _ if notes > 0 => format!("No actionable findings; {notes} note(s) worth a look."),
        _ => "No structural findings; the project looks consistent.".to_owned(),
    };
    let next_prompt = if verdict != "complete" && profile.mode != "audit_only" {
        let mut text = format!(
            "Watcher `{}` check on the active project:\n",
            profile.name.trim()
        );
        for item in findings.iter().take(12) {
            text.push_str(&format!(
                "- [{}] {}: {}\n",
                item.severity, item.title, item.detail
            ));
        }
        text.push_str(
            "\nRead the active goal and fix the highest-severity item, then re-run the watcher.",
        );
        Some(text)
    } else {
        None
    };
    WatcherVerdict {
        verdict: verdict.to_owned(),
        next_prompt,
        rationale,
        findings: findings.to_vec(),
    }
}

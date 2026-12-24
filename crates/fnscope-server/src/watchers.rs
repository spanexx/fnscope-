//! Watcher profiles and the zero-token manual check.
//!
//! The manual check is deterministic on purpose: it inspects the project and
//! stages a prompt, and never spends a model call or mutates anything.

use crate::workspace::ScopeConfig;
use fnscope_store::{OpenFinding, Store, WatcherProfile, WatcherScopeState};
use serde::Deserialize;
use serde_json::json;
use std::collections::BTreeSet;
use std::path::Path;

/// Read-only tools a watcher may use by default.
pub const DEFAULT_WATCHER_TOOLS: [&str; 17] = [
    "goal.get",
    "goal.list",
    "skill.get",
    "skill.list",
    "blueprint.listSchemas",
    "blueprint.listDrafts",
    "blueprint.getSchema",
    "blueprint.getDraft",
    "blueprint.checkBlueprint",
    "workspace.searchFunctions",
    "workspace.getFunction",
    "workspace.read_file",
    "workspace.search_file",
    "workspace.listDir",
    "workspace.traceSymbol",
    "plan.list",
    "plan.get",
];

/// One finding raised by a watcher check or parsed from its verdict.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WatcherFinding {
    /// Stable dedupe key for the open-findings table.
    pub key: String,
    /// `error`, `warn` or `info`.
    pub severity: String,
    /// One-line headline.
    pub title: String,
    /// What the reader should do.
    pub detail: String,
}

/// Parsed watcher answer; malformed text halts instead of continuing blindly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatcherVerdict {
    /// continue | nudge | halt | complete.
    pub verdict: String,
    /// Prompt to stage in the composer, when the watcher proposed one.
    pub next_prompt: Option<String>,
    /// Short explanation shown in the supervisor strip.
    pub rationale: String,
    /// Findings parsed from the answer.
    pub findings: Vec<WatcherFinding>,
}

/// Result of one manual check, returned by the run route.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WatcherRun {
    /// Always true for a completed check; HTTP errors carry the failure body.
    pub ok: bool,
    /// continue | nudge | halt | complete.
    pub verdict: String,
    /// Short explanation.
    pub rationale: String,
    /// Prompt staged for review, never sent automatically.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_prompt: Option<String>,
    /// Stored findings.
    pub findings: Vec<WatcherFinding>,
    /// Persistent session id once the LLM wake exists; absent today.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

/// Builds one normalized finding.
fn finding(severity: &str, key: String, title: String, detail: String) -> WatcherFinding {
    WatcherFinding {
        key,
        severity: severity.to_owned(),
        title,
        detail,
    }
}

/// Runs the zero-token checks over the project's schemas, drafts and history.
pub fn run_checks(
    store: &Store,
    root: &Path,
    _profile: &WatcherProfile,
) -> anyhow::Result<Vec<WatcherFinding>> {
    let mut findings = Vec::new();
    let schemas = store.list_schemas(root)?;
    let drafts = store.list_drafts(root)?;
    let schema_ids: BTreeSet<&str> = schemas.iter().map(|schema| schema.id.as_str()).collect();
    let draft_ids: BTreeSet<&str> = drafts.iter().map(|draft| draft.id.as_str()).collect();

    for schema in &schemas {
        if schema.fields.is_empty() {
            findings.push(finding(
                "warn",
                format!("schema-empty:{}", schema.id),
                format!("{} has no fields", schema.name),
                "An empty schema cannot describe data; add its fields.".to_owned(),
            ));
        }
        for relation in &schema.relations {
            if !schema_ids.contains(relation.target_schema_id.as_str()) {
                findings.push(finding(
                    "error",
                    format!("schema-relation-dangling:{}:{}", schema.id, relation.id),
                    format!("{} points at a missing schema", schema.name),
                    format!(
                        "Relation `{}` targets `{}`, which is not in this project.",
                        relation.kind, relation.target_schema_id
                    ),
                ));
            }
        }
    }
    for draft in &drafts {
        for edge in &draft.edges {
            let known = if edge.targets_draft() {
                draft_ids.contains(edge.target_id.as_str())
            } else {
                schema_ids.contains(edge.target_id.as_str())
            };
            if !known {
                findings.push(finding(
                    "error",
                    format!("draft-edge-dangling:{}:{}", draft.id, edge.id),
                    format!("{} has a dangling edge", draft.name),
                    format!(
                        "Edge `{}` targets `{}`, which does not exist.",
                        edge.kind, edge.target_id
                    ),
                ));
            }
        }
    }

    if let Ok((_, changes)) = store.list_project_changes(root, true, 50) {
        if !changes.is_empty() {
            findings.push(finding(
                "info",
                "graph-unreviewed".to_owned(),
                format!("{} unreviewed graph change(s)", changes.len()),
                "Review the change ledger so the canvas badges settle.".to_owned(),
            ));
        }
    }
    if let Ok(counts) = store.annotation_counts(root) {
        if counts.active > 0 {
            findings.push(finding(
                "info",
                "annotations-active".to_owned(),
                format!("{} active annotation(s)", counts.active),
                "Resolve or dismiss the open annotations.".to_owned(),
            ));
        }
    }
    Ok(findings)
}

/// Turns findings into a verdict; audit-only watchers never stage a prompt.
pub fn verdict_for(profile: &WatcherProfile, findings: &[WatcherFinding]) -> WatcherVerdict {
    let errors = findings
        .iter()
        .filter(|finding| finding.severity == "error")
        .count();
    let warnings = findings
        .iter()
        .filter(|finding| finding.severity == "warn")
        .count();
    let verdict = if errors > 0 {
        "halt"
    } else if !findings.is_empty() {
        "nudge"
    } else {
        "complete"
    };
    let rationale = match verdict {
        "halt" => format!("{errors} blocking finding(s); fix them before continuing."),
        "nudge" => format!(
            "{warnings} warning(s) and {} note(s) worth a look.",
            findings.len().saturating_sub(warnings)
        ),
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

/// Owner key of one watcher's persistent assistant session in a project.
pub fn session_owner(watcher_id: &str) -> String {
    format!("watcher:{}", watcher_id.trim())
}

/// Runs one manual check and persists its findings and scope state.
pub fn run_manual_check(
    store: &Store,
    scope: &ScopeConfig,
    profile: &WatcherProfile,
) -> anyhow::Result<WatcherRun> {
    let Some(root) = scope.project_root.as_deref() else {
        anyhow::bail!("watchers require a stored project scope");
    };
    let findings = run_checks(store, Path::new(root), profile)?;
    let verdict = verdict_for(profile, &findings);
    let now = chrono::Utc::now().to_rfc3339();
    let rows: Vec<OpenFinding> = findings
        .iter()
        .map(|item| OpenFinding {
            project_scope_id: scope.id.clone(),
            watcher_id: profile.id.clone(),
            finding_key: item.key.clone(),
            severity: item.severity.clone(),
            title: item.title.clone(),
            detail: item.detail.clone(),
            created_at: now.clone(),
            resolved_at: None,
        })
        .collect();
    store.upsert_open_findings(&scope.id, &profile.id, &rows)?;
    // Enablement is per project; running a check implies the watcher is in use.
    store.set_watcher_scope_enabled(&scope.id, &profile.id, true)?;
    Ok(WatcherRun {
        ok: true,
        verdict: verdict.verdict,
        rationale: verdict.rationale,
        next_prompt: verdict.next_prompt,
        findings,
        session_id: None,
    })
}

/// Request body shared by profile create and update.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatcherProfileBody {
    /// Display name.
    #[serde(default)]
    pub name: Option<String>,
    /// Engine id; empty means the active engine.
    #[serde(default)]
    pub engine_id: Option<String>,
    /// Model override.
    #[serde(default)]
    pub model: Option<String>,
    /// Thinking variant.
    #[serde(default)]
    pub thinking: Option<String>,
    /// Standing instructions.
    #[serde(default)]
    pub instructions: Option<String>,
    /// Allowed tools, stored as JSON.
    #[serde(default)]
    pub allowed_tools: Option<Vec<String>>,
    /// nudge | auto_continue | audit_only.
    #[serde(default)]
    pub mode: Option<String>,
    /// Seconds before auto-continue; stored now, used by the next item.
    #[serde(default)]
    pub countdown_seconds: Option<i64>,
    /// Pause the countdown on human activity.
    #[serde(default)]
    pub presence_aware: Option<bool>,
    /// Hard cap on consecutive automatic turns.
    #[serde(default)]
    pub max_consecutive_turns: Option<i64>,
}

/// One profile serialized for the browser with tools as a real array.
pub fn profile_view(profile: &WatcherProfile) -> serde_json::Value {
    json!({
        "id": profile.id,
        "name": profile.name,
        "enabled": profile.enabled,
        "engineId": profile.engine_id,
        "model": profile.model,
        "thinking": profile.thinking,
        "instructions": profile.instructions,
        "allowedTools": serde_json::from_str::<Vec<String>>(&profile.allowed_tools_json)
            .unwrap_or_default(),
        "mode": profile.mode,
        "countdownSeconds": profile.countdown_seconds,
        "presenceAware": profile.presence_aware,
        "maxConsecutiveTurns": profile.max_consecutive_turns,
        "sessionPolicy": profile.session_policy,
        "createdAt": profile.created_at,
        "updatedAt": profile.updated_at,
    })
}

/// Stored tools JSON from a request list, defaulting to the read-only set.
pub fn tools_json(tools: Option<&[String]>) -> String {
    let list: Vec<String> = tools.map(|tools| tools.to_vec()).unwrap_or_else(|| {
        DEFAULT_WATCHER_TOOLS
            .iter()
            .map(|tool| (*tool).to_owned())
            .collect()
    });
    serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_owned())
}

/// One scope row with its profile and project state.
pub fn scope_watcher_view(
    profile: &WatcherProfile,
    state: Option<&WatcherScopeState>,
) -> serde_json::Value {
    json!({
        "profile": profile_view(profile),
        "enabled": state.map(|state| state.enabled).unwrap_or(false),
        "lastSessionId": state.and_then(|state| state.last_session_id.clone()),
        "consecutiveTurns": state.map(|state| state.consecutive_turns).unwrap_or(0),
        "lastFinding": state.and_then(|state| state.last_finding.clone()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(mode: &str) -> WatcherProfile {
        WatcherProfile {
            id: "wat_1".to_owned(),
            name: "Goal Conductor".to_owned(),
            enabled: true,
            engine_id: String::new(),
            model: None,
            thinking: None,
            instructions: String::new(),
            allowed_tools_json: "[]".to_owned(),
            mode: mode.to_owned(),
            countdown_seconds: 20,
            presence_aware: true,
            max_consecutive_turns: 5,
            session_policy: "persistent".to_owned(),
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    #[test]
    fn watcher_session_owner_is_namespaced_and_trimmed() {
        assert_eq!(session_owner("wat_a"), "watcher:wat_a");
        assert_eq!(session_owner(" wat_a "), "watcher:wat_a");
    }

    #[test]
    fn verdicts_rank_errors_and_audit_mode_never_stages() {
        let warning = vec![finding(
            "warn",
            "k1".to_owned(),
            "A warning".to_owned(),
            "d".to_owned(),
        )];
        let nudge = verdict_for(&profile("nudge"), &warning);
        assert_eq!(nudge.verdict, "nudge");
        let staged = nudge.next_prompt.expect("nudge stages a prompt");
        assert!(staged.contains("A warning"), "staged: {staged}");

        let blocking = vec![finding(
            "error",
            "k2".to_owned(),
            "Broken".to_owned(),
            "d".to_owned(),
        )];
        assert_eq!(verdict_for(&profile("nudge"), &blocking).verdict, "halt");

        let audit = verdict_for(&profile("audit_only"), &warning);
        assert_eq!(audit.verdict, "nudge");
        assert_eq!(audit.next_prompt, None, "audit-only never stages");

        let clean = verdict_for(&profile("nudge"), &[]);
        assert_eq!(clean.verdict, "complete");
        assert_eq!(clean.next_prompt, None);
    }
}

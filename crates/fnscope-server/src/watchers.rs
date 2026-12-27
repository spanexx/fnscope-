//! Watcher profiles, deterministic checks and the bounded read-only LLM wake.
//!
//! The deterministic checks always run first and spend no tokens. When a
//! backend is configured, the same run wakes one plan-mode turn in the
//! watcher's own persistent session and parses its JSON verdict.

use crate::agent::engine::{EngineRegistry, ExternalTurnInput};
use crate::agent::runs::AgentRuns;
use crate::agent::ui_bridge::UiBridgeTransport;
use crate::assistant::AssistantBackend;
use crate::assistant_memory;
use crate::rescan::RescanCoordinator;
use crate::terminal::SessionRegistry;
use crate::workspace::ScopeConfig;
use fnscope_store::{
    AgentSession, AssistantMessage as StoredMessage, OpenFinding, Store, WatcherProfile,
    WatcherScopeState,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Cap on findings accepted from one model verdict.
const MAX_LLM_FINDINGS: usize = 20;
/// Allowlist sentinel that admits no real tool when the profile lists none.
const NO_TOOLS_SENTINEL: &str = "__watcher_no_tools__";
/// Stable key for the fail-closed malformed-verdict finding.
pub const MALFORMED_VERDICT_KEY: &str = "watcher-malformed-verdict";
/// Stable key for the max-consecutive-turns finding.
pub const TURN_LIMIT_KEY: &str = "watcher-turn-limit";
/// Stable key for a watcher engine blocked in this phase.
pub const ENGINE_BLOCKED_KEY: &str = "watcher-engine-blocked";
/// Stable key for a watcher model turn that failed or sealed abnormally.
pub const TURN_FAILED_KEY: &str = "watcher-turn-failed";
/// Stable key for a wake blocked because no Built-in model backend is configured.
pub const MODEL_UNAVAILABLE_KEY: &str = "watcher-model-unavailable";
/// Stable key for an auto-continue turn that the assistant route rejected.
pub const DISPATCH_FAILED_KEY: &str = "watcher-auto-continue-failed";
/// Stable key for a watcher that repeated the exact same automatic next prompt.
pub const REPEATED_PROMPT_KEY: &str = "watcher-repeated-prompt";

/// Read-only tools a watcher may use by default.
pub const DEFAULT_WATCHER_TOOLS: [&str; 18] = [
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
    "workspace.list_dir",
    "workspace.traceSymbol",
    "plan.list",
    "plan.get",
    "annotation.list",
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
    /// Mapped persistent `agent_sessions` id once a wake turn has run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

/// What started one watcher wake turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WatcherTrigger {
    /// The human pressed Run check.
    Manual,
    /// The orchestrator turn sealed clean with this final reply.
    FinalSeal {
        /// Final orchestrator answer, passed as bounded untrusted context.
        answer: String,
    },
    /// A direct human message in the watcher's own read-only session.
    HumanChat {
        /// Normalized human chat message; also the archived question.
        message: String,
    },
}

/// Engine adapter that executes one bounded watcher turn.
pub enum WatcherEngine {
    /// Built-in loop with a resolved model backend.
    Builtin {
        /// Shared backend used by the bounded read-only turn.
        backend: Arc<dyn AssistantBackend>,
    },
    /// External NDJSON adapter that declared read-only policy support.
    External {
        /// Engine registry that owns the resolved adapter.
        registry: Arc<EngineRegistry>,
        /// Stable adapter id from the watcher profile.
        engine_id: String,
    },
    /// Isolated OpenCode sidecar bound to this watcher's deny-by-default policy.
    Opencode {
        /// Manager that owns the per-watcher sidecar and tracer.
        manager: Arc<crate::agent::opencode::OpencodeManager>,
        /// Provider settings projected into the watcher sidecar config.
        provider: Option<crate::agent::opencode::OpencodeProvider>,
        /// Resolved thinking variant for this watcher turn.
        thinking: Option<String>,
    },
}

impl WatcherEngine {
    /// Stable engine id recorded on the mapped agent session row.
    pub fn engine_id(&self) -> &str {
        match self {
            WatcherEngine::Builtin { .. } => "builtin",
            WatcherEngine::External { engine_id, .. } => engine_id.as_str(),
            WatcherEngine::Opencode { .. } => "opencode",
        }
    }
}

/// Runtime services one watcher wake needs that the store does not own.
pub struct WatcherWakeDeps {
    /// Shared store that owns the watcher session and findings.
    pub store: Arc<Store>,
    /// Shared shell registry handed to the bounded agent turn.
    pub terminal: Arc<SessionRegistry>,
    /// Live-turn registry so a project delete can cancel the wake.
    pub runs: Arc<AgentRuns>,
    /// Single-flight coordinator used to sync any external edit before sealing.
    pub rescan: Arc<RescanCoordinator>,
    /// Runtime-composed UI transport, when an embedding installed one.
    pub ui: Option<Arc<dyn UiBridgeTransport>>,
    /// Engine adapter used to form the verdict.
    pub engine: WatcherEngine,
    /// Local fnscope server base URL hosting MCP for external adapters.
    pub mcp_base_url: String,
    /// Effective model label recorded on the mapped agent session row.
    pub model: Option<String>,
    /// Effective thinking label recorded on the mapped agent session row.
    pub thinking: Option<String>,
    /// Token ceiling copied into a newly created watcher session.
    pub token_ceiling: i64,
    /// Compaction mode copied into a newly created watcher session.
    pub compaction_mode: String,
    /// Cancel token owned by the turn controller for this watcher turn.
    pub cancel: fnscope_agent::CancelToken,
    /// Durable turn id bound to the watcher's archived messages and scope.
    pub turn_id: Option<String>,
}

/// Clears the live stream turn binding when a watcher turn finishes.
struct ScopeTurnBinding {
    session_id: String,
    scope_id: String,
}

impl Drop for ScopeTurnBinding {
    fn drop(&mut self) {
        crate::agent::stream::unbind_scope_turn(&self.session_id, &self.scope_id);
    }
}

/// Binds one watcher turn to its archived messages and live stream frames.
fn bind_turn_scope(
    deps: &WatcherWakeDeps,
    session_id: &str,
    user_seq: i64,
    assistant_seq: i64,
) -> Option<ScopeTurnBinding> {
    let turn_id = deps.turn_id.as_deref()?;
    let scope_id = format!("s{assistant_seq}");
    let _ = deps
        .store
        .bind_turn(turn_id, session_id, user_seq, assistant_seq, &scope_id);
    crate::agent::stream::bind_scope_turn(session_id, &scope_id, turn_id);
    Some(ScopeTurnBinding {
        session_id: session_id.to_owned(),
        scope_id,
    })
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

/// Bounds text without splitting a UTF-8 scalar.
fn clip_chars(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(limit).collect();
    out.push('…');
    out
}

/// Bounds text while keeping both the opening and the conclusion.
fn clip_excerpt(text: &str, limit: usize) -> String {
    let count = text.chars().count();
    if count <= limit {
        return text.to_owned();
    }
    const MARKER: &str = "\n...\n";
    let budget = limit.saturating_sub(MARKER.chars().count());
    let head = budget / 2;
    let tail = budget - head;
    let start: String = text.chars().take(head).collect();
    let end: String = text.chars().skip(count - tail).collect();
    format!("{start}{MARKER}{end}")
}

/// Drops prior automatic verdict turns from watcher model history to avoid self-anchoring.
fn auto_verdict_history(messages: &[StoredMessage], owner: &str) -> Vec<StoredMessage> {
    messages
        .iter()
        .filter(|message| message.origin.as_deref() != Some(owner))
        .cloned()
        .collect()
}

/// Last automatic prompt this watcher proposed, when the latest auto turn had one.
fn previous_auto_next_prompt(messages: &[StoredMessage], owner: &str) -> Option<String> {
    for message in messages.iter().rev() {
        if message.role != "assistant"
            || message.status != "complete"
            || message.origin.as_deref() != Some(owner)
        {
            continue;
        }
        let value = extract_json_object(&message.content)?;
        let object = value.as_object()?;
        return object
            .get("nextPrompt")
            .or_else(|| object.get("next_prompt"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(|text| clip_chars(text, 4_000));
    }
    None
}

/// Stops automatic continuation when the watcher asks for the identical prompt twice.
fn stop_repeated_prompt(mut verdict: WatcherVerdict, previous: Option<&str>) -> WatcherVerdict {
    if !matches!(verdict.verdict.as_str(), "continue" | "nudge") {
        return verdict;
    }
    let Some(previous) = previous.map(str::trim).filter(|text| !text.is_empty()) else {
        return verdict;
    };
    let Some(next) = verdict.next_prompt.as_deref().map(str::trim) else {
        return verdict;
    };
    if next != previous {
        return verdict;
    }
    verdict.findings.push(finding(
        "error",
        REPEATED_PROMPT_KEY.to_owned(),
        "Watcher repeated the same next prompt".to_owned(),
        "Two automatic watcher turns in a row requested the identical nextPrompt; automatic continuation stopped for human review.".to_owned(),
    ));
    verdict.verdict = "halt".to_owned();
    verdict.next_prompt = None;
    let base = verdict.rationale.trim();
    verdict.rationale = if base.is_empty() {
        "Watcher repeated the same next prompt; halted for human review.".to_owned()
    } else {
        format!("Watcher repeated the same next prompt; halted for human review. {base}")
    };
    verdict
}

/// Stable FNV-1a hex digest for findings the model left without a key.
fn stable_hash(text: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.trim().to_ascii_lowercase().bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// Finds the first JSON object in model prose or a fenced block.
fn extract_json_object(text: &str) -> Option<Value> {
    let trimmed = text.trim();
    if let Ok(value) = serde_json::from_str::<Value>(trimmed) {
        if value.is_object() {
            return Some(value);
        }
    }
    let start = trimmed.find('{')?;
    let stream = serde_json::Deserializer::from_str(&trimmed[start..]).into_iter::<Value>();
    for item in stream {
        match item {
            Ok(value) if value.is_object() => return Some(value),
            Ok(_) => continue,
            Err(_) => break,
        }
    }
    None
}

/// Fail-closed verdict for a reply that is not valid verdict JSON.
fn malformed_verdict(raw: &str) -> WatcherVerdict {
    let text = raw.trim();
    let rationale = if text.is_empty() {
        "Watcher returned an empty answer; halted for safety.".to_owned()
    } else {
        clip_chars(text, 600)
    };
    WatcherVerdict {
        verdict: "halt".to_owned(),
        next_prompt: None,
        rationale,
        findings: vec![finding(
            "error",
            MALFORMED_VERDICT_KEY.to_owned(),
            "Watcher returned an invalid verdict".to_owned(),
            "The answer was not a JSON object with verdict continue|nudge|halt|complete, \
             so the watcher halted."
                .to_owned(),
        )],
    }
}

/// Normalizes model-provided findings, dropping untitled rows and deduping keys.
fn parse_findings(value: Option<&Value>) -> Vec<WatcherFinding> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for item in value.and_then(Value::as_array).into_iter().flatten() {
        let Some(object) = item.as_object() else {
            continue;
        };
        let title = object
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if title.is_empty() {
            continue;
        }
        let severity = match object
            .get("severity")
            .and_then(Value::as_str)
            .map(|value| value.trim().to_ascii_lowercase())
            .as_deref()
        {
            Some("error") | Some("err") | Some("critical") | Some("high") => "error",
            Some("warn") | Some("warning") | Some("medium") => "warn",
            _ => "info",
        };
        let detail = object
            .get("detail")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let raw_key = object
            .get("key")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let key = if raw_key.is_empty() {
            format!("llm-{}", stable_hash(title))
        } else {
            clip_chars(raw_key, 120)
        };
        if !seen.insert(key.clone()) {
            continue;
        }
        out.push(finding(
            severity,
            key,
            clip_chars(title, 160),
            clip_chars(detail, 600),
        ));
        if out.len() >= MAX_LLM_FINDINGS {
            break;
        }
    }
    out
}

/// Parses the watcher reply leniently; anything without a valid verdict halts.
pub fn parse_verdict(raw: &str, profile: &WatcherProfile) -> WatcherVerdict {
    let Some(value) = extract_json_object(raw) else {
        return malformed_verdict(raw);
    };
    let Some(object) = value.as_object() else {
        return malformed_verdict(raw);
    };
    let raw_verdict = object
        .get("verdict")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let verdict = match raw_verdict.as_str() {
        "continue" | "nudge" | "halt" | "complete" => raw_verdict,
        _ => return malformed_verdict(raw),
    };
    let rationale = object
        .get("rationale")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    let mut next_prompt = object
        .get("nextPrompt")
        .or_else(|| object.get("next_prompt"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(|text| clip_chars(text, 4_000));
    if profile.mode == "audit_only" || verdict == "complete" {
        next_prompt = None;
    }
    WatcherVerdict {
        verdict,
        next_prompt,
        rationale,
        findings: parse_findings(object.get("findings")),
    }
}

/// Dedupes deterministic and model findings, keeping deterministic rows first.
pub fn merge_findings(
    deterministic: &[WatcherFinding],
    model: &[WatcherFinding],
) -> Vec<WatcherFinding> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for item in deterministic.iter().chain(model.iter()) {
        if seen.insert(item.key.clone()) {
            out.push(item.clone());
        }
    }
    out
}

/// Combines deterministic checks with the model verdict; deterministic blockers win.
pub fn combine_verdict(
    profile: &WatcherProfile,
    deterministic: &WatcherVerdict,
    parsed: &WatcherVerdict,
) -> WatcherVerdict {
    let findings = merge_findings(&deterministic.findings, &parsed.findings);
    let has_blocker = deterministic
        .findings
        .iter()
        .any(|item| item.severity == "error");
    // Only deterministic errors escalate over the model; warnings and notes are
    // context the model already saw, so it may still choose complete or continue.
    let escalate = has_blocker && parsed.verdict != "halt";
    let (verdict, mut rationale, mut next_prompt) = if escalate {
        let det_rationale = deterministic.rationale.trim();
        let model_rationale = parsed.rationale.trim();
        let rationale = match (det_rationale.is_empty(), model_rationale.is_empty()) {
            (true, true) => String::new(),
            (true, false) => model_rationale.to_owned(),
            (false, true) => det_rationale.to_owned(),
            (false, false) if det_rationale == model_rationale => det_rationale.to_owned(),
            (false, false) => format!("{det_rationale} {model_rationale}"),
        };
        ("halt".to_owned(), rationale, None)
    } else {
        (
            parsed.verdict.clone(),
            parsed.rationale.trim().to_owned(),
            parsed.next_prompt.clone(),
        )
    };
    if rationale.is_empty() {
        rationale = deterministic.rationale.trim().to_owned();
    }
    let audit = profile.mode == "audit_only";
    if audit || verdict == "complete" {
        next_prompt = None;
    } else if next_prompt.is_none() {
        next_prompt = verdict_for(profile, &findings).next_prompt;
    }
    if next_prompt.is_none() && !audit && verdict != "complete" {
        let name = if profile.name.trim().is_empty() {
            "Watcher"
        } else {
            profile.name.trim()
        };
        next_prompt = Some(if rationale.is_empty() {
            format!("Watcher `{name}` asked to continue the goal.")
        } else {
            format!("Watcher `{name}`: {rationale}")
        });
    }
    WatcherVerdict {
        verdict,
        next_prompt,
        rationale,
        findings,
    }
}

/// Ambient system block carrying the watcher role, standing instructions and output contract.
pub fn standing_instructions(profile: &WatcherProfile) -> String {
    let name = if profile.name.trim().is_empty() {
        "Watcher"
    } else {
        profile.name.trim()
    };
    let body = if profile.instructions.trim().is_empty() {
        "No extra standing instructions were configured."
    } else {
        profile.instructions.trim()
    };
    format!(
        "## Watch supervisor role\n\n\
         You are the read-only watcher `{name}`. You run between orchestrator turns, after the main \
         turn sealed cleanly. Inspect the project with your allowed read-only tools and judge whether \
         the work should continue, be nudged, halt or is complete. You cannot edit files, schemas, \
         drafts, goals, plans or annotations; never claim to have changed anything.\n\n\
         Standing instructions:\n{body}\n\n\
         ## Verdict response contract\n\n\
         End your turn with exactly one JSON object and no extra prose:\n\
         {{\"verdict\":\"continue|nudge|halt|complete\",\"rationale\":\"one concise reason\",\
         \"nextPrompt\":\"only when the orchestrator should act next; omit for complete or audit-only\",\
         \"findings\":[{{\"key\":\"stable-short-key\",\"severity\":\"error|warn|info\",\
         \"title\":\"short headline\",\"detail\":\"what to fix\"}}]}}\n\
         Use `continue` when the goal still needs work and the orchestrator should keep going, \
         `nudge` when the human should review and stage a prompt, `halt` when something blocks \
         progress, and `complete` when the goal is satisfied. Repeat still-open findings so they \
         stay open; omit findings that are fixed. A malformed answer halts automatically."
    )
}

/// Ambient system block for direct human chat: same read-only watcher identity, no verdict.
pub fn chat_standing_instructions(profile: &WatcherProfile) -> String {
    let name = if profile.name.trim().is_empty() {
        "Watcher"
    } else {
        profile.name.trim()
    };
    let body = if profile.instructions.trim().is_empty() {
        "No extra standing instructions were configured."
    } else {
        profile.instructions.trim()
    };
    format!(
        "## Watcher chat role\n\n\
         You are the read-only watcher `{name}`. The human is messaging you directly in your \
         own persistent watcher session. Answer their question helpfully; use your allowed \
         read-only tools when you need to inspect the project. You cannot edit files, schemas, \
         drafts, goals, plans or annotations; never claim to have changed anything.\n\n\
         Do not return a JSON verdict unless the human explicitly asks for one; reply in prose.\n\n\
         Standing instructions:\n{body}"
    )
}

/// Profile tool names with fail-closed defaults: bad JSON falls back to the read-only set,
/// and an explicitly empty list denies every tool instead of admitting the whole catalog.
pub fn resolve_allowed_tools(profile: &WatcherProfile) -> Vec<String> {
    match serde_json::from_str::<Vec<String>>(profile.allowed_tools_json.trim()) {
        Ok(list) => {
            let mut out: Vec<String> = Vec::new();
            for entry in list {
                let name = entry.trim();
                if name.is_empty() || out.iter().any(|existing| existing == name) {
                    continue;
                }
                out.push(name.to_owned());
            }
            if out.is_empty() {
                vec![NO_TOOLS_SENTINEL.to_owned()]
            } else {
                out
            }
        }
        Err(_) => DEFAULT_WATCHER_TOOLS
            .iter()
            .map(|tool| (*tool).to_owned())
            .collect(),
    }
}

/// Owner key of one watcher's persistent assistant session in a project.
pub fn session_owner(watcher_id: &str) -> String {
    format!("watcher:{}", watcher_id.trim())
}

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
fn persist_verdict(
    store: &Store,
    scope: &ScopeConfig,
    profile: &WatcherProfile,
    deterministic: &WatcherVerdict,
    parsed: &WatcherVerdict,
    previous_prompt: Option<&str>,
    session_id: Option<&str>,
    manual: bool,
) -> anyhow::Result<WatcherRun> {
    let combined = stop_repeated_prompt(
        combine_verdict(profile, deterministic, parsed),
        previous_prompt,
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

/// Builds the bounded per-turn context: deterministic findings, prior open findings, goal.
fn build_watcher_context(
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
            context.push_str("Trigger: the latest orchestrator turn sealed clean (final).\n");
            if !answer.trim().is_empty() {
                context.push_str("Latest orchestrator final reply (excerpt):\n");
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
fn watcher_question(trigger: &WatcherTrigger) -> String {
    match trigger {
        WatcherTrigger::Manual => {
            "Manual watcher check: review the project state now and return the JSON verdict."
                .to_owned()
        }
        WatcherTrigger::FinalSeal { .. } => {
            "The orchestrator turn just sealed clean; review the project state and return the \
             JSON verdict."
                .to_owned()
        }
        WatcherTrigger::HumanChat { message } => message.clone(),
    }
}

/// Fail-closed verdict when the watcher model turn did not seal final.
fn failed_turn_verdict(reason: &str, detail: &str) -> WatcherVerdict {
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

/// Inputs for one bounded read-only watcher engine turn.
struct WatcherEngineTurnInput {
    session_id: String,
    assistant_seq: i64,
    question: String,
    system: String,
    standing: String,
    history: Vec<crate::assistant::AssistantMessage>,
    context: String,
    allowed_tools: Vec<String>,
}

/// Executes one bounded read-only watcher turn on the resolved watcher engine.
fn run_watcher_engine(
    deps: &WatcherWakeDeps,
    scope: &ScopeConfig,
    profile: &WatcherProfile,
    root: &str,
    input: WatcherEngineTurnInput,
) -> anyhow::Result<crate::agent::run::AgentTurnResult> {
    let run_root = fnscope_store::canonical_root(&scope.scan_root).unwrap_or_default();
    let run_scope = format!("watcher:{}:s{}", profile.id, input.assistant_seq);
    let cancel = deps.cancel.clone();
    if !run_root.is_empty() {
        deps.runs.register(&run_root, &run_scope, cancel.clone());
    }
    let ran = match &deps.engine {
        WatcherEngine::Builtin { backend } => {
            let input = crate::agent::run::TurnInput {
                store: Arc::clone(&deps.store),
                session_id: input.session_id,
                assistant_seq: input.assistant_seq,
                scan_root: scope.scan_root.clone(),
                terminal: Arc::clone(&deps.terminal),
                mode: "plan".to_owned(),
                access: "limited".to_owned(),
                allowed_tools: input.allowed_tools,
                read_only: true,
                tool_mode: "code".to_owned(),
                backend: Arc::clone(backend),
                system: format!("{}\n\n{}", input.system, input.standing),
                history: input.history,
                context: input.context,
                question: input.question,
                image: None,
                cancel: cancel.clone(),
                rescan: Some(Arc::clone(&deps.rescan)),
                project_scope_id: scope.id.clone(),
            };
            crate::agent::run::run_turn_with_ui(input, deps.ui.clone())
        }
        WatcherEngine::External {
            registry,
            engine_id,
        } => {
            let Some(engine) = registry.external(engine_id) else {
                if !run_root.is_empty() {
                    deps.runs.end(&run_root, &run_scope, &cancel);
                }
                return Err(anyhow::anyhow!(
                    "watcher engine `{engine_id}` is not registered"
                ));
            };
            let input = ExternalTurnInput {
                store: Arc::clone(&deps.store),
                session_id: input.session_id,
                assistant_seq: input.assistant_seq,
                project_scope_id: scope.id.clone(),
                mcp_base_url: deps.mcp_base_url.clone(),
                root: PathBuf::from(root),
                mode: "plan".to_owned(),
                access: "limited".to_owned(),
                question: input.question,
                context: format!("{}\n\n{}", input.context, input.standing),
                cancel: cancel.clone(),
                tool_transport: None,
                engine: &engine,
                read_only: true,
                allowed_tools: input.allowed_tools,
                watcher_id: Some(profile.id.clone()),
                parent_session_id: None,
                parent_action_id: None,
                rescan: Some(Arc::clone(&deps.rescan)),
            };
            crate::agent::engine::run_external_turn(registry, input)
        }
        WatcherEngine::Opencode {
            manager,
            provider,
            thinking,
        } => {
            let input = crate::agent::opencode::OpencodeTurnInput {
                store: Arc::clone(&deps.store),
                session_id: input.session_id,
                assistant_seq: input.assistant_seq,
                project_scope_id: scope.id.clone(),
                mcp_base_url: deps.mcp_base_url.clone(),
                root: PathBuf::from(root),
                mode: "plan".to_owned(),
                access: "limited".to_owned(),
                question: input.question,
                context: format!("{}\n\n{}", input.context, input.standing),
                provider: provider.clone(),
                thinking: thinking.clone(),
                watcher_id: Some(profile.id.clone()),
                allowed_tools: input.allowed_tools,
                read_only: true,
                cancel: cancel.clone(),
                rescan: Arc::clone(&deps.rescan),
            };
            crate::agent::opencode::run_turn(manager, input)
        }
    };
    if !run_root.is_empty() {
        deps.runs.end(&run_root, &run_scope, &cancel);
    }
    ran
}

/// Runs deterministic checks and one bounded read-only Built-in turn in the watcher session.
pub fn wake_watcher(
    deps: &WatcherWakeDeps,
    scope: &ScopeConfig,
    profile: &WatcherProfile,
    trigger: WatcherTrigger,
) -> anyhow::Result<WatcherRun> {
    let Some(root) = scope.project_root.as_deref() else {
        anyhow::bail!("watchers require a stored project scope");
    };
    let root_path = Path::new(root);
    let manual = matches!(&trigger, WatcherTrigger::Manual);
    // Deterministic checks always run first and spend zero tokens.
    let deterministic_findings = run_checks(&deps.store, root_path, profile)?;
    let deterministic = verdict_for(profile, &deterministic_findings);
    let question = watcher_question(&trigger);
    let context = build_watcher_context(
        &deps.store,
        scope,
        root_path,
        profile,
        &trigger,
        &deterministic_findings,
    );
    let session_key = crate::session_scope_key(scope);
    let owner = session_owner(&profile.id);
    let session = deps
        .store
        .get_or_create_assistant_session_for_owner_with_defaults(
            &session_key,
            &owner,
            deps.token_ceiling,
            &deps.compaction_mode,
        )?;
    let user = deps.store.append_assistant_message(
        &session.id,
        "user",
        &question,
        "complete",
        None,
        None,
    )?;
    let placeholder = deps.store.append_assistant_message(
        &session.id,
        "assistant",
        "",
        "streaming",
        None,
        Some(&user.id),
    )?;
    // Automatic wake turns are watcher-authored, so both rows carry the owner stamp.
    deps.store
        .set_assistant_origin(&session.id, user.seq, Some(&owner))?;
    deps.store
        .set_assistant_origin(&session.id, placeholder.seq, Some(&owner))?;
    let _turn_scope = bind_turn_scope(deps, &session.id, user.seq, placeholder.seq);
    let messages = deps
        .store
        .list_assistant_messages(&session.id, crate::MAX_SESSION_MESSAGES)?;
    let automatic_wake = !matches!(trigger, WatcherTrigger::HumanChat { .. });
    let previous_auto_prompt =
        if matches!(trigger, WatcherTrigger::FinalSeal { .. }) && profile.mode == "auto_continue" {
            previous_auto_next_prompt(&messages, &owner)
        } else {
            None
        };
    let verdict_history = if automatic_wake {
        auto_verdict_history(&messages, &owner)
    } else {
        messages.clone()
    };
    let ceiling = session.token_ceiling.max(1) as usize;
    let layers = assistant_memory::build_layers(
        &session,
        &verdict_history,
        &session.culture_notes,
        &[],
        &context,
        &[],
        None,
        &question,
        user.seq,
        ceiling,
    );
    // Standing instructions live in the ambient system slot, stable across turns.
    let standing = standing_instructions(profile);
    let now = chrono::Utc::now().to_rfc3339();
    let agent_session = deps.store.register_agent_session(&AgentSession {
        id: String::new(),
        project_scope_id: scope.id.clone(),
        session_kind: "watcher".to_owned(),
        parent_session_id: None,
        parent_action_id: None,
        owner_key: Some(owner),
        engine_id: deps.engine.engine_id().to_owned(),
        external_session_id: None,
        event_scope_id: format!("s{}", placeholder.seq),
        label: profile.name.clone(),
        interaction_mode: "supervised".to_owned(),
        model: deps.model.clone(),
        thinking: deps.thinking.clone(),
        status: "running".to_owned(),
        created_at: now.clone(),
        updated_at: now,
    })?;
    let allowed_tools = resolve_allowed_tools(profile);
    let ran = run_watcher_engine(
        deps,
        scope,
        profile,
        root,
        WatcherEngineTurnInput {
            session_id: session.id.clone(),
            assistant_seq: placeholder.seq,
            question: question.clone(),
            system: layers.system,
            standing,
            history: layers.history,
            context,
            allowed_tools,
        },
    );
    let result = match ran {
        Ok(result) => result,
        Err(error) => {
            let _ = deps.store.update_agent_session(
                &scope.id,
                &agent_session.id,
                Some("failed"),
                None,
                None,
                None,
            );
            let text = format!("watcher turn failed: {error}");
            let _ = deps.store.update_assistant_message(
                &session.id,
                placeholder.seq,
                "interrupted",
                Some(&text),
                None,
            );
            let parsed = failed_turn_verdict("error", &text);
            return persist_verdict(
                &deps.store,
                scope,
                profile,
                &deterministic,
                &parsed,
                None,
                Some(&agent_session.id),
                manual,
            );
        }
    };
    let session_status = match result.reason {
        "final" => "completed",
        "cancelled" => "cancelled",
        _ => "failed",
    };
    deps.store.update_agent_session(
        &scope.id,
        &agent_session.id,
        Some(session_status),
        None,
        None,
        None,
    )?;
    let parsed = if result.reason == "final" {
        if result.wrote {
            failed_turn_verdict(
                "read_only_violation",
                "The watcher engine reported a workspace write during a read-only turn; its verdict was refused.",
            )
        } else {
            parse_verdict(&result.answer, profile)
        }
    } else {
        failed_turn_verdict(
            result.reason,
            &format!(
                "The watcher model turn sealed with reason `{}` instead of final; no verdict was accepted.",
                result.reason
            ),
        )
    };
    persist_verdict(
        &deps.store,
        scope,
        profile,
        &deterministic,
        &parsed,
        previous_auto_prompt.as_deref(),
        Some(&agent_session.id),
        manual,
    )
}

/// Runs one bounded read-only human chat turn in the watcher's own session.
///
/// Chat rows stay unstamped (human-initiated); no verdict is parsed, no finding is
/// stored and the watcher's scope state is left untouched.
pub fn chat_watcher(
    deps: &WatcherWakeDeps,
    scope: &ScopeConfig,
    profile: &WatcherProfile,
    message: &str,
) -> anyhow::Result<String> {
    let Some(root) = scope.project_root.as_deref() else {
        anyhow::bail!("watchers require a stored project scope");
    };
    let root_path = Path::new(root);
    let deterministic_findings = run_checks(&deps.store, root_path, profile)?;
    let trigger = WatcherTrigger::HumanChat {
        message: message.to_owned(),
    };
    let context = build_watcher_context(
        &deps.store,
        scope,
        root_path,
        profile,
        &trigger,
        &deterministic_findings,
    );
    let session_key = crate::session_scope_key(scope);
    let owner = session_owner(&profile.id);
    let session = deps
        .store
        .get_or_create_assistant_session_for_owner_with_defaults(
            &session_key,
            &owner,
            deps.token_ceiling,
            &deps.compaction_mode,
        )?;
    let user = deps.store.append_assistant_message(
        &session.id,
        "user",
        message,
        "complete",
        None,
        None,
    )?;
    let placeholder = deps.store.append_assistant_message(
        &session.id,
        "assistant",
        "",
        "streaming",
        None,
        Some(&user.id),
    )?;
    let _turn_scope = bind_turn_scope(deps, &session.id, user.seq, placeholder.seq);
    let messages = deps
        .store
        .list_assistant_messages(&session.id, crate::MAX_SESSION_MESSAGES)?;
    let ceiling = session.token_ceiling.max(1) as usize;
    let layers = assistant_memory::build_layers(
        &session,
        &messages,
        &session.culture_notes,
        &[],
        &context,
        &[],
        None,
        message,
        user.seq,
        ceiling,
    );
    let standing = chat_standing_instructions(profile);
    let now = chrono::Utc::now().to_rfc3339();
    let agent_session = deps.store.register_agent_session(&AgentSession {
        id: String::new(),
        project_scope_id: scope.id.clone(),
        session_kind: "watcher".to_owned(),
        parent_session_id: None,
        parent_action_id: None,
        owner_key: Some(owner),
        engine_id: deps.engine.engine_id().to_owned(),
        external_session_id: None,
        event_scope_id: format!("s{}", placeholder.seq),
        label: profile.name.clone(),
        interaction_mode: "supervised".to_owned(),
        model: deps.model.clone(),
        thinking: deps.thinking.clone(),
        status: "running".to_owned(),
        created_at: now.clone(),
        updated_at: now,
    })?;
    let ran = run_watcher_engine(
        deps,
        scope,
        profile,
        root,
        WatcherEngineTurnInput {
            session_id: session.id.clone(),
            assistant_seq: placeholder.seq,
            question: message.to_owned(),
            system: layers.system,
            standing,
            history: layers.history,
            context,
            allowed_tools: resolve_allowed_tools(profile),
        },
    );
    let result = match ran {
        Ok(result) => result,
        Err(error) => {
            let _ = deps.store.update_agent_session(
                &scope.id,
                &agent_session.id,
                Some("failed"),
                None,
                None,
                None,
            );
            let text = format!("watcher chat turn failed: {error}");
            let _ = deps.store.update_assistant_message(
                &session.id,
                placeholder.seq,
                "interrupted",
                Some(&text),
                None,
            );
            return Err(anyhow::anyhow!(text));
        }
    };
    let session_status = match result.reason {
        "final" => "completed",
        "cancelled" => "cancelled",
        _ => "failed",
    };
    deps.store.update_agent_session(
        &scope.id,
        &agent_session.id,
        Some(session_status),
        None,
        None,
        None,
    )?;
    if result.reason != "final" {
        return Err(anyhow::anyhow!(
            "watcher chat turn ended with `{}` instead of final",
            result.reason
        ));
    }
    if result.wrote {
        let text = "The watcher engine reported a workspace write during a read-only chat turn; its reply was refused.";
        let _ = deps.store.update_assistant_message(
            &session.id,
            placeholder.seq,
            "interrupted",
            Some(text),
            None,
        );
        deps.store.update_agent_session(
            &scope.id,
            &agent_session.id,
            Some("failed"),
            None,
            None,
            None,
        )?;
        return Err(anyhow::anyhow!(text));
    }
    Ok(result.answer)
}

/// Upper bound on a configured auto-continue countdown, in seconds.
pub const MAX_COUNTDOWN_SECONDS: i64 = 3600;
/// Maximum time one countdown poll sleeps before rechecking presence.
pub const COUNTDOWN_POLL_MS: u64 = 250;

/// One pending auto-continue countdown as the browser renders it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CountdownView {
    /// Watcher that scheduled the countdown.
    pub watcher_id: String,
    /// `running` or `paused`.
    pub state: String,
    /// Whole seconds left, rounded up; frozen while paused.
    pub remaining_seconds: i64,
    /// Configured countdown duration.
    pub total_seconds: i64,
    /// Exact prompt that will be sent when the countdown expires.
    pub prompt: String,
}

/// Why a pending auto-continue stopped, shown so every stop wakes the human.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StopView {
    /// halt | activity | paused | cancelled | take_over | human | turn_limit |
    /// dispatch_failed.
    pub reason: String,
    /// One-line human-readable explanation.
    pub message: String,
    /// RFC 3339 instant the stop was recorded.
    pub at: String,
}

/// Result of one countdown presence tick.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CountdownPoll {
    /// The countdown was cancelled, replaced or already claimed.
    Gone,
    /// The countdown is frozen and waiting for the human.
    Paused,
    /// The countdown is still running; sleep up to this long before rechecking.
    Waiting(Duration),
    /// The countdown reached zero; the prompt is claimed exactly once.
    Ready(String),
}

struct PendingCountdown {
    token: u64,
    watcher_id: String,
    prompt: String,
    total_seconds: i64,
    deadline: Instant,
    remaining: Duration,
    paused: bool,
    presence_aware: bool,
    activity_seq: u64,
}

impl PendingCountdown {
    fn view(&self) -> CountdownView {
        let remaining = if self.paused {
            self.remaining
        } else {
            self.deadline.saturating_duration_since(Instant::now())
        };
        CountdownView {
            watcher_id: self.watcher_id.clone(),
            state: if self.paused { "paused" } else { "running" }.to_owned(),
            remaining_seconds: remaining.as_secs_f64().ceil().max(0.0) as i64,
            total_seconds: self.total_seconds,
            prompt: self.prompt.clone(),
        }
    }
}

#[derive(Default)]
struct ProjectPresence {
    activity_seq: u64,
    token_seq: u64,
    pending: HashMap<String, PendingCountdown>,
    stops: HashMap<String, StopView>,
}

/// In-memory presence clock and pending auto-continue countdowns per project.
///
/// Countdowns are deliberately ephemeral: a server restart wakes the human
/// instead of replaying a stale automatic turn.
#[derive(Default)]
pub struct WatcherPresence {
    projects: Mutex<HashMap<String, ProjectPresence>>,
}

fn stop_now(reason: &str, message: String) -> StopView {
    StopView {
        reason: reason.to_owned(),
        message,
        at: chrono::Utc::now().to_rfc3339(),
    }
}

impl WatcherPresence {
    /// Creates an empty presence registry.
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, ProjectPresence>> {
        self.projects
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Schedules (or replaces) one watcher's countdown and returns its token.
    pub fn schedule(
        &self,
        project: &str,
        profile: &WatcherProfile,
        prompt: &str,
        seconds: i64,
    ) -> u64 {
        let mut guard = self.lock();
        let state = guard.entry(project.to_owned()).or_default();
        state.token_seq += 1;
        let token = state.token_seq;
        let total = seconds.clamp(0, MAX_COUNTDOWN_SECONDS);
        let duration = Duration::from_secs(total as u64);
        let activity_seq = state.activity_seq;
        state.pending.insert(
            profile.id.clone(),
            PendingCountdown {
                token,
                watcher_id: profile.id.clone(),
                prompt: prompt.to_owned(),
                total_seconds: total,
                deadline: Instant::now() + duration,
                remaining: duration,
                paused: false,
                presence_aware: profile.presence_aware,
                activity_seq,
            },
        );
        state.stops.remove(&profile.id);
        token
    }

    /// Records human activity and pauses every presence-aware running countdown.
    pub fn activity(&self, project: &str, kind: &str) -> usize {
        let mut guard = self.lock();
        let Some(state) = guard.get_mut(project) else {
            return 0;
        };
        state.activity_seq += 1;
        let now = Instant::now();
        let mut paused = 0;
        for pending in state.pending.values_mut() {
            if !pending.presence_aware || pending.paused {
                continue;
            }
            pending.remaining = pending.deadline.saturating_duration_since(now);
            pending.paused = true;
            paused += 1;
            state.stops.insert(
                pending.watcher_id.clone(),
                stop_now(
                    "activity",
                    format!("Countdown paused: human activity ({kind})."),
                ),
            );
        }
        paused
    }

    /// Cancels every pending countdown because the human took over with a turn.
    pub fn human_preempt(&self, project: &str, message: &str) -> usize {
        let mut guard = self.lock();
        let Some(state) = guard.get_mut(project) else {
            return 0;
        };
        state.activity_seq += 1;
        let keys: Vec<String> = state.pending.keys().cloned().collect();
        for key in &keys {
            state.pending.remove(key);
            state
                .stops
                .insert(key.clone(), stop_now("human", message.to_owned()));
        }
        keys.len()
    }

    /// Freezes one countdown; returns `None` when no countdown is pending.
    pub fn pause(&self, project: &str, watcher_id: &str) -> Option<CountdownView> {
        let mut guard = self.lock();
        let state = guard.get_mut(project)?;
        let now = Instant::now();
        let view = {
            let pending = state.pending.get_mut(watcher_id)?;
            if !pending.paused {
                pending.remaining = pending.deadline.saturating_duration_since(now);
                pending.paused = true;
            }
            pending.view()
        };
        state.stops.insert(
            watcher_id.to_owned(),
            stop_now("paused", "Countdown paused by the human.".to_owned()),
        );
        Some(view)
    }

    /// Resumes a paused countdown from its frozen remaining time.
    pub fn resume(&self, project: &str, watcher_id: &str) -> Option<CountdownView> {
        let mut guard = self.lock();
        let state = guard.get_mut(project)?;
        let view = {
            let pending = state.pending.get_mut(watcher_id)?;
            pending.deadline = Instant::now() + pending.remaining;
            pending.paused = false;
            pending.view()
        };
        state.stops.remove(watcher_id);
        Some(view)
    }

    /// Discards one pending countdown and wakes the human with a notice.
    pub fn cancel(&self, project: &str, watcher_id: &str) -> bool {
        let mut guard = self.lock();
        let Some(state) = guard.get_mut(project) else {
            return false;
        };
        if state.pending.remove(watcher_id).is_none() {
            return false;
        }
        state.stops.insert(
            watcher_id.to_owned(),
            stop_now("cancelled", "Countdown cancelled by the human.".to_owned()),
        );
        true
    }

    /// Cancels the countdown and hands the pending prompt to the human.
    pub fn take_over(&self, project: &str, watcher_id: &str) -> Option<String> {
        let mut guard = self.lock();
        let state = guard.get_mut(project)?;
        let pending = state.pending.remove(watcher_id)?;
        state.stops.insert(
            watcher_id.to_owned(),
            stop_now(
                "take_over",
                "Taken over by the human; prompt handed back to the composer.".to_owned(),
            ),
        );
        Some(pending.prompt)
    }

    /// Cancels every pending countdown; a halt vetoes all auto-continue turns.
    pub fn halt(&self, project: &str, actor_id: &str, actor_label: &str) {
        let mut guard = self.lock();
        let state = guard.entry(project.to_owned()).or_default();
        let mut keys: Vec<String> = state.pending.drain().map(|(key, _)| key).collect();
        if !keys.iter().any(|key| key == actor_id) {
            keys.push(actor_id.to_owned());
        }
        for key in keys {
            let message = if key == actor_id {
                format!("Halt: `{actor_label}` stopped automatic continuation.")
            } else {
                format!("Auto-continue vetoed: `{actor_label}` halted.")
            };
            state.stops.insert(key, stop_now("halt", message));
        }
    }

    /// Records one stop notice without touching a countdown.
    pub fn record_stop(&self, project: &str, watcher_id: &str, reason: &str, message: &str) {
        let mut guard = self.lock();
        let state = guard.entry(project.to_owned()).or_default();
        state
            .stops
            .insert(watcher_id.to_owned(), stop_now(reason, message.to_owned()));
    }

    /// Drops a stale stop notice, e.g. after a fresh manual check.
    pub fn clear_stop(&self, project: &str, watcher_id: &str) {
        let mut guard = self.lock();
        if let Some(state) = guard.get_mut(project) {
            state.stops.remove(watcher_id);
        }
    }

    /// Snapshot of pending countdowns and stop notices for the watcher list route.
    pub fn snapshot(
        &self,
        project: &str,
    ) -> (HashMap<String, CountdownView>, HashMap<String, StopView>) {
        let guard = self.lock();
        let Some(state) = guard.get(project) else {
            return (HashMap::new(), HashMap::new());
        };
        let countdowns = state
            .pending
            .iter()
            .map(|(id, pending)| (id.clone(), pending.view()))
            .collect();
        (countdowns, state.stops.clone())
    }

    /// Advances one countdown task without blocking.
    pub fn poll(&self, project: &str, watcher_id: &str, token: u64) -> CountdownPoll {
        let mut guard = self.lock();
        let Some(state) = guard.get_mut(project) else {
            return CountdownPoll::Gone;
        };
        let current_activity = state.activity_seq;
        let (token_matches, paused, needs_pause, deadline, prompt, watcher) = {
            let Some(pending) = state.pending.get(watcher_id) else {
                return CountdownPoll::Gone;
            };
            (
                pending.token == token,
                pending.paused,
                pending.presence_aware && pending.activity_seq != current_activity,
                pending.deadline,
                pending.prompt.clone(),
                pending.watcher_id.clone(),
            )
        };
        if !token_matches {
            return CountdownPoll::Gone;
        }
        if paused {
            return CountdownPoll::Paused;
        }
        let now = Instant::now();
        if needs_pause {
            if let Some(pending) = state.pending.get_mut(watcher_id) {
                pending.remaining = deadline.saturating_duration_since(now);
                pending.paused = true;
            }
            state.stops.insert(
                watcher,
                stop_now(
                    "activity",
                    "Countdown paused: human activity was detected.".to_owned(),
                ),
            );
            return CountdownPoll::Paused;
        }
        if deadline > now {
            return CountdownPoll::Waiting(deadline - now);
        }
        state.pending.remove(watcher_id);
        CountdownPoll::Ready(prompt)
    }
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

    fn stored(seq: i64, role: &str, content: &str, origin: Option<&str>) -> StoredMessage {
        StoredMessage {
            id: format!("am_{seq}"),
            session_id: "as_test".to_owned(),
            seq,
            role: role.to_owned(),
            content: content.to_owned(),
            status: "complete".to_owned(),
            actions_json: None,
            source_msg_id: None,
            created_at: "2026-12-26T00:00:00Z".to_owned(),
            reply_to_seq: None,
            reply_snippet: None,
            model: None,
            usage_json: None,
            duration_ms: None,
            origin: origin.map(str::to_owned),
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

    #[test]
    fn auto_verdict_history_drops_own_auto_turns_but_keeps_human_chat() {
        let owner = session_owner("wat_1");
        let messages = vec![
            stored(1, "user", "human question", None),
            stored(2, "assistant", "human answer", None),
            stored(3, "user", "auto question", Some(&owner)),
            stored(4, "assistant", "{\"verdict\":\"nudge\"}", Some(&owner)),
        ];
        let filtered = auto_verdict_history(&messages, &owner);
        assert_eq!(filtered.len(), 2);
        assert_eq!(filtered[0].content, "human question");
        assert_eq!(filtered[1].content, "human answer");
    }

    #[test]
    fn previous_auto_prompt_reads_latest_auto_verdict_only() {
        let owner = session_owner("wat_1");
        let messages = vec![
            stored(
                1,
                "assistant",
                "{\"verdict\":\"nudge\",\"nextPrompt\":\"First prompt\"}",
                Some(&owner),
            ),
            stored(2, "user", "human", None),
            stored(
                3,
                "assistant",
                "{\"verdict\":\"nudge\",\"nextPrompt\":\"Latest prompt\"}",
                Some(&owner),
            ),
            {
                let mut placeholder = stored(4, "assistant", "", Some(&owner));
                placeholder.status = "streaming".to_owned();
                placeholder
            },
        ];
        assert_eq!(
            previous_auto_next_prompt(&messages, &owner).as_deref(),
            Some("Latest prompt")
        );
    }

    #[test]
    fn stop_repeated_prompt_halts_identical_auto_continuation() {
        let combined = WatcherVerdict {
            verdict: "nudge".to_owned(),
            next_prompt: Some("Continue with graph change review".to_owned()),
            rationale: "open gaps".to_owned(),
            findings: Vec::new(),
        };
        let stopped =
            stop_repeated_prompt(combined.clone(), Some("Continue with graph change review"));
        assert_eq!(stopped.verdict, "halt");
        assert_eq!(stopped.next_prompt, None);
        assert!(stopped.rationale.contains("repeated the same next prompt"));
        assert!(stopped
            .findings
            .iter()
            .any(|item| item.key == REPEATED_PROMPT_KEY && item.severity == "error"));

        let changed = stop_repeated_prompt(combined, Some("A different prompt"));
        assert_eq!(changed.verdict, "nudge");
        assert_eq!(
            changed.next_prompt.as_deref(),
            Some("Continue with graph change review")
        );
    }

    #[test]
    fn clip_excerpt_keeps_both_the_opening_and_the_conclusion() {
        let text = format!("OPENING {} CONCLUSION", "x".repeat(200));
        let clipped = clip_excerpt(&text, 80);
        assert!(clipped.chars().count() <= 81);
        assert!(clipped.starts_with("OPENING"));
        assert!(clipped.ends_with("CONCLUSION"));
    }

    #[test]
    fn parse_verdict_reads_json_inside_prose_and_fences() {
        let answered = parse_verdict(
            "Done reviewing.\n```json\n{\"verdict\":\"continue\",\"rationale\":\"Goal still open\",\
             \"nextPrompt\":\"Finish the ledger\",\"findings\":[{\"title\":\"Missing edge\",\
             \"severity\":\"warning\",\"detail\":\"Draft has no edge\"}]}\n```",
            &profile("nudge"),
        );
        assert_eq!(answered.verdict, "continue");
        assert_eq!(answered.rationale, "Goal still open");
        assert_eq!(answered.next_prompt.as_deref(), Some("Finish the ledger"));
        assert_eq!(answered.findings.len(), 1);
        assert_eq!(answered.findings[0].severity, "warn");
        assert_eq!(answered.findings[0].title, "Missing edge");
        assert!(answered.findings[0].key.starts_with("llm-"));
    }

    #[test]
    fn parse_verdict_malformed_answer_fails_closed_as_halt() {
        let prose = "I think things look fine, keep going!";
        let verdict = parse_verdict(prose, &profile("nudge"));
        assert_eq!(verdict.verdict, "halt");
        assert_eq!(verdict.rationale, prose);
        assert_eq!(verdict.next_prompt, None);
        assert_eq!(verdict.findings.len(), 1);
        assert_eq!(verdict.findings[0].key, MALFORMED_VERDICT_KEY);
        assert_eq!(verdict.findings[0].severity, "error");

        let bad_verdict = parse_verdict("{\"verdict\":\"shipit\"}", &profile("nudge"));
        assert_eq!(bad_verdict.verdict, "halt");
        assert_eq!(bad_verdict.rationale, "{\"verdict\":\"shipit\"}");
        assert_eq!(bad_verdict.findings[0].key, MALFORMED_VERDICT_KEY);
    }

    #[test]
    fn parse_verdict_suppresses_prompts_for_audit_and_complete() {
        let raw = "{\"verdict\":\"nudge\",\"rationale\":\"fix\",\"nextPrompt\":\"Do it\"}";
        let audit = parse_verdict(raw, &profile("audit_only"));
        assert_eq!(audit.verdict, "nudge");
        assert_eq!(audit.next_prompt, None);

        let complete = parse_verdict(
            "{\"verdict\":\"complete\",\"rationale\":\"done\",\"nextPrompt\":\"No more\"}",
            &profile("nudge"),
        );
        assert_eq!(complete.verdict, "complete");
        assert_eq!(complete.next_prompt, None);
    }

    #[test]
    fn parse_verdict_keys_unkeyed_findings_stably_and_drops_untitled() {
        let raw = "{\"verdict\":\"nudge\",\"findings\":[{\"title\":\"Broken schema\",\
                   \"severity\":\"high\"},{\"title\":\"Broken schema\"},{\"title\":\"\"},\
                   {\"key\":\"custom\",\"title\":\"Dangling edge\",\"severity\":\"info\"}]}";
        let first = parse_verdict(raw, &profile("nudge"));
        let second = parse_verdict(raw, &profile("nudge"));
        assert_eq!(first.findings.len(), 2);
        assert_eq!(first.findings[0].key, second.findings[0].key);
        assert_eq!(first.findings[0].severity, "error");
        assert_eq!(first.findings[1].key, "custom");
        assert_eq!(first.findings[1].severity, "info");
    }

    #[test]
    fn combine_verdict_lets_deterministic_blockers_win() {
        let deterministic = verdict_for(
            &profile("nudge"),
            &[finding(
                "error",
                "schema-empty:x".to_owned(),
                "Empty".to_owned(),
                "Add fields".to_owned(),
            )],
        );
        let parsed = parse_verdict(
            "{\"verdict\":\"continue\",\"rationale\":\"all good\",\"nextPrompt\":\"Go\"}",
            &profile("nudge"),
        );
        let combined = combine_verdict(&profile("nudge"), &deterministic, &parsed);
        assert_eq!(combined.verdict, "halt");
        assert!(combined.rationale.contains("Empty schema") || combined.rationale.contains("fix"));
        assert_eq!(combined.findings.len(), 1);
        assert!(combined.next_prompt.is_some(), "halt still stages a digest");
    }

    #[test]
    fn combine_verdict_keeps_model_nudge_with_staged_fallback_prompt() {
        let deterministic = verdict_for(&profile("nudge"), &[]);
        let parsed = parse_verdict(
            "{\"verdict\":\"nudge\",\"rationale\":\"the goal has one open question\"}",
            &profile("nudge"),
        );
        let combined = combine_verdict(&profile("nudge"), &deterministic, &parsed);
        assert_eq!(combined.verdict, "nudge");
        assert!(combined
            .next_prompt
            .as_deref()
            .unwrap_or("")
            .contains("Goal Conductor"));
    }

    #[test]
    fn allowed_tools_fail_closed_on_empty_and_bad_json() {
        let mut watcher = profile("nudge");
        watcher.allowed_tools_json = "[]".to_owned();
        assert_eq!(
            resolve_allowed_tools(&watcher),
            vec![NO_TOOLS_SENTINEL.to_owned()],
            "explicitly empty must not admit the whole catalog"
        );
        watcher.allowed_tools_json = "not json".to_owned();
        assert_eq!(
            resolve_allowed_tools(&watcher).len(),
            DEFAULT_WATCHER_TOOLS.len()
        );
        watcher.allowed_tools_json = "[\" goal.get \",\"goal.get\",\"annotation.list\"]".to_owned();
        assert_eq!(
            resolve_allowed_tools(&watcher),
            vec!["goal.get".to_owned(), "annotation.list".to_owned()]
        );
    }

    #[test]
    fn auto_wake_requires_enabled_state_and_remaining_turns() {
        let mut watcher = profile("nudge");
        watcher.max_consecutive_turns = 2;
        let mut state = WatcherScopeState {
            project_scope_id: "p".to_owned(),
            watcher_id: watcher.id.clone(),
            enabled: true,
            last_session_id: None,
            consecutive_turns: 1,
            last_finding: None,
            updated_at: String::new(),
        };
        assert!(!auto_wake_allowed(&watcher, None));
        assert!(auto_wake_allowed(&watcher, Some(&state)));
        state.consecutive_turns = 2;
        assert!(!auto_wake_allowed(&watcher, Some(&state)));
        state.consecutive_turns = 0;
        state.enabled = false;
        assert!(!auto_wake_allowed(&watcher, Some(&state)));
        state.enabled = true;
        watcher.enabled = false;
        assert!(!auto_wake_allowed(&watcher, Some(&state)));
    }

    #[test]
    fn standing_instructions_carry_role_profile_rules_and_contract() {
        let mut watcher = profile("nudge");
        watcher.instructions = "Watch the goal until it is verified.".to_owned();
        let text = standing_instructions(&watcher);
        assert!(text.contains("Goal Conductor"));
        assert!(text.contains("Watch the goal until it is verified."));
        assert!(text.contains("\"verdict\""));
        assert!(text.contains("malformed answer halts automatically"));
    }

    #[test]
    fn default_watcher_tools_match_the_canonical_read_only_catalog() {
        assert_eq!(DEFAULT_WATCHER_TOOLS.len(), 18);
        assert!(DEFAULT_WATCHER_TOOLS.contains(&"annotation.list"));
        assert!(DEFAULT_WATCHER_TOOLS.contains(&"workspace.list_dir"));
        assert!(!DEFAULT_WATCHER_TOOLS.contains(&"workspace.listDir"));
        assert!(!DEFAULT_WATCHER_TOOLS.contains(&"change.list"));
        assert!(!DEFAULT_WATCHER_TOOLS.contains(&"type.list"));
        let unique: BTreeSet<&str> = DEFAULT_WATCHER_TOOLS.iter().copied().collect();
        assert_eq!(unique.len(), DEFAULT_WATCHER_TOOLS.len());
    }

    #[test]
    fn halt_drains_every_project_countdown_and_labels_the_actor() {
        let presence = WatcherPresence::new();
        let mut earlier = profile("auto_continue");
        earlier.id = "wat_earlier".to_owned();
        let mut later = profile("auto_continue");
        later.id = "wat_later".to_owned();
        presence.schedule("project", &earlier, "earlier prompt", 30);
        presence.schedule("project", &later, "later prompt", 30);

        presence.halt("project", "wat_later", "Later Watcher");

        let (countdowns, stops) = presence.snapshot("project");
        assert!(countdowns.is_empty(), "halt drains every pending countdown");
        assert_eq!(stops["wat_later"].reason, "halt");
        assert!(stops["wat_later"]
            .message
            .contains("Halt: `Later Watcher` stopped automatic continuation."));
        assert_eq!(stops["wat_earlier"].reason, "halt");
        assert!(stops["wat_earlier"]
            .message
            .contains("Auto-continue vetoed: `Later Watcher` halted."));
    }
}

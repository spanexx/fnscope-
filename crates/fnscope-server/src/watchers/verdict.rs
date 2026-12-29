//! Lenient watcher verdict parsing, repeated-prompt guards and verdict merging.

use super::checks::verdict_for;
use super::types::{
    finding, WatcherFinding, WatcherVerdict, DISPATCH_FAILED_KEY, ENGINE_BLOCKED_KEY,
    MALFORMED_VERDICT_KEY, MAX_LLM_FINDINGS, MODEL_UNAVAILABLE_KEY, NO_PROGRESS_KEY,
    REPEATED_PROMPT_KEY, TURN_FAILED_KEY, TURN_LIMIT_KEY,
};
use super::util::clip_chars;
use fnscope_store::{AssistantMessage as StoredMessage, WatcherProfile};
use serde_json::Value;
use std::collections::BTreeSet;

/// Drops prior automatic verdict turns from watcher model history to avoid self-anchoring.
pub(super) fn auto_verdict_history(messages: &[StoredMessage], owner: &str) -> Vec<StoredMessage> {
    messages
        .iter()
        .filter(|message| message.origin.as_deref() != Some(owner))
        .cloned()
        .collect()
}

/// Last automatic prompt this watcher proposed, when the latest auto turn had one.
pub(super) fn previous_auto_next_prompt(messages: &[StoredMessage], owner: &str) -> Option<String> {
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
pub(super) fn stop_repeated_prompt(
    mut verdict: WatcherVerdict,
    previous: Option<&str>,
) -> WatcherVerdict {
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

/// Internal fail-closed / brake findings that are not project progress evidence.
fn is_internal_finding(key: &str) -> bool {
    matches!(
        key,
        MALFORMED_VERDICT_KEY
            | TURN_LIMIT_KEY
            | ENGINE_BLOCKED_KEY
            | TURN_FAILED_KEY
            | MODEL_UNAVAILABLE_KEY
            | DISPATCH_FAILED_KEY
            | REPEATED_PROMPT_KEY
            | NO_PROGRESS_KEY
    )
}

/// Sorted `(key, severity)` pairs that identify one run's unresolved project findings.
fn findings_signature(findings: &[WatcherFinding]) -> Vec<(String, String)> {
    let mut pairs: Vec<(String, String)> = findings
        .iter()
        .filter(|item| !is_internal_finding(item.key.as_str()))
        .map(|item| (item.key.clone(), item.severity.clone()))
        .collect();
    pairs.sort();
    pairs.dedup();
    pairs
}

/// Stops automatic continuation when a run reports the same unresolved findings again.
///
/// Comparing the finding set catches reworded prompts and alternating watcher
/// profiles that the exact-prompt guard misses.
pub(super) fn stop_unchanged_findings(
    mut verdict: WatcherVerdict,
    previous: &[WatcherFinding],
    automatic: bool,
) -> WatcherVerdict {
    if !automatic
        || !matches!(verdict.verdict.as_str(), "continue" | "nudge")
        || verdict.findings.is_empty()
        || previous.is_empty()
    {
        return verdict;
    }
    if findings_signature(&verdict.findings) != findings_signature(previous) {
        return verdict;
    }
    verdict.findings.push(finding(
        "error",
        NO_PROGRESS_KEY.to_owned(),
        "Watcher found no progress".to_owned(),
        "The same findings remained since the previous automatic run; automatic continuation stopped for human review.".to_owned(),
    ));
    verdict.verdict = "halt".to_owned();
    verdict.next_prompt = None;
    let base = verdict.rationale.trim();
    verdict.rationale = if base.is_empty() {
        "The same findings remained since the last run; halted for human review.".to_owned()
    } else {
        format!("The same findings remained since the last run; halted for human review. {base}")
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
    let mut findings = parse_findings(object.get("findings"));
    if profile.id == fnscope_model::PLANNING_WATCHER_ID {
        // Planning Watcher model suggestions (industry standards / novel ideas)
        // are advisory only and must never escalate beyond info.
        for item in &mut findings {
            item.severity = "info".to_owned();
        }
    }
    WatcherVerdict {
        verdict,
        next_prompt,
        rationale,
        findings,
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
    let (mut verdict, mut rationale, mut next_prompt) = if escalate {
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
    // A model that echoes only info notes cannot make them actionable; keep
    // the run complete instead of auto-dispatching a prompt for user-only work.
    if !escalate
        && matches!(verdict.as_str(), "continue" | "nudge")
        && !parsed.findings.is_empty()
        && parsed.findings.iter().all(|item| item.severity == "info")
        && findings.iter().all(|item| item.severity == "info")
    {
        verdict = "complete".to_owned();
        rationale = verdict_for(profile, &findings).rationale;
        next_prompt = None;
    }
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

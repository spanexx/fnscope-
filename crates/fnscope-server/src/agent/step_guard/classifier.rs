//! Progress-classifier prompt and bounded backend call for step limits.
//!
//! One job: turn a bounded `StepLimitReport` into a very small YES/NO question
//! and run it with a hard timeout. Parsing and policy stay in the pure crate.

use fnscope_agent::controller::step_guard::{decision_label, StepLimitDecision, StepLimitReport};
use std::fmt::Write as _;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Arc;
use std::time::Duration;

use crate::assistant::AssistantBackend;

/// Very small system prompt: the classifier never calls tools or writes prose.
pub const CLASSIFIER_SYSTEM: &str =
    "You are a progress classifier for an autonomous coding agent. \
Answer only about whether the agent is making real progress on the user's task. \
Reply with exactly one line: YES or NO, then if helpful a second line starting with REASON: \
followed by one short sentence. Never call tools. If unsure or the report looks stuck, answer NO.";

/// Returns the classifier system prompt for embedders and tests.
pub fn classifier_system() -> &'static str {
    CLASSIFIER_SYSTEM
}

/// Builds the bounded yes/no prompt from the pure report.
pub fn build_prompt(report: &StepLimitReport) -> String {
    let mut prompt = String::new();
    let _ = writeln!(
        prompt,
        "Should the agent continue automatically for one more chunk of {} steps?",
        report.soft_limit
    );
    let _ = writeln!(
        prompt,
        "Steps used: {} | soft chunk: {} | hard cap: {} | auto-continues: {}/{}",
        report.step,
        report.soft_limit,
        report.hard_step_cap,
        report.auto_continues_used,
        report.auto_continue_cap
    );
    let _ = writeln!(
        prompt,
        "Tool calls: {} | duplicate streak: {} | alternating: {} | consecutive failures: {}",
        report.tool_calls,
        report.duplicate_calls,
        report.alternating_calls,
        report.consecutive_failures
    );
    if let Some(elapsed) = report.elapsed_ms {
        let _ = writeln!(prompt, "Elapsed: {} ms", elapsed);
    }
    if report.open_tasks.is_empty() {
        let _ = writeln!(prompt, "Open tasks: none");
    } else {
        let _ = writeln!(prompt, "Open tasks: {}", report.open_tasks.join("; "));
    }
    if report.recent_tools.is_empty() {
        let _ = writeln!(prompt, "Recent tools: none");
    } else {
        let _ = writeln!(prompt, "Recent tools (newest last):");
        for tool in &report.recent_tools {
            let _ = writeln!(prompt, "- {tool}");
        }
    }
    if report.last_text_excerpt.is_empty() {
        let _ = writeln!(prompt, "Last assistant text: (none)");
    } else {
        let _ = writeln!(prompt, "Last assistant text: {}", report.last_text_excerpt);
    }
    let _ = writeln!(
        prompt,
        "Answer YES or NO first, then REASON: <one short sentence>."
    );
    prompt
}

/// Runs the classifier on an isolated backend clone with a bounded timeout.
///
/// A timeout abandons the worker (it cannot cancel a synchronous HTTP call) but
/// returns immediately so the watcher can fail closed to AskUser.
pub fn classify(
    backend: &Arc<dyn AssistantBackend>,
    report: &StepLimitReport,
    timeout: Duration,
) -> Result<String, String> {
    let classifier = backend
        .classifier_backend()
        .unwrap_or_else(|| Arc::clone(backend));
    let system = CLASSIFIER_SYSTEM.to_owned();
    let prompt = build_prompt(report);
    let (sender, receiver) = mpsc::channel();
    std::thread::Builder::new()
        .name("step-limit-classifier".to_owned())
        .spawn(move || {
            let result = classifier.answer(&system, &[], &prompt, None);
            let _ = sender.send(result);
        })
        .map_err(|error| format!("could not start progress check: {error}"))?;
    match receiver.recv_timeout(timeout) {
        Ok(result) => result,
        Err(RecvTimeoutError::Timeout) => Err("progress check timed out".to_owned()),
        Err(RecvTimeoutError::Disconnected) => Err("progress check worker stopped".to_owned()),
    }
}

/// Clips one trace preview without splitting UTF-8.
pub fn clip_preview(text: &str, limit: usize) -> String {
    let normalized = text.replace(['\r', '\n'], " ");
    let trimmed = normalized.trim();
    if trimmed.chars().count() <= limit {
        return trimmed.to_owned();
    }
    trimmed
        .chars()
        .take(limit.saturating_sub(1))
        .collect::<String>()
        + "\u{2026}"
}

/// Stable label for a decision in trace rows.
pub fn trace_decision(decision: &StepLimitDecision) -> &'static str {
    decision_label(decision)
}

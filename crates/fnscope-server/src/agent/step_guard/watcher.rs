//! Server-side `StepLimitGuard`: LLM progress check plus cancel-aware pause.
//!
//! One job: decide Continue/AskUser/Stop for a soft boundary, trace the result,
//! and provide the Continue route with a single armed wait slot when the user
//! must confirm. The pure policy in `fnscope-agent` owns every veto and cap.

use fnscope_agent::controller::step_guard::{
    deterministic_veto, enforce_decision, parse_classifier_reply, StepLimitDecision,
    StepLimitGuard, StepLimitReport,
};
use fnscope_agent::CancelToken;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::classifier::{classify, clip_preview, trace_decision};
use super::registry::{StepLimitRegistry, WaitKey, WaitOutcome, WaitSlot};
use crate::agent::trace::Tracer;
use crate::assistant::AssistantBackend;

/// Default timeout for one classifier call.
pub const DEFAULT_CLASSIFIER_TIMEOUT: Duration = Duration::from_secs(20);
/// Default time a paused turn waits for the user's Continue click.
pub const DEFAULT_WAIT_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// Watcher bound to one built-in assistant turn.
pub struct StepLimitWatcher {
    backend: Arc<dyn AssistantBackend>,
    tracer: Option<Arc<Tracer>>,
    registry: Arc<StepLimitRegistry>,
    project_key: String,
    session_id: String,
    scope_id: String,
    turn_id: Option<String>,
    classifier_timeout: Duration,
    wait_timeout: Duration,
    armed: Option<(String, Arc<WaitSlot>)>,
}

impl StepLimitWatcher {
    /// Builds a watcher for one turn; caller supplies the shared registry.
    pub fn new(
        backend: Arc<dyn AssistantBackend>,
        tracer: Option<Arc<Tracer>>,
        project_key: impl Into<String>,
        session_id: impl Into<String>,
        scope_id: impl Into<String>,
        turn_id: Option<String>,
    ) -> Self {
        Self {
            backend,
            tracer,
            registry: StepLimitRegistry::global(),
            project_key: project_key.into(),
            session_id: session_id.into(),
            scope_id: scope_id.into(),
            turn_id,
            classifier_timeout: DEFAULT_CLASSIFIER_TIMEOUT,
            wait_timeout: DEFAULT_WAIT_TIMEOUT,
            armed: None,
        }
    }

    /// Replaces the global registry (tests use an isolated instance).
    pub fn with_registry(mut self, registry: Arc<StepLimitRegistry>) -> Self {
        self.registry = registry;
        self
    }

    /// Overrides classifier and user-wait timeouts (tests use tiny values).
    pub fn with_timeouts(mut self, classifier: Duration, wait: Duration) -> Self {
        self.classifier_timeout = classifier;
        self.wait_timeout = wait;
        self
    }

    /// Arms a wait slot for the current turn identity.
    fn ensure_armed(&mut self, scope_id: &str, turn_id: Option<&str>) {
        if self.armed.is_some() {
            return;
        }
        let key = WaitKey {
            project_key: self.project_key.clone(),
            session_id: self.session_id.clone(),
            scope_id: scope_id.to_owned(),
            turn_id: turn_id.map(str::to_owned).or_else(|| self.turn_id.clone()),
        };
        let map_key = key.map_key();
        let slot = self.registry.arm(&key);
        self.armed = Some((map_key, slot));
    }

    /// Arms or disarms according to the decision just made.
    fn realign_wait(&mut self, decision: &StepLimitDecision) {
        match decision {
            StepLimitDecision::AskUser { .. } => {
                let scope = self.scope_id.clone();
                let turn = self.turn_id.clone();
                self.ensure_armed(&scope, turn.as_deref());
            }
            StepLimitDecision::Continue { .. } | StepLimitDecision::Stop { .. } => {
                if let Some((key, slot)) = self.armed.take() {
                    self.registry.disarm(&key, &slot);
                }
            }
        }
    }

    /// Records one trace row; tracing must never fail a turn.
    fn trace_judge(
        &self,
        report: &StepLimitReport,
        decision: &StepLimitDecision,
        trigger: &str,
        raw: Option<&str>,
        duration_ms: u64,
    ) {
        let Some(tracer) = self.tracer.as_ref() else {
            return;
        };
        let reason = fnscope_agent::controller::step_guard::decision_reason(decision);
        tracer.record(
            "step_limit.judge",
            format!(
                "decision={} trigger={} step={} reason={} duration_ms={duration_ms}",
                trace_decision(decision),
                trigger,
                report.step,
                clip_preview(reason, 160)
            ),
            Some(serde_json::json!({
                "decision": trace_decision(decision),
                "trigger": trigger,
                "step": report.step,
                "softLimit": report.soft_limit,
                "hardLimit": report.hard_step_cap,
                "autoContinues": report.auto_continues_used,
                "autoCap": report.auto_continue_cap,
                "reason": reason,
                "classifierRaw": raw.map(|text| clip_preview(text, 240)),
                "durationMs": duration_ms,
            })),
        );
    }
}

impl StepLimitGuard for StepLimitWatcher {
    fn judge(&mut self, report: &StepLimitReport) -> StepLimitDecision {
        let started = Instant::now();
        // Deterministic guardrails always win and skip the classifier.
        if let Some(veto) = deterministic_veto(report) {
            let decision = enforce_decision(report, veto);
            self.trace_judge(report, &decision, "guardrail", None, 0);
            self.realign_wait(&decision);
            return decision;
        }
        let (decision, trigger, raw) =
            match classify(&self.backend, report, self.classifier_timeout) {
                Ok(text) => {
                    let parsed = enforce_decision(report, parse_classifier_reply(&text));
                    (parsed, "classifier", Some(text))
                }
                Err(error) => {
                    let decision = enforce_decision(
                        report,
                        StepLimitDecision::AskUser {
                            reason: format!(
                                "The progress check failed ({error}); confirm whether to continue."
                            ),
                        },
                    );
                    (decision, "classifier_error", None)
                }
            };
        let duration_ms = started.elapsed().as_millis() as u64;
        self.trace_judge(report, &decision, trigger, raw.as_deref(), duration_ms);
        self.realign_wait(&decision);
        decision
    }

    fn wait_for_user(
        &mut self,
        scope_id: &str,
        turn_id: Option<&str>,
        cancel: &CancelToken,
    ) -> bool {
        self.ensure_armed(scope_id, turn_id);
        let Some((key, slot)) = self.armed.take() else {
            return false;
        };
        let started = Instant::now();
        let outcome = slot.wait(cancel, self.wait_timeout);
        self.registry.disarm(&key, &slot);
        if let Some(tracer) = self.tracer.as_ref() {
            let label = match outcome {
                WaitOutcome::Continued => "continued",
                WaitOutcome::Cancelled => "cancelled",
                WaitOutcome::TimedOut => "timeout",
                WaitOutcome::Closed => "closed",
            };
            tracer.record(
                "step_limit.wait",
                format!(
                    "outcome={label} waited_ms={}",
                    started.elapsed().as_millis()
                ),
                Some(serde_json::json!({
                    "outcome": label,
                    "waitedMs": started.elapsed().as_millis() as u64,
                    "scopeId": scope_id,
                    "turnId": turn_id,
                })),
            );
        }
        matches!(outcome, WaitOutcome::Continued)
    }
}

impl Drop for StepLimitWatcher {
    fn drop(&mut self) {
        if let Some((key, slot)) = self.armed.take() {
            self.registry.disarm(&key, &slot);
        }
    }
}

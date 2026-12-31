//! Controller integration tests for the step-limit watcher boundary.

use super::*;
use crate::diagnostics::NoDiagnostics;
use crate::tools::ToolSpec;
use crate::AllowAll;
use serde_json::json;
use std::collections::VecDeque;

struct Scripted {
    replies: VecDeque<ModelReply>,
    calls: usize,
}

impl Scripted {
    fn new(replies: Vec<ModelReply>) -> Self {
        Self {
            replies: replies.into(),
            calls: 0,
        }
    }
}

impl AgentModel for Scripted {
    fn complete(
        &mut self,
        _transcript: &[TranscriptMessage],
        _capabilities: &[ToolSpec],
        _advertised: &[ToolSpec],
    ) -> Result<ModelReply, String> {
        self.calls += 1;
        self.replies
            .pop_front()
            .ok_or_else(|| "no scripted reply".to_owned())
    }
}

struct AlwaysTool {
    calls: usize,
    stop_at_final: bool,
}

impl AgentModel for AlwaysTool {
    fn complete(
        &mut self,
        _transcript: &[TranscriptMessage],
        _capabilities: &[ToolSpec],
        _advertised: &[ToolSpec],
    ) -> Result<ModelReply, String> {
        self.calls += 1;
        if self.stop_at_final && self.calls > 192 {
            return Ok(ModelReply::Final("Done.".to_owned()));
        }
        Ok(ModelReply::ToolCalls {
            text: String::new(),
            calls: vec![ToolCall {
                id: format!("call-{}", self.calls),
                name: "todo_write".to_owned(),
                args: json!({ "tasks": [{ "id": format!("t{}", self.calls), "title": "Work", "status": "pending" }] }),
            }],
        })
    }
}

#[derive(Default)]
struct Recorder {
    events: Vec<AgentEvent>,
}

impl EventSink for Recorder {
    fn emit(&mut self, event: AgentEvent) {
        self.events.push(event);
    }
}

struct ScriptedGuard {
    decisions: VecDeque<StepLimitDecision>,
    wait_result: bool,
    judged: usize,
    waited: usize,
    cancel_on_wait: Option<CancelToken>,
}

impl ScriptedGuard {
    fn new(decisions: Vec<StepLimitDecision>, wait_result: bool) -> Self {
        Self {
            decisions: decisions.into(),
            wait_result,
            judged: 0,
            waited: 0,
            cancel_on_wait: None,
        }
    }
}

impl StepLimitGuard for ScriptedGuard {
    fn judge(&mut self, _report: &StepLimitReport) -> StepLimitDecision {
        self.judged += 1;
        self.decisions
            .pop_front()
            .unwrap_or(StepLimitDecision::Continue {
                reason: "scripted".to_owned(),
            })
    }

    fn wait_for_user(
        &mut self,
        _scope_id: &str,
        _turn_id: Option<&str>,
        cancel: &CancelToken,
    ) -> bool {
        self.waited += 1;
        if let Some(token) = self.cancel_on_wait.take() {
            token.cancel();
            return false;
        }
        if cancel.is_cancelled() {
            return false;
        }
        self.wait_result
    }
}

fn tool_reply() -> ModelReply {
    ModelReply::ToolCalls {
        text: String::new(),
        calls: vec![ToolCall {
            id: "call-1".to_owned(),
            name: "todo_write".to_owned(),
            args: json!({ "tasks": [{ "id": "t1", "title": "Work", "status": "completed" }] }),
        }],
    }
}

fn config(max_steps: usize) -> ControllerConfig {
    ControllerConfig {
        max_steps,
        ..ControllerConfig::default()
    }
}

fn run_guard<M: AgentModel>(
    model: &mut M,
    guard: &mut dyn StepLimitGuard,
    config: &ControllerConfig,
) -> (ControllerOutcome, Recorder) {
    let mut sink = Recorder::default();
    let outcome = run_with_guard(
        "s1",
        1,
        "build",
        "Do work",
        model,
        &ToolRegistry::new(),
        &mut AllowAll,
        &mut sink,
        &mut NoDiagnostics,
        config,
        Some(guard),
    );
    (outcome, sink)
}

#[test]
fn auto_continue_extends_the_same_turn_past_the_soft_chunk() {
    let mut model = Scripted::new(vec![tool_reply(), ModelReply::Final("Done.".to_owned())]);
    let mut guard = ScriptedGuard::new(
        vec![StepLimitDecision::Continue {
            reason: "still making progress".to_owned(),
        }],
        false,
    );
    let (outcome, sink) = run_guard(&mut model, &mut guard, &config(1));
    assert_eq!(outcome.reason, SealingReason::Final);
    assert_eq!(outcome.answer, "Done.");
    assert_eq!(outcome.steps, 2);
    assert_eq!(guard.judged, 1);
    assert_eq!(guard.waited, 0);
    assert!(sink
        .events
        .iter()
        .any(|event| matches!(event, AgentEvent::StepLimitReached { step: 1, .. })));
    assert!(sink.events.iter().any(|event| matches!(
        event,
        AgentEvent::StepLimitContinued {
            automatic: true,
            decision,
            ..
        } if decision == "auto"
    )));
}

#[test]
fn ask_user_waits_and_resumes_the_same_transcript_on_continue() {
    let mut model = Scripted::new(vec![tool_reply(), ModelReply::Final("Done.".to_owned())]);
    let mut guard = ScriptedGuard::new(
        vec![StepLimitDecision::AskUser {
            reason: "confirm".to_owned(),
        }],
        true,
    );
    let (outcome, sink) = run_guard(&mut model, &mut guard, &config(1));
    assert_eq!(outcome.reason, SealingReason::Final);
    assert_eq!(outcome.answer, "Done.");
    assert_eq!(guard.waited, 1);
    assert!(sink.events.iter().any(|event| matches!(
        event,
        AgentEvent::StepLimitPaused {
            decision,
            scope_id,
            ..
        } if decision == "ask_user" && scope_id == "s1"
    )));
    assert!(sink.events.iter().any(|event| matches!(
        event,
        AgentEvent::StepLimitContinued {
            automatic: false,
            decision,
            ..
        } if decision == "user"
    )));
}

#[test]
fn ask_user_timeout_seals_step_limit_with_last_text() {
    let mut model = Scripted::new(vec![tool_reply()]);
    let mut guard = ScriptedGuard::new(
        vec![StepLimitDecision::AskUser {
            reason: "confirm".to_owned(),
        }],
        false,
    );
    let (outcome, sink) = run_guard(&mut model, &mut guard, &config(1));
    assert_eq!(outcome.reason, SealingReason::StepLimit);
    assert_eq!(outcome.steps, 1);
    assert!(sink.events.iter().any(
        |event| matches!(event, AgentEvent::ScopeSealed { reason } if reason == "step_limit")
    ));
}

#[test]
fn stop_decision_seals_step_limit_without_waiting() {
    let mut model = Scripted::new(vec![tool_reply()]);
    let mut guard = ScriptedGuard::new(
        vec![StepLimitDecision::Stop {
            reason: "hard cap".to_owned(),
        }],
        true,
    );
    let (outcome, sink) = run_guard(&mut model, &mut guard, &config(1));
    assert_eq!(outcome.reason, SealingReason::StepLimit);
    assert_eq!(guard.waited, 0);
    assert!(sink.events.iter().any(|event| matches!(
        event,
        AgentEvent::StepLimitPaused { decision, .. } if decision == "stop"
    )));
}

#[test]
fn cancel_while_waiting_seals_cancelled_not_step_limit() {
    let mut model = Scripted::new(vec![tool_reply()]);
    let config = config(1);
    let mut guard = ScriptedGuard::new(
        vec![StepLimitDecision::AskUser {
            reason: "confirm".to_owned(),
        }],
        true,
    );
    guard.cancel_on_wait = Some(config.cancel.clone());
    let (outcome, _sink) = run_guard(&mut model, &mut guard, &config);
    assert_eq!(outcome.reason, SealingReason::Cancelled);
}

#[test]
fn guard_cannot_override_the_hard_step_cap() {
    let mut model = AlwaysTool {
        calls: 0,
        stop_at_final: false,
    };
    let mut guard = ScriptedGuard::new(Vec::new(), true);
    let (outcome, _sink) = run_guard(&mut model, &mut guard, &config(192));
    assert_eq!(outcome.reason, SealingReason::StepLimit);
    assert_eq!(outcome.steps, 192);
    assert_eq!(model.calls, 192);
    assert_eq!(guard.judged, 1);
}

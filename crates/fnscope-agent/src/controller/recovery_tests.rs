//! Tests for empty-reply recovery, engine error seals and intent nudges.

use super::*;
use crate::diagnostics::NoDiagnostics;
use crate::permission::AllowAll;
use crate::tools::{Tool, ToolResult, ToolSpec};
use serde_json::json;
use std::collections::VecDeque;

struct ReadFile;

impl Tool for ReadFile {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object("read_file", "Read a file", &[("path", "string", true)])
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let path = call
            .args
            .get("path")
            .and_then(|value| value.as_str())
            .unwrap_or("");
        ToolResult::done(format!("read {path} (3 lines)"), json!({ "path": path }))
    }
}

struct Scripted {
    replies: VecDeque<ModelReply>,
    transcripts: Vec<Vec<TranscriptMessage>>,
}

impl Scripted {
    fn new(replies: Vec<ModelReply>) -> Self {
        Self {
            replies: replies.into(),
            transcripts: Vec::new(),
        }
    }
}

impl AgentModel for Scripted {
    fn complete(
        &mut self,
        transcript: &[TranscriptMessage],
        _capabilities: &[ToolSpec],
        _advertised: &[ToolSpec],
    ) -> Result<ModelReply, String> {
        self.transcripts.push(transcript.to_vec());
        self.replies
            .pop_front()
            .ok_or_else(|| "no scripted reply".to_owned())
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

fn registry() -> ToolRegistry {
    let mut registry = ToolRegistry::new();
    registry.register(Box::new(ReadFile));
    registry
}

fn read_call() -> ToolCall {
    ToolCall {
        id: "call-1".to_owned(),
        name: "read_file".to_owned(),
        args: json!({ "path": "src/state.ts" }),
    }
}

fn run_scripted(model: &mut Scripted) -> (ControllerOutcome, Recorder) {
    let mut sink = Recorder::default();
    let outcome = run(
        "s1",
        1,
        "build",
        "Do the work",
        model,
        &registry(),
        &mut AllowAll,
        &mut sink,
        &mut NoDiagnostics,
        &ControllerConfig::default(),
    );
    (outcome, sink)
}

#[test]
fn empty_final_exhaustion_seals_an_engine_error_without_reusing_last_tool_prose() {
    let last_tool_prose = "I'll re-establish the workspace state and retry the mutation.";
    let mut model = Scripted::new(vec![
        ModelReply::ToolCalls {
            text: last_tool_prose.to_owned(),
            calls: vec![read_call()],
        },
        ModelReply::Final(String::new()),
        ModelReply::Final("   ".to_owned()),
        ModelReply::Final(String::new()),
        ModelReply::Final(String::new()),
    ]);
    let (outcome, sink) = run_scripted(&mut model);
    assert_eq!(outcome.reason, SealingReason::Error);
    assert_ne!(outcome.answer, last_tool_prose);
    assert!(
        outcome
            .answer
            .contains("The assistant could not produce a final answer after retrying."),
        "{}",
        outcome.answer
    );
    assert!(sink.events.iter().any(|event| matches!(
        event,
        AgentEvent::ActionFailed {
            call_id,
            retryable: false,
            ..
        } if call_id == "engine"
    )));
    assert!(!sink
        .events
        .iter()
        .any(|event| matches!(event, AgentEvent::FinalReply { .. })));
    assert_eq!(model.transcripts.len(), 5);
}

#[test]
fn an_empty_tool_call_reply_is_retried_and_never_becomes_a_final_answer() {
    let mut model = Scripted::new(vec![
        ModelReply::ToolCalls {
            text: "I'll continue.".to_owned(),
            calls: Vec::new(),
        },
        ModelReply::Final("The schema is valid.".to_owned()),
    ]);
    let (outcome, sink) = run_scripted(&mut model);
    assert_eq!(outcome.reason, SealingReason::Final);
    assert_eq!(outcome.answer, "The schema is valid.");
    assert_eq!(model.transcripts.len(), 2);
    assert!(model.transcripts[1].iter().any(
        |message| message.role == "system" && message.content.contains("included no tool call")
    ));
    assert!(!sink.events.iter().any(
        |event| matches!(event, AgentEvent::FinalReply { content } if content == "I'll continue.")
    ));
}

#[test]
fn empty_tool_call_replies_are_bounded_and_seal_an_engine_error() {
    let mut model = Scripted::new(vec![
        ModelReply::ToolCalls {
            text: "I'll continue.".to_owned(),
            calls: Vec::new(),
        },
        ModelReply::ToolCalls {
            text: "I'll continue.".to_owned(),
            calls: Vec::new(),
        },
        ModelReply::ToolCalls {
            text: "I'll continue.".to_owned(),
            calls: Vec::new(),
        },
        ModelReply::ToolCalls {
            text: "I'll continue.".to_owned(),
            calls: Vec::new(),
        },
    ]);
    let (outcome, sink) = run_scripted(&mut model);
    assert_eq!(outcome.reason, SealingReason::Error);
    assert!(outcome.answer.contains("tool-call reply with no calls"));
    assert!(sink.events.iter().any(|event| matches!(
        event,
        AgentEvent::ActionFailed {
            call_id,
            retryable: false,
            ..
        } if call_id == "engine"
    )));
    assert_eq!(model.transcripts.len(), 4);
}

#[test]
fn a_prefixed_promise_gets_one_continuation_nudge_then_seals() {
    let mut model = Scripted::new(vec![
        ModelReply::Final("I'll re-establish state and read the profile again.".to_owned()),
        ModelReply::Final("The profile is restored.".to_owned()),
    ]);
    let (outcome, sink) = run_scripted(&mut model);
    assert_eq!(outcome.reason, SealingReason::Final);
    assert_eq!(outcome.answer, "The profile is restored.");
    assert_eq!(model.transcripts.len(), 2);
    assert!(model.transcripts[1].iter().any(|message| {
        message.role == "system" && message.content.contains("announced an upcoming action")
    }));
    assert!(sink.events.iter().any(|event| matches!(
        event,
        AgentEvent::ThoughtSummary { summary } if summary.contains("without calling a tool")
    )));
    assert!(!sink.events.iter().any(|event| matches!(
        event,
        AgentEvent::FinalReply { content } if content.starts_with("I'll")
    )));
}

#[test]
fn provider_retry_updates_become_transient_live_events() {
    struct RetryingModel;
    impl AgentModel for RetryingModel {
        fn complete(
            &mut self,
            _transcript: &[TranscriptMessage],
            _capabilities: &[ToolSpec],
            _advertised: &[ToolSpec],
        ) -> Result<ModelReply, String> {
            Err("the streaming path must be used".to_owned())
        }

        fn complete_streaming(
            &mut self,
            _transcript: &[TranscriptMessage],
            _capabilities: &[ToolSpec],
            _advertised: &[ToolSpec],
            on_delta: &mut dyn FnMut(&str),
            on_retry: &mut dyn FnMut(crate::events::ProviderRetryUpdate),
        ) -> Result<ModelReply, String> {
            on_delta("thinking");
            on_retry(crate::events::ProviderRetryUpdate::Retrying {
                attempt: 1,
                max_attempts: 8,
                delay_ms: 1_000,
                reason: "HTTP 503".to_owned(),
            });
            on_retry(crate::events::ProviderRetryUpdate::Resolved { retries: 1 });
            Ok(ModelReply::Final("Recovered.".to_owned()))
        }
    }
    #[derive(Default)]
    struct LiveSink {
        persisted: Vec<AgentEvent>,
        live: Vec<AgentEvent>,
    }
    impl EventSink for LiveSink {
        fn emit(&mut self, event: AgentEvent) {
            self.persisted.push(event);
        }
        fn emit_live(&mut self, event: AgentEvent) {
            self.live.push(event);
        }
    }
    let mut sink = LiveSink::default();
    let outcome = run(
        "s1",
        1,
        "build",
        "hi",
        &mut RetryingModel,
        &registry(),
        &mut AllowAll,
        &mut sink,
        &mut NoDiagnostics,
        &ControllerConfig::default(),
    );
    assert_eq!(outcome.reason, SealingReason::Final);
    assert_eq!(outcome.answer, "Recovered.");
    assert_eq!(
        sink.live,
        vec![
            AgentEvent::ThoughtDelta {
                step: 1,
                text: "thinking".to_owned(),
            },
            AgentEvent::ProviderRetrying {
                attempt: 1,
                max_attempts: 8,
                delay_ms: 1_000,
                reason: "HTTP 503".to_owned(),
            },
            AgentEvent::ProviderRetryResolved { retries: 1 },
        ]
    );
    assert!(!sink.persisted.iter().any(|event| matches!(
        event,
        AgentEvent::ProviderRetrying { .. } | AgentEvent::ProviderRetryResolved { .. }
    )));
}

#[test]
fn an_ordinary_final_answer_seals_without_an_intent_nudge() {
    let mut model = Scripted::new(vec![ModelReply::Final(
        "The file has three lines.".to_owned(),
    )]);
    let (outcome, sink) = run_scripted(&mut model);
    assert_eq!(outcome.reason, SealingReason::Final);
    assert_eq!(outcome.answer, "The file has three lines.");
    assert_eq!(model.transcripts.len(), 1);
    assert!(!sink.events.iter().any(|event| matches!(
        event,
        AgentEvent::ThoughtSummary { summary } if summary.contains("without calling a tool")
    )));
}

#[test]
fn announced_intent_nudges_are_bounded() {
    let mut model = Scripted::new(vec![
        ModelReply::Final("Let me fix the failing test.".to_owned()),
        ModelReply::Final("Let me fix the failing test.".to_owned()),
    ]);
    let (outcome, sink) = run_scripted(&mut model);
    assert_eq!(outcome.reason, SealingReason::Final);
    assert_eq!(outcome.answer, "Let me fix the failing test.");
    assert_eq!(model.transcripts.len(), 2, "one nudge adds one step");
    let nudges = sink
        .events
        .iter()
        .filter(|event| {
            matches!(
                event,
                AgentEvent::ThoughtSummary { summary } if summary.contains("without calling a tool")
            )
        })
        .count();
    assert_eq!(nudges, 1);
}

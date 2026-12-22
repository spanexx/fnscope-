//! Controller contracts: transcript, model adapter, sink, config and outcome.

use crate::events::{AgentEvent, TaskItem};
use crate::tool::ToolContent;
use crate::tools::{ToolCall, ToolSpec};
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Cooperative stop flag shared by the server and one controller turn.
///
/// It is checked at step boundaries and before every tool call, so a cancelled
/// turn stops without waiting for another model round trip while an in-flight
/// call is allowed to finish.
#[derive(Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    /// Creates a token that is not cancelled yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Marks the turn cancelled; every clone observes the same flag.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    /// True once `cancel` was called on this turn.
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    /// True when both handles share one flag; used to retire only our own run.
    pub fn same_as(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl fmt::Debug for CancelToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("CancelToken")
            .field(&self.is_cancelled())
            .finish()
    }
}

/// One message passed to the model adapter.
#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptMessage {
    /// `user`, `assistant`, `tool` or `system`.
    pub role: String,
    /// Rendered content.
    pub content: String,
    /// Image/file/text attachments produced by a tool observation.
    pub attachments: Vec<ToolContent>,
    /// Provider call id this tool message answers; native replay pairs on it.
    pub tool_call_id: Option<String>,
    /// Tool name this tool message answers, kept beside the call id.
    pub tool_name: Option<String>,
    /// Calls the assistant requested in this message, replayed natively.
    pub tool_calls: Vec<ToolCall>,
}

impl TranscriptMessage {
    /// Shared shape for messages that carry no native tool metadata.
    fn plain(role: &str, content: String, attachments: Vec<ToolContent>) -> Self {
        Self {
            role: role.to_owned(),
            content,
            attachments,
            tool_call_id: None,
            tool_name: None,
            tool_calls: Vec::new(),
        }
    }

    /// User question or tool observation written as a user-role tool result.
    pub fn user(content: impl Into<String>) -> Self {
        Self::plain("user", content.into(), Vec::new())
    }

    /// Assistant text preceding tool calls.
    pub fn assistant(content: impl Into<String>) -> Self {
        Self::plain("assistant", content.into(), Vec::new())
    }

    /// Assistant prose plus the calls it requested, kept as one native turn.
    ///
    /// Native replay needs the assistant turn before its tool results so a
    /// provider can pair each tool message with the call that produced it.
    pub fn assistant_with_calls(content: impl Into<String>, calls: Vec<ToolCall>) -> Self {
        Self {
            tool_calls: calls,
            ..Self::plain("assistant", content.into(), Vec::new())
        }
    }

    /// Tool observation.
    pub fn tool(content: impl Into<String>) -> Self {
        Self::plain("tool", content.into(), Vec::new())
    }

    /// Tool observation with multimodal attachments for the next model step.
    pub fn tool_with_content(content: impl Into<String>, attachments: Vec<ToolContent>) -> Self {
        Self::plain("tool", content.into(), attachments)
    }

    /// Tool observation answering one specific call, so native replay can pair them.
    pub fn tool_for(call: &ToolCall, content: impl Into<String>) -> Self {
        Self::tool_for_with_content(call, content, Vec::new())
    }

    /// Call-aware tool observation that still carries multimodal attachments.
    pub fn tool_for_with_content(
        call: &ToolCall,
        content: impl Into<String>,
        attachments: Vec<ToolContent>,
    ) -> Self {
        Self {
            tool_call_id: Some(call.id.clone()),
            tool_name: Some(call.name.clone()),
            ..Self::plain("tool", content.into(), attachments)
        }
    }

    /// Dynamic tail message (task list, mode rules) for the next model call.
    pub fn system(content: impl Into<String>) -> Self {
        Self::plain("system", content.into(), Vec::new())
    }
}

/// One model response.
#[derive(Clone, Debug, PartialEq)]
pub enum ModelReply {
    /// The assistant is done; this text is the reply outside the scope.
    Final(String),
    /// The assistant wants tools; `text` is the prose before the calls.
    ToolCalls { text: String, calls: Vec<ToolCall> },
}

/// Model adapter owned by the server.
pub trait AgentModel {
    /// Produces the next reply from the bounded transcript, the full capability
    /// directory and the schemas currently loaded into this turn.
    fn complete(
        &mut self,
        transcript: &[TranscriptMessage],
        capabilities: &[ToolSpec],
        advertised: &[ToolSpec],
    ) -> Result<ModelReply, String>;

    /// Produces the next reply and forwards live reasoning fragments as they arrive.
    fn complete_streaming(
        &mut self,
        transcript: &[TranscriptMessage],
        capabilities: &[ToolSpec],
        advertised: &[ToolSpec],
        _on_delta: &mut dyn FnMut(&str),
    ) -> Result<ModelReply, String> {
        self.complete(transcript, capabilities, advertised)
    }

    /// Tells the adapter which policy is active so it can state the rules.
    fn set_mode(&mut self, _mode: &str) {}

    /// Provider reasoning for the last completed model call, when it exposes one.
    fn last_reasoning(&self) -> Option<String> {
        None
    }
}

/// Event sink owned by the server; persistence happens before broadcast.
pub trait EventSink {
    /// Persists and/or broadcasts one event.
    fn emit(&mut self, event: AgentEvent);

    /// Broadcasts a transient live-only event without persisting it.
    ///
    /// Streaming thinking fragments use this path so the UI can render word by
    /// word while the durable log keeps only the completed `ThoughtCompleted`.
    fn emit_live(&mut self, event: AgentEvent) {
        self.emit(event);
    }
}

/// Runs deferred workspace work at safe points during a controller turn.
///
/// A tool marks its on-disk mutation on a shared implementation while it runs;
/// the controller flushes once per tool batch, before a read that follows a
/// mutation, and when a cancel interrupts a dirty batch. Keeping this a trait
/// lets the pure controller stay workspace-agnostic, and an absent gate keeps
/// turns without a workspace (unit fixtures, external harnesses) unchanged.
pub trait WorkspaceFlush: fmt::Debug + Send + Sync {
    /// Runs at most one pending scan; a no-op when nothing is dirty.
    fn flush(&self, source: &str);

    /// True while a deferred mutation still needs a scan.
    fn is_dirty(&self) -> bool;
}

/// Controller limits.
#[derive(Clone, Debug)]
pub struct ControllerConfig {
    /// Maximum model steps.
    pub max_steps: usize,
    /// Identical `(tool, args, result)` repeats that inject a synthetic failure.
    pub repeat_threshold: usize,
    /// A,B,A,B repeats that inject a synthetic failure.
    pub alternating_threshold: usize,
    /// Longest argument preview in an `ActionProposed` event.
    pub args_preview_chars: usize,
    /// Stop flag for this turn; checked between steps and before each call.
    pub cancel: CancelToken,
    /// Task list carried from the session's latest `TasksUpdated` event.
    pub initial_tasks: Vec<TaskItem>,
    /// Optional gate that runs deferred workspace scans between tool batches.
    pub workspace_flush: Option<Arc<dyn WorkspaceFlush>>,
}

impl Default for ControllerConfig {
    fn default() -> Self {
        Self {
            max_steps: 24,
            repeat_threshold: 3,
            alternating_threshold: 4,
            args_preview_chars: 600,
            cancel: CancelToken::new(),
            initial_tasks: Vec::new(),
            workspace_flush: None,
        }
    }
}

/// Why the scope stopped changing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SealingReason {
    Final,
    Cancelled,
    StepLimit,
    Error,
    PermissionDenied,
}

impl SealingReason {
    /// Store/UI value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Final => "final",
            Self::Cancelled => "cancelled",
            Self::StepLimit => "step_limit",
            Self::Error => "error",
            Self::PermissionDenied => "permission_denied",
        }
    }
}

/// What one controller run produced.
#[derive(Clone, Debug, PartialEq)]
pub struct ControllerOutcome {
    /// Human-readable reply.
    pub answer: String,
    /// Why the scope sealed.
    pub reason: SealingReason,
    /// Steps actually used.
    pub steps: usize,
    /// Transcript including observations.
    pub transcript: Vec<TranscriptMessage>,
}

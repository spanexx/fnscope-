//! Canonical append-only events inside one Execution Scope.
//!
//! Kind names are PascalCase (`ScopeOpened`), matching the persisted `kind`
//! column and the UI projection. Payload fields are camelCase JSON.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// One item in the agent's task manager.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskItem {
    /// Stable id chosen by the model.
    pub id: String,
    /// Short user-facing title.
    pub title: String,
    /// `pending`, `in_progress` or `completed`.
    pub status: String,
    /// Optional plan this task serves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_id: Option<String>,
    /// Optional plan patch this task serves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patch_id: Option<String>,
    /// Optional quoted goal area this task serves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal_ref: Option<String>,
}

impl TaskItem {
    /// Builds an unlinked task row (no plan/patch/goalRef links).
    pub fn new(id: impl Into<String>, title: impl Into<String>, status: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            status: status.into(),
            ..Self::default()
        }
    }
}

/// One retry lifecycle update from a model backend for one logical call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProviderRetryUpdate {
    /// The provider request failed and a retry wait is being scheduled.
    ///
    /// `attempt` is the 1-based retry ordinal (the failed request number), and
    /// `max_attempts` is the total request budget including the first request,
    /// so `attempt` ranges from 1 to `max_attempts - 1`.
    Retrying {
        /// 1-based retry ordinal scheduled by this wait.
        attempt: u32,
        /// Total requests allowed for this logical provider request.
        max_attempts: u32,
        /// Wait before the next request, in milliseconds.
        delay_ms: u64,
        /// Concise sanitized failure reason, e.g. `HTTP 503` or `connection refused`.
        reason: String,
    },
    /// A later request succeeded after one or more earlier retries.
    Resolved {
        /// Number of retry waits that preceded the successful request.
        retries: u32,
    },
}

/// One event the controller emits. The server persists it and then broadcasts it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind")]
pub enum AgentEvent {
    /// A scope opened for the assistant turn `assistant_seq`.
    ScopeOpened {
        #[serde(rename = "scopeId")]
        scope_id: String,
        #[serde(rename = "assistantSeq")]
        assistant_seq: i64,
        mode: String,
        title: String,
    },
    /// One bounded model step started.
    StepStarted {
        step: usize,
        #[serde(rename = "maxSteps")]
        max_steps: usize,
    },
    /// The model is thinking about this step.
    ThoughtStarted { step: usize },
    /// One live reasoning fragment; several arrive before `ThoughtCompleted`.
    ThoughtDelta { step: usize, text: String },
    /// The model finished thinking; the summary is its short label and `fullText`
    /// preserves the complete, unedited reasoning for that step.
    ThoughtCompleted {
        step: usize,
        #[serde(rename = "durationMs")]
        duration_ms: u64,
        summary: String,
        #[serde(rename = "fullText", skip_serializing_if = "Option::is_none")]
        full_text: Option<String>,
    },
    /// The agent task manager changed.
    TasksUpdated { tasks: Vec<TaskItem> },
    /// A short, user-facing plan summary; never raw hidden chain-of-thought.
    ThoughtSummary { summary: String },
    /// Prose the model emitted before continuing with tools, shown in the thread.
    InterimMessage { step: usize, content: String },
    /// The model proposed one tool call.
    ActionProposed {
        #[serde(rename = "callId")]
        call_id: String,
        tool: String,
        #[serde(rename = "argsPreview")]
        args_preview: String,
        /// Full tool arguments for lossless transcripts and session export.
        #[serde(skip_serializing_if = "Option::is_none")]
        args: Option<Value>,
        risk: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    /// A tool needs explicit approval before it can run.
    PermissionAsked {
        #[serde(rename = "callId")]
        call_id: String,
        action: String,
        resources: Vec<String>,
        preview: String,
    },
    /// The user answered a permission request.
    PermissionReplied {
        #[serde(rename = "callId")]
        call_id: String,
        reply: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        feedback: Option<String>,
    },
    /// A tool call began executing.
    ActionStarted {
        #[serde(rename = "callId")]
        call_id: String,
        /// Human-readable status, written server-side from tool and arguments.
        label: String,
    },
    /// A tool call produced a result.
    Observation {
        #[serde(rename = "callId")]
        call_id: String,
        ok: bool,
        summary: String,
        simulated: bool,
        #[serde(rename = "durationMs", skip_serializing_if = "Option::is_none")]
        duration_ms: Option<u64>,
        /// Child scope opened by this call, when it delegated.
        #[serde(rename = "childScopeId", skip_serializing_if = "Option::is_none")]
        child_scope_id: Option<String>,
        /// Full structured result, for the expandable output row.
        #[serde(skip_serializing_if = "Option::is_none")]
        output: Option<String>,
    },
    /// A tool changed the workspace; the UI must refresh its graph and views.
    WorkspaceInvalidated { paths: Vec<String> },
    /// A stack diagnostic command ran.
    Diagnostics {
        command: String,
        ok: bool,
        errors: Vec<String>,
        /// External caller and test files the pre-seal impact check inspected.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        checked: Vec<String>,
    },
    /// A tool call failed before or during execution.
    ActionFailed {
        #[serde(rename = "callId")]
        call_id: String,
        error: String,
        retryable: bool,
    },
    /// The user's active workspace focus moved to one function, draft, schema or file.
    ///
    /// The target kind is `targetKind` because the enum tag already owns `kind`.
    FocusChanged {
        #[serde(rename = "targetKind")]
        target_kind: String,
        id: String,
        name: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        file: Option<String>,
        #[serde(rename = "scopeId")]
        scope_id: String,
    },
    /// A UI command the browser must execute and acknowledge.
    UiCommand {
        #[serde(rename = "commandId")]
        command_id: String,
        action: String,
        params: Value,
    },
    /// The scope can no longer change.
    ScopeSealed { reason: String },
    /// Compaction was requested and is waiting for a safe boundary.
    CompactionQueued { reason: String },
    /// Conversation compaction started summarizing older messages.
    CompactionStarted {
        reason: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        #[serde(rename = "tokensBefore")]
        tokens_before: i64,
        ceiling: i64,
    },
    /// Conversation compaction stored a checkpoint replacing messages up to `throughSeq`.
    CompactionCompleted {
        reason: String,
        summary: String,
        #[serde(rename = "throughSeq")]
        through_seq: i64,
        #[serde(rename = "tokensBefore")]
        tokens_before: i64,
        #[serde(rename = "tokensAfter")]
        tokens_after: i64,
        #[serde(skip_serializing_if = "Option::is_none")]
        model: Option<String>,
    },
    /// Conversation compaction failed; normal answers continue with full history.
    CompactionFailed { reason: String, error: String },
    /// A provider request hit a transient failure and a retry is scheduled; live only.
    ProviderRetrying {
        attempt: u32,
        #[serde(rename = "maxAttempts")]
        max_attempts: u32,
        #[serde(rename = "delayMs")]
        delay_ms: u64,
        reason: String,
    },
    /// A provider request succeeded after one or more retries; live only.
    ProviderRetryResolved { retries: u32 },
    /// The assistant's human-readable reply, outside the scope.
    FinalReply { content: String },
    /// A soft step boundary was reached and the watcher is reviewing progress.
    StepLimitReached {
        step: usize,
        limit: usize,
        #[serde(rename = "softChunk")]
        soft_chunk: usize,
        decision: String,
        reason: String,
        #[serde(rename = "autoContinues")]
        auto_continues: usize,
        #[serde(rename = "autoCap")]
        auto_cap: usize,
        #[serde(rename = "hardLimit")]
        hard_limit: usize,
    },
    /// The watcher extended the current turn by another soft chunk.
    StepLimitContinued {
        step: usize,
        limit: usize,
        #[serde(rename = "softChunk")]
        soft_chunk: usize,
        decision: String,
        reason: String,
        automatic: bool,
        #[serde(rename = "autoContinues")]
        auto_continues: usize,
        #[serde(rename = "autoCap")]
        auto_cap: usize,
        #[serde(rename = "hardLimit")]
        hard_limit: usize,
    },
    /// The turn paused at a step boundary for user confirmation or hard stop.
    StepLimitPaused {
        #[serde(rename = "scopeId")]
        scope_id: String,
        step: usize,
        limit: usize,
        #[serde(rename = "softChunk")]
        soft_chunk: usize,
        decision: String,
        reason: String,
        #[serde(rename = "autoContinues")]
        auto_continues: usize,
        #[serde(rename = "autoCap")]
        auto_cap: usize,
        #[serde(rename = "hardLimit")]
        hard_limit: usize,
    },
}

impl AgentEvent {
    /// Stable kind name used by the store and the UI.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::ScopeOpened { .. } => "ScopeOpened",
            Self::StepStarted { .. } => "StepStarted",
            Self::ThoughtStarted { .. } => "ThoughtStarted",
            Self::ThoughtDelta { .. } => "ThoughtDelta",
            Self::ThoughtCompleted { .. } => "ThoughtCompleted",
            Self::TasksUpdated { .. } => "TasksUpdated",
            Self::ThoughtSummary { .. } => "ThoughtSummary",
            Self::InterimMessage { .. } => "InterimMessage",
            Self::ActionProposed { .. } => "ActionProposed",
            Self::PermissionAsked { .. } => "PermissionAsked",
            Self::PermissionReplied { .. } => "PermissionReplied",
            Self::ActionStarted { .. } => "ActionStarted",
            Self::Observation { .. } => "Observation",
            Self::WorkspaceInvalidated { .. } => "WorkspaceInvalidated",
            Self::Diagnostics { .. } => "Diagnostics",
            Self::ActionFailed { .. } => "ActionFailed",
            Self::FocusChanged { .. } => "FocusChanged",
            Self::UiCommand { .. } => "UiCommand",
            Self::ScopeSealed { .. } => "ScopeSealed",
            Self::CompactionQueued { .. } => "CompactionQueued",
            Self::CompactionStarted { .. } => "CompactionStarted",
            Self::CompactionCompleted { .. } => "CompactionCompleted",
            Self::CompactionFailed { .. } => "CompactionFailed",
            Self::ProviderRetrying { .. } => "ProviderRetrying",
            Self::ProviderRetryResolved { .. } => "ProviderRetryResolved",
            Self::FinalReply { .. } => "FinalReply",
            Self::StepLimitReached { .. } => "StepLimitReached",
            Self::StepLimitContinued { .. } => "StepLimitContinued",
            Self::StepLimitPaused { .. } => "StepLimitPaused",
        }
    }

    /// JSON payload without the `kind` tag, for the `payload_json` column.
    pub fn payload(&self) -> Value {
        let mut value = serde_json::to_value(self).unwrap_or(Value::Null);
        if let Some(object) = value.as_object_mut() {
            object.remove("kind");
        }
        value
    }

    /// Tool call id carried by action/observation events, when any.
    pub fn call_id(&self) -> Option<&str> {
        match self {
            Self::ActionProposed { call_id, .. }
            | Self::PermissionAsked { call_id, .. }
            | Self::PermissionReplied { call_id, .. }
            | Self::ActionStarted { call_id, .. }
            | Self::Observation { call_id, .. }
            | Self::ActionFailed { call_id, .. } => Some(call_id),
            _ => None,
        }
    }
}

/// Compact argument preview stored on an action row.
pub fn args_preview(args: &Value, limit: usize) -> String {
    let mut text = args.to_string();
    if text.chars().count() > limit {
        text = text
            .chars()
            .take(limit.saturating_sub(1))
            .collect::<String>()
            + "…";
    }
    text
}

/// Convenience payload for a text-only event.
pub fn text_payload(value: &str) -> Value {
    json!({ "summary": value })
}

#[cfg(test)]
mod tests;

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
mod tests {
    use super::*;

    #[test]
    fn event_kinds_and_payloads_stay_stable() {
        let event = AgentEvent::Observation {
            call_id: "call-1".to_owned(),
            ok: true,
            summary: "42 lines".to_owned(),
            simulated: false,
            duration_ms: Some(4),
            child_scope_id: Some("s2.1".to_owned()),
            output: Some("{\"lines\":42}".to_owned()),
        };
        assert_eq!(event.kind(), "Observation");
        assert_eq!(event.call_id(), Some("call-1"));
        let payload = event.payload();
        assert_eq!(payload["ok"], true);
        assert_eq!(payload["callId"], "call-1");
        assert_eq!(payload["childScopeId"], "s2.1");
        assert!(payload.get("kind").is_none());

        let opened = AgentEvent::ScopeOpened {
            scope_id: "s2".to_owned(),
            assistant_seq: 2,
            mode: "build".to_owned(),
            title: "Execution Scope".to_owned(),
        };
        assert_eq!(opened.kind(), "ScopeOpened");
        assert_eq!(opened.call_id(), None);
        assert_eq!(opened.payload()["scopeId"], "s2");
    }

    #[test]
    fn compaction_events_serialize_camel_case_payloads() {
        let started = AgentEvent::CompactionStarted {
            reason: "auto".to_owned(),
            model: Some("opencode/model".to_owned()),
            tokens_before: 170_500,
            ceiling: 170_000,
        };
        assert_eq!(started.kind(), "CompactionStarted");
        assert_eq!(started.call_id(), None);
        let payload = started.payload();
        assert_eq!(payload["reason"], "auto");
        assert_eq!(payload["model"], "opencode/model");
        assert_eq!(payload["tokensBefore"], 170_500);
        assert_eq!(payload["ceiling"], 170_000);
        assert!(payload.get("kind").is_none());

        let completed = AgentEvent::CompactionCompleted {
            reason: "manual".to_owned(),
            summary: "## Objective\n- Ship".to_owned(),
            through_seq: 12,
            tokens_before: 90_000,
            tokens_after: 18_000,
            model: None,
        };
        assert_eq!(completed.kind(), "CompactionCompleted");
        let payload = completed.payload();
        assert_eq!(payload["throughSeq"], 12);
        assert_eq!(payload["tokensBefore"], 90_000);
        assert_eq!(payload["tokensAfter"], 18_000);
        assert!(payload.get("model").is_none());

        let failed = AgentEvent::CompactionFailed {
            reason: "auto".to_owned(),
            error: "provider unavailable".to_owned(),
        };
        assert_eq!(failed.kind(), "CompactionFailed");
        assert_eq!(failed.payload()["error"], "provider unavailable");

        let queued = AgentEvent::CompactionQueued {
            reason: "manual".to_owned(),
        };
        assert_eq!(queued.kind(), "CompactionQueued");
        assert_eq!(queued.payload()["reason"], "manual");
    }

    #[test]
    fn provider_retry_events_serialize_camel_case_payloads() {
        let retrying = AgentEvent::ProviderRetrying {
            attempt: 2,
            max_attempts: 8,
            delay_ms: 4_000,
            reason: "HTTP 503".to_owned(),
        };
        assert_eq!(retrying.kind(), "ProviderRetrying");
        assert_eq!(retrying.call_id(), None);
        let payload = retrying.payload();
        assert_eq!(payload["attempt"], 2);
        assert_eq!(payload["maxAttempts"], 8);
        assert_eq!(payload["delayMs"], 4_000);
        assert_eq!(payload["reason"], "HTTP 503");
        assert!(payload.get("kind").is_none());
        let wire = serde_json::to_value(&retrying).expect("wire");
        assert_eq!(wire["kind"], "ProviderRetrying");
        assert_eq!(wire["maxAttempts"], 8);
        assert_eq!(wire["delayMs"], 4_000);

        let resolved = AgentEvent::ProviderRetryResolved { retries: 2 };
        assert_eq!(resolved.kind(), "ProviderRetryResolved");
        assert_eq!(resolved.call_id(), None);
        let payload = resolved.payload();
        assert_eq!(payload["retries"], 2);
        assert!(payload.get("kind").is_none());
    }

    #[test]
    fn previews_are_bounded_without_splitting_utf8() {
        assert_eq!(args_preview(&json!({ "a": 1 }), 30), "{\"a\":1}");
        let long = args_preview(&json!({ "text": "é".repeat(100) }), 10);
        assert_eq!(long.chars().count(), 10);
        assert!(long.ends_with('…'));
    }
}

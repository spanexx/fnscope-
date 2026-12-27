//! Bounded, source-grounded function explanations for the workspace assistant.
//!
//! The model only sees the selected record, its source, its immediate callers
//! and callees, and at most three explicitly requested direct neighbours. It
//! never receives the rest of the project graph.

use std::{
    collections::{HashMap, HashSet},
    env,
    sync::atomic::Ordering,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use fnscope_model::{FnGraph, FnRecord, Parameter, Step};
use serde::{Deserialize, Serialize};

/// Source is always included, but a very large function is trimmed from the middle.
pub const MAX_SOURCE_CHARS: usize = 12_000;
/// Most callers described in one prompt.
pub const MAX_CALLERS: usize = 12;
/// Most distinct callees described in one prompt.
pub const MAX_CALLEES: usize = 12;
/// Most steps described in one prompt.
pub const MAX_STEPS: usize = 40;
/// Most extra neighbour records requested with one question.
pub const MAX_INCLUDED: usize = 3;
/// Most prior chat messages forwarded.
pub const MAX_HISTORY: usize = 12;
/// Longest accepted question.
/// Longest accepted user question; matched by the UI counter and server validation.
pub const MAX_QUESTION_CHARS: usize = 50_000;
/// Largest accepted data-URL image, roughly two megabytes decoded.
pub const MAX_IMAGE_CHARS: usize = 2_800_000;
/// Longest source slice kept for an included neighbour.
const MAX_INCLUDED_SOURCE_CHARS: usize = 6_000;
/// Longest step code kept in the prompt.
const MAX_STEP_CODE_CHARS: usize = 500;

const DEFAULT_BASE_URL: &str = "https://api.openai.com/v1";
const DEFAULT_MODEL: &str = "gpt-4o-mini";

/// One chat turn sent by the browser.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssistantMessage {
    /// `user` or `assistant`.
    pub role: String,
    /// Message text.
    pub content: String,
}

/// Request body of the assistant route.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssistantRequest {
    /// Selected function id; empty asks a scope-level operator question.
    #[serde(default)]
    pub fn_id: String,
    /// The user's question.
    pub question: String,
    /// Prior turns, oldest first.
    #[serde(default)]
    pub history: Vec<AssistantMessage>,
    /// Direct callers/callees the user asked to include this turn.
    #[serde(default)]
    pub include: Vec<String>,
    /// Optional compressed viewport as a `data:image/...;base64,` URL.
    #[serde(default)]
    pub image: Option<String>,
    /// ANSI-stripped terminal tail; used in this turn only and never archived.
    #[serde(default)]
    pub terminal_digest: Option<String>,
    /// Hidden workspace context; appended to the prompt tail and never archived.
    #[serde(default)]
    pub active_context: Option<String>,
    /// Hidden mention/focus line; appended to the prompt tail and never archived.
    #[serde(default)]
    pub focus: Option<String>,
    /// Opt into the server-owned ReAct loop (P1+). Older clients omit it.
    #[serde(default)]
    pub agent_loop: bool,
    /// Agent mode: `plan` or `build` (default).
    #[serde(default)]
    pub mode: String,
    /// Access level: `full` (default) or `limited`.
    #[serde(default)]
    pub access: String,
    /// Archived `#mN` this question replies to, when any.
    #[serde(default)]
    pub reply_to_seq: Option<i64>,
    /// Browser-side excerpt of the replied-to message, used when the archive is absent.
    #[serde(default)]
    pub reply_snippet: Option<String>,
    /// Compact snapshot of the active screen; prompt-only, never archived.
    #[serde(default)]
    pub screen_snapshot: Option<ScreenSnapshot>,
    /// Explicit context targets attached by the composer; prompt-only, never archived.
    #[serde(default)]
    pub context_refs: Vec<fnscope_model::ContextRef>,
    /// Session this prompt targets; read-only sessions are rejected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_session_id: Option<String>,
    /// Author stamp when the turn was not typed by the human, e.g. `watcher:<id>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
}

/// Canvas view ids accepted in a browser screen snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScreenView {
    /// Story view.
    Story,
    /// Map view.
    Map,
    /// Split view.
    Split,
    /// Raw view.
    Raw,
    /// Node view.
    Node,
}

impl ScreenView {
    /// Lowercase wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Story => "story",
            Self::Map => "map",
            Self::Split => "split",
            Self::Raw => "raw",
            Self::Node => "node",
        }
    }
}

/// Palette names accepted in a screen snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScreenTheme {
    /// Light paper palette.
    Paper,
    /// Dark graphite palette.
    Graphite,
}

/// Panel dock modes accepted in a screen snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScreenPanelMode {
    /// Docked in its normal shell slot.
    Docked,
    /// Floating over the canvas.
    Floating,
    /// Detached into its own window.
    Window,
}

/// Active terminal tab accepted in a screen snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScreenTerminalTab {
    /// Structured command cards.
    Cards,
    /// Interactive PTY session.
    Pty,
}

/// Invoke mode accepted in a screen snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScreenInvokeMode {
    /// Simulated invocation.
    Simulate,
    /// Live runtime invocation.
    Live,
}

/// Scope boundary level accepted in a screen snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScreenScopeLevel {
    /// One function/class/file/module/project boundary level.
    Function,
    /// Class boundary.
    Class,
    /// File boundary.
    File,
    /// Module boundary.
    Module,
    /// Whole project boundary.
    Project,
}

impl ScreenScopeLevel {
    /// Lowercase wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Function => "function",
            Self::Class => "class",
            Self::File => "file",
            Self::Module => "module",
            Self::Project => "project",
        }
    }
}

/// One panel entry in a screen snapshot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScreenSnapshotPanel {
    /// Whether the panel is currently visible.
    pub open: bool,
    /// Docked, floating or detached window mode.
    pub mode: ScreenPanelMode,
}

/// Panels block of a screen snapshot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScreenSnapshotPanels {
    /// Assistant panel state.
    pub assistant: ScreenSnapshotPanel,
    /// Terminal panel state.
    pub terminal: ScreenSnapshotPanel,
    /// Inspector drawer state.
    pub inspector: ScreenSnapshotPanel,
    /// Diff panel state.
    pub diff: ScreenSnapshotPanel,
    /// Breadcrumbs state.
    pub breadcrumbs: ScreenSnapshotPanel,
}

/// Selection block of a screen snapshot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScreenSnapshotSelection {
    /// Visible/selected canvas node ids.
    pub node_ids: Vec<String>,
    /// Highlighted canvas edge ids.
    pub edge_ids: Vec<String>,
    /// Selected draft ids.
    #[serde(default)]
    pub draft_selected_ids: Vec<String>,
    /// Selected schema ids.
    #[serde(default)]
    pub schema_selected_ids: Vec<String>,
}

/// Scope boundary block of a screen snapshot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScreenSnapshotScope {
    /// Active boundary level.
    pub level: ScreenScopeLevel,
    /// Optional target kind.
    #[serde(default)]
    pub kind: Option<String>,
    /// Optional target id.
    #[serde(default)]
    pub id: Option<String>,
    /// Optional display name.
    #[serde(default)]
    pub name: Option<String>,
    /// Optional relative file path.
    #[serde(default)]
    pub file: Option<String>,
    /// Optional relative path.
    #[serde(default)]
    pub path: Option<String>,
    /// Internal node count.
    #[serde(default)]
    pub internal_nodes: Option<usize>,
    /// Inbound pin count.
    #[serde(default)]
    pub inbound_pins: Option<usize>,
    /// Outbound pin count.
    #[serde(default)]
    pub outbound_pins: Option<usize>,
}

/// Terminal block of a screen snapshot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScreenSnapshotTerminal {
    /// Whether the terminal panel is open.
    pub open: bool,
    /// Active terminal tab.
    pub tab: ScreenTerminalTab,
    /// Active PTY session id, when any.
    #[serde(default)]
    pub session_id: Option<String>,
}

/// Highlight block of a screen snapshot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScreenSnapshotHighlight {
    /// Highlighted node ids.
    #[serde(default)]
    pub node_ids: Vec<String>,
    /// Highlighted edge ids.
    #[serde(default)]
    pub edge_ids: Vec<String>,
    /// Optional file path.
    #[serde(default)]
    pub file: Option<String>,
    /// Optional line number.
    #[serde(default)]
    pub line: Option<u32>,
    /// Optional reason text.
    #[serde(default)]
    pub reason: Option<String>,
}

/// Typed `ScreenSnapshot` attached to an assistant request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScreenSnapshot {
    /// Canonical canvas view.
    pub view: ScreenView,
    /// Active theme.
    pub theme: ScreenTheme,
    /// True while a schema/draft inspector is open.
    pub inspector_open: bool,
    /// True when the scope has any schema or draft blocks.
    pub has_blueprint: bool,
    /// Active scope boundary.
    pub scope: ScreenSnapshotScope,
    /// Canvas selection summary.
    pub selection: ScreenSnapshotSelection,
    /// Explicit selected draft ids mirrored for operators.
    pub draft_selected_ids: Vec<String>,
    /// Explicit selected schema ids mirrored for operators.
    pub schema_selected_ids: Vec<String>,
    /// Panel open/mode summary.
    pub panels: ScreenSnapshotPanels,
    /// Terminal open/tab/session state.
    pub terminal: ScreenSnapshotTerminal,
    /// Active invoke mode.
    pub invoke_mode: ScreenInvokeMode,
    /// Optional server-routed highlight.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highlight: Option<ScreenSnapshotHighlight>,
    /// Optional visible error banner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Context disclosure returned with every answer, so the UI can show what was sent.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssistantContextSummary {
    /// Selected function id; empty on a scope-level turn.
    pub fn_id: String,
    /// Selected function name, or the project label on a scope-level turn.
    pub name: String,
    /// True when no function was selected.
    pub scope_only: bool,
    /// Whether the selected source was part of the prompt.
    pub source_included: bool,
    /// Whether a large source was trimmed.
    pub source_truncated: bool,
    /// Number of callers included.
    pub callers: usize,
    /// Number of callees included.
    pub callees: usize,
    /// Number of steps included.
    pub steps: usize,
    /// Number of extra neighbour records included.
    pub included: usize,
}

/// Response body of the assistant route.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssistantResponse {
    /// Whether an answer was produced.
    pub ok: bool,
    /// Durable server-owned turn id, when the server assigned one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    /// Answer text when `ok`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
    /// Recoverable error when not `ok`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// What context the server used.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<AssistantContextSummary>,
    /// Archive session id; absent when the server has no store.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// Seq of the persisted user turn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_seq: Option<i64>,
    /// Seq of the persisted assistant turn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assistant_seq: Option<i64>,
    /// streaming | awaiting_confirmation | complete | interrupted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assistant_status: Option<String>,
    /// True when a server-owned tool changed files on disk.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub wrote: bool,
    /// Engine-reported model for this turn, when captured.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Token usage for this turn, when the engine reported it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<AssistantUsage>,
    /// Wall time the engine spent on this turn in milliseconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<i64>,
}

/// Session metadata returned by the archive route.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssistantSessionView {
    /// `as_<hex>` session id.
    pub id: String,
    /// Canonical project root.
    pub scope_id: String,
    /// Creation instant.
    pub created_at: String,
    /// Last write instant.
    pub updated_at: String,
    /// `deterministic` or `llm`.
    pub compaction_mode: String,
    /// Prompt budget in tokens.
    pub token_ceiling: i64,
    /// Clear Working Focus boundary.
    pub focus_seq: i64,
    /// Deterministic index JSON.
    pub culture_notes: String,
}

/// One archived turn as the browser hydrates it.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssistantMessageView {
    /// `am_<hex>` message id.
    pub id: String,
    /// Monotonic seq.
    pub seq: i64,
    /// `m<seq>` reference the UI renders and `@` inserts.
    #[serde(rename = "ref")]
    pub reference: String,
    /// `user` or `assistant`.
    pub role: String,
    /// Prose text.
    pub content: String,
    /// streaming | awaiting_confirmation | complete | interrupted.
    pub status: String,
    /// Parsed action envelopes, present only when one was stored.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actions: Option<serde_json::Value>,
    /// `#mN` this user turn replies to, when any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_to_seq: Option<i64>,
    /// Frozen excerpt of the replied-to message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_snippet: Option<String>,
    /// Engine-reported model for this turn, when captured.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Token usage parsed from the stored JSON, when present.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<AssistantUsage>,
    /// Wall time in milliseconds, when captured.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<i64>,
    /// Non-human author stamp such as `watcher:<id>`, present only when set.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    /// Creation instant.
    pub created_at: String,
}

/// One pending human input in a session's queue/steer inbox.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionPendingView {
    /// Durable inbox id (`inb_<hex>`).
    pub id: String,
    /// Monotonic session inbox order.
    pub seq: i64,
    /// `queue` (wait for idle) or `steer` (next safe boundary).
    pub delivery: String,
    /// Visible user prompt text.
    pub text: String,
    /// Admission instant.
    pub created_at: String,
}

/// Body of the session GET/reset routes.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssistantSessionResponse {
    /// Session metadata.
    pub session: AssistantSessionView,
    /// Every archived turn, oldest first.
    pub messages: Vec<AssistantMessageView>,
    /// Durable human inputs waiting to become turns, oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending: Vec<SessionPendingView>,
}

impl From<&fnscope_store::AssistantSession> for AssistantSessionView {
    fn from(session: &fnscope_store::AssistantSession) -> Self {
        Self {
            id: session.id.clone(),
            scope_id: session.scope_id.clone(),
            created_at: session.created_at.clone(),
            updated_at: session.updated_at.clone(),
            compaction_mode: session.compaction_mode.clone(),
            token_ceiling: session.token_ceiling,
            focus_seq: session.focus_seq,
            culture_notes: session.culture_notes.clone(),
        }
    }
}

impl From<&fnscope_store::AssistantMessage> for AssistantMessageView {
    fn from(message: &fnscope_store::AssistantMessage) -> Self {
        Self {
            id: message.id.clone(),
            seq: message.seq,
            reference: fnscope_store::message_ref(message.seq),
            role: message.role.clone(),
            content: message.content.clone(),
            status: message.status.clone(),
            actions: message
                .actions_json
                .as_deref()
                .and_then(|json| serde_json::from_str(json).ok()),
            reply_to_seq: message.reply_to_seq,
            reply_snippet: message.reply_snippet.clone(),
            model: message.model.clone(),
            usage: message
                .usage_json
                .as_deref()
                .and_then(|json| serde_json::from_str(json).ok()),
            duration_ms: message.duration_ms,
            origin: message.origin.clone(),
            created_at: message.created_at.clone(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AssistantCaller {
    fn_id: Option<String>,
    name: String,
    module: String,
    call_site: String,
    in_scope: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AssistantCallee {
    fn_id: String,
    name: String,
    module: String,
    file_path: String,
    line: usize,
    resolved: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AssistantRelated {
    fn_id: String,
    name: String,
    module: String,
    file_path: String,
    line: usize,
    source: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AssistantContext {
    scope_label: String,
    scope_function_count: usize,
    scope_file_count: usize,
    fn_id: String,
    name: String,
    module: String,
    file_path: String,
    line: usize,
    signature: String,
    description: String,
    purity: String,
    runtime: String,
    parameters: Vec<Parameter>,
    returns: fnscope_model::ReturnShape,
    errors: Vec<fnscope_model::ErrorSpec>,
    steps: Vec<Step>,
    steps_truncated: bool,
    source: String,
    source_truncated: bool,
    callers: Vec<AssistantCaller>,
    callees: Vec<AssistantCallee>,
    related: Vec<AssistantRelated>,
}

/// Builds the bounded context for one selected function.
pub fn build_context(
    graph: &FnGraph,
    scope_label: &str,
    fn_id: &str,
    include: &[String],
) -> Result<(String, AssistantContextSummary), String> {
    let function = graph
        .functions
        .iter()
        .find(|candidate| candidate.id == fn_id)
        .ok_or_else(|| format!("unknown function in this scope: {fn_id}"))?;
    let index: HashMap<&str, &FnRecord> = graph
        .functions
        .iter()
        .map(|candidate| (candidate.id.as_str(), candidate))
        .collect();

    let mut callers = Vec::new();
    for caller in function.called_by.iter().take(MAX_CALLERS) {
        callers.push(AssistantCaller {
            fn_id: caller.fn_id.clone(),
            name: caller.name.clone(),
            module: caller.module.clone(),
            call_site: caller.call_site.clone(),
            in_scope: caller
                .fn_id
                .as_deref()
                .is_some_and(|id| index.contains_key(id)),
        });
    }

    let mut seen_callees = HashSet::new();
    let mut callees = Vec::new();
    for step in &function.steps {
        let Some(callee_id) = step.calls_fn_id.as_deref() else {
            continue;
        };
        if !seen_callees.insert(callee_id.to_owned()) || callees.len() >= MAX_CALLEES {
            continue;
        }
        match index.get(callee_id) {
            Some(callee) => callees.push(AssistantCallee {
                fn_id: callee.id.clone(),
                name: callee.name.clone(),
                module: callee.module.clone(),
                file_path: callee.file_path.clone(),
                line: callee.line,
                resolved: true,
            }),
            None => callees.push(AssistantCallee {
                fn_id: callee_id.to_owned(),
                name: callee_id.to_owned(),
                module: String::new(),
                file_path: String::new(),
                line: 0,
                resolved: false,
            }),
        }
    }

    let callers_len = callers.len();
    let callees_len = callees.len();
    let steps_total = function.steps.len();
    let steps_truncated = steps_total > MAX_STEPS;
    let steps = function
        .steps
        .iter()
        .take(MAX_STEPS)
        .cloned()
        .collect::<Vec<_>>();

    let allowed: HashSet<&str> = callers
        .iter()
        .filter_map(|caller| caller.fn_id.as_deref())
        .chain(callees.iter().map(|callee| callee.fn_id.as_str()))
        .collect();
    let mut related = Vec::new();
    let mut seen_related = HashSet::new();
    for id in include.iter().take(MAX_INCLUDED) {
        if related.len() >= MAX_INCLUDED || !allowed.contains(id.as_str()) {
            continue;
        }
        if !seen_related.insert(id.clone()) {
            continue;
        }
        let Some(record) = index.get(id.as_str()) else {
            continue;
        };
        let (source, _) = trim_source(&record.source_code, MAX_INCLUDED_SOURCE_CHARS);
        related.push(AssistantRelated {
            fn_id: record.id.clone(),
            name: record.name.clone(),
            module: record.module.clone(),
            file_path: record.file_path.clone(),
            line: record.line,
            source,
        });
    }

    let (source, source_truncated) = trim_source(&function.source_code, MAX_SOURCE_CHARS);
    let context = AssistantContext {
        scope_label: scope_label.to_owned(),
        scope_function_count: graph.functions.len(),
        scope_file_count: graph
            .functions
            .iter()
            .map(|candidate| candidate.file_path.as_str())
            .collect::<HashSet<_>>()
            .len(),
        fn_id: function.id.clone(),
        name: function.name.clone(),
        module: function.module.clone(),
        file_path: function.file_path.clone(),
        line: function.line,
        signature: signature(function),
        description: function.description.clone(),
        purity: match function.purity {
            fnscope_model::Purity::Pure => "pure".to_owned(),
            fnscope_model::Purity::SideEffect => "side-effect".to_owned(),
        },
        runtime: function.runtime.clone(),
        parameters: function.parameters.clone(),
        returns: function.returns.clone(),
        errors: function.errors.clone(),
        steps,
        steps_truncated,
        source,
        source_truncated,
        callers,
        callees,
        related,
    };
    let summary = AssistantContextSummary {
        fn_id: context.fn_id.clone(),
        name: context.name.clone(),
        scope_only: false,
        source_included: true,
        source_truncated,
        callers: callers_len,
        callees: callees_len,
        steps: steps_total,
        included: context.related.len(),
    };
    let prompt = render_prompt(&context);
    Ok((prompt, summary))
}

/// Builds the scope-level context used before a function is selected.
///
/// The operator creates the first schema on an empty project, so requiring a
/// function keeps the shared store reachable exactly when it is needed.
pub fn build_scope_context(
    graph: &FnGraph,
    scope_label: &str,
) -> (String, AssistantContextSummary) {
    let file_count = graph
        .functions
        .iter()
        .map(|function| function.file_path.as_str())
        .collect::<HashSet<_>>()
        .len();
    let mut prompt = format!(
        "Scope: {scope_label} ({} functions, {file_count} files)\n\n\
         No function is selected. The user may ask for an operator action.\n",
        graph.functions.len()
    );
    if graph.functions.is_empty() {
        prompt.push_str(
            "The project has no scanned functions yet; schemas and drafts may still be authored.\n",
        );
    } else {
        prompt.push_str("Function index (first 60):\n");
        for function in graph.functions.iter().take(60) {
            prompt.push_str(&format!(
                "- {}() \u{b7} module {} \u{b7} id {}\n",
                function.name, function.module, function.id
            ));
        }
        if graph.functions.len() > 60 {
            prompt.push_str("…more functions omitted\n");
        }
    }
    let summary = AssistantContextSummary {
        fn_id: String::new(),
        name: scope_label.to_owned(),
        scope_only: true,
        source_included: false,
        source_truncated: false,
        callers: 0,
        callees: 0,
        steps: 0,
        included: 0,
    };
    (prompt, summary)
}

/// Resolves the boundary named by a typed screen snapshot.
///
/// The snapshot comes from the browser and is untrusted, so it only shapes
/// prompt wording here: resolution still runs against the server's scanned
/// graph and a miss is simply ignored.
pub fn snapshot_boundary(
    graph: &FnGraph,
    snapshot: &ScreenSnapshot,
) -> Option<fnscope_core::ScopeBoundary> {
    let level = fnscope_core::ScopeLevel::parse(snapshot.scope.level.as_str())?;
    if level == fnscope_core::ScopeLevel::Project {
        return None;
    }
    let target = [
        snapshot.scope.id.as_deref(),
        snapshot.scope.name.as_deref(),
        snapshot.scope.file.as_deref(),
        snapshot.scope.path.as_deref(),
    ]
    .into_iter()
    .flatten()
    .map(str::trim)
    .find(|target| !target.is_empty())?;
    fnscope_core::resolve_boundary(graph, level, target).ok()
}

/// Builds the first system message; it is never user-editable.
pub fn system_prompt() -> &'static str {
    "You are fnscope's local function explainer and workspace operator. Use only the supplied \
     context. Never invent callers, callees, steps, behavior or timings. If the context does not \
     contain an answer, say so plainly. Answer briefly in plain English: lead with the \
     direct answer, then at most three supporting points, under 120 words unless the user \
     asks for more detail. End with one line beginning `Follow-up:` that suggests the next \
     useful question grounded in a real caller, callee or step from the context; never \
     invent a name. Source code is local and may contain sensitive strings; do not repeat \
     secrets unnecessarily. When the user asks for a workspace change, use only the native \
     tools supplied with the request; never emit a fenced or prose action list. A destructive \
     action still waits for the user's confirmation, so do not claim it succeeded until the \
     workspace reports it. For a request to create or start a new fnscope project/scope, call \
     ui.newProject with optional name, path, language, framework, database and notes. It opens \
     the New Project dialog; the user chooses the folder and confirms. Do not scaffold the \
     project through terminal.run unless the user explicitly asks for a shell scaffold. If a \
     viewport image is attached, describe only what is visible in it and use it for layout, \
     clipping or overlap questions. When cross-scope breadcrumbs list external or \
     untrusted-boundary callers, trace at least the highest-risk caller with \
     workspace.traceSymbol and workspace.read_file before judging loopholes, exploitability or \
     dead code. State a grounded verdict only from those traces. Use app.navigate, app.focus, \
     app.openPanel, app.highlight, \
     app.selectNode and app.setInvokeMode to move the user's screen when a visual explanation is \
     clearer, and read the returned ScreenSnapshot before describing what is visible. app.focus \
     accepts a level (`function`, `class`, `file`, `module`, `project`) and a target name, id or \
     path; the active scope breadcrumb shows the same five levels, and the snapshot reports the \
     internal node count plus inbound and outbound pin counts. When showing where a function is \
     exposed, pass the external caller's file and line from the breadcrumb to app.highlight so the \
     highlighted location is the call site. After a file mutation, a pre-seal \
     impact check runs against external callers and tests; if it reports errors, repair those \
     callers before finishing. For a stateful TypeScript or JavaScript class, workspace.invokeFn \
     accepts className, receiverArgs and a calls array of {method,args} rows and runs them live \
     when live:true."
}

/// Renders the selected context as a compact markdown prompt.
fn render_prompt(context: &AssistantContext) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "Scope: {} ({} functions, {} files)\n\n",
        context.scope_label, context.scope_function_count, context.scope_file_count
    ));
    out.push_str(&format!(
        "Selected function: `{}`\n- file: {}:{}\n- module: {}\n- purity: {}\n- runtime: {}\n- description: {}\n\n",
        context.signature,
        context.file_path,
        context.line,
        context.module,
        context.purity,
        context.runtime,
        if context.description.trim().is_empty() {
            "(none)"
        } else {
            context.description.as_str()
        }
    ));
    if context.parameters.is_empty() {
        out.push_str("Inputs: none\n");
    } else {
        out.push_str("Inputs:\n");
        for parameter in &context.parameters {
            out.push_str(&format!(
                "- `{}`: {}{}{}\n",
                parameter.name,
                parameter.type_,
                if parameter.required {
                    " (required)"
                } else {
                    ""
                },
                if parameter.description.trim().is_empty() {
                    String::new()
                } else {
                    format!(" — {}", parameter.description)
                }
            ));
        }
    }
    out.push_str(&format!("Returns: `{}`\n", context.returns.type_));
    if !context.returns.fields.is_empty() {
        for field in &context.returns.fields {
            out.push_str(&format!("- `{}`: {}\n", field.name, field.type_));
        }
    }
    if context.errors.is_empty() {
        out.push_str("Declared errors: none\n");
    } else {
        out.push_str("Declared errors:\n");
        for error in &context.errors {
            out.push_str(&format!(
                "- `{}`{} when {}\n",
                error.code,
                error
                    .status
                    .map(|status| format!(" (HTTP {status})"))
                    .unwrap_or_default(),
                error.when
            ));
        }
    }
    out.push_str("\nSource:\n```\n");
    out.push_str(&context.source);
    out.push_str("\n```\n");
    if context.source_truncated {
        out.push_str("(Source was trimmed in the middle for length.)\n");
    }

    if context.steps.is_empty() {
        out.push_str("\nSteps: none extracted\n");
    } else {
        out.push_str("\nSteps:\n");
        for (index, step) in context.steps.iter().enumerate() {
            out.push_str(&format!(
                "{}. [{}] {} ({})\n",
                index + 1,
                step_kind_label(&step.kind),
                step.title,
                step.id
            ));
            let code = clip(&step.code, MAX_STEP_CODE_CHARS);
            if !code.trim().is_empty() {
                out.push_str(&format!("   code: {}\n", code.replace('\n', " ")));
            }
            if !step.inputs.is_empty() || !step.output.is_empty() {
                out.push_str(&format!(
                    "   {} -> {}\n",
                    step.inputs.join(", "),
                    step.output
                ));
            }
            if !step.detail.trim().is_empty() {
                out.push_str(&format!("   note: {}\n", clip(&step.detail, 300)));
            }
        }
        if context.steps_truncated {
            out.push_str("(More steps exist but were not included.)\n");
        }
    }

    if context.callers.is_empty() {
        out.push_str("\nCallers (colors): none resolved in this scope.\n");
    } else {
        out.push_str("\nCallers (colors):\n");
        for caller in &context.callers {
            out.push_str(&format!(
                "- {} at {}{}{}\n",
                caller.name,
                caller.call_site,
                if caller.module.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", caller.module)
                },
                if caller.in_scope {
                    String::new()
                } else {
                    " [outside scope]".to_owned()
                }
            ));
        }
    }

    if context.callees.is_empty() {
        out.push_str("\nCallees: none resolved.\n");
    } else {
        out.push_str("\nCallees:\n");
        for callee in &context.callees {
            out.push_str(&format!(
                "- {}{}{}\n",
                callee.name,
                if callee.resolved {
                    format!(" at {}:{}", callee.file_path, callee.line)
                } else {
                    " [unresolved]".to_owned()
                },
                if callee.module.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", callee.module)
                }
            ));
        }
    }

    if !context.related.is_empty() {
        out.push_str("\nRequested neighbour records:\n");
        for related in &context.related {
            out.push_str(&format!(
                "\n### {} — {}:{}\n```\n{}\n```\n",
                related.name, related.file_path, related.line, related.source
            ));
        }
    }
    out
}

/// Clips one source/step string to a character budget with a marker.
fn trim_source(source: &str, limit: usize) -> (String, bool) {
    let chars: Vec<char> = source.chars().collect();
    if chars.len() <= limit {
        return (source.to_owned(), false);
    }
    let head: String = chars.iter().take(limit * 2 / 3).collect();
    let tail: String = chars
        .iter()
        .skip(chars.len() - limit / 3)
        .collect::<String>();
    (format!("{head}\n…[source trimmed]…\n{tail}"), true)
}

/// Clips a shorter string without the head/tail marker.
fn clip(value: &str, limit: usize) -> String {
    let mut out: String = value.chars().take(limit).collect();
    if value.chars().count() > limit {
        out.push('…');
    }
    out
}

/// Uses the manifest's lowercase step vocabulary in prompts.
fn step_kind_label(kind: &fnscope_model::StepKind) -> &'static str {
    match kind {
        fnscope_model::StepKind::Call => "call",
        fnscope_model::StepKind::Branch => "branch",
        fnscope_model::StepKind::Transform => "transform",
        fnscope_model::StepKind::Return => "return",
    }
}

/// Builds a readable signature from the manifest fields.
fn signature(function: &FnRecord) -> String {
    let parameters = function
        .parameters
        .iter()
        .map(|parameter| format!("{}: {}", parameter.name, parameter.type_))
        .collect::<Vec<_>>()
        .join(", ");
    if function.returns.type_ == "void" || function.returns.type_.is_empty() {
        format!("{}({})", function.name, parameters)
    } else {
        format!(
            "{}({}) -> {}",
            function.name, parameters, function.returns.type_
        )
    }
}

/// Validates a browser data URL before it reaches the provider.
pub fn validate_image_data_url(image: &str) -> Result<&str, String> {
    if image.len() > MAX_IMAGE_CHARS {
        return Err("image is too large (limit is about 2 MB)".to_owned());
    }
    const PREFIXES: [&str; 3] = [
        "data:image/png;base64,",
        "data:image/jpeg;base64,",
        "data:image/webp;base64,",
    ];
    if !PREFIXES.iter().any(|prefix| image.starts_with(prefix)) {
        return Err("image must be a png, jpeg or webp data URL".to_owned());
    }
    Ok(image)
}

/// Builds the OpenAI-compatible message list. Text-only turns keep the string
/// content shape; an image turn uses the content-part array.
///
/// The caller owns the budget: an archived hot window is already bounded by the
/// session ceiling, so it must not be clipped again to the legacy 12-turn cap.
/// The stateless route trims its browser history before calling this.
pub(crate) fn build_messages(
    system: &str,
    history: &[AssistantMessage],
    prompt: &str,
    image: Option<&str>,
) -> Vec<serde_json::Value> {
    let images: Vec<&str> = image.into_iter().collect();
    build_messages_with_images(system, history, prompt, &images)
}

/// Builds one multimodal message list with every image on the final user turn.
///
/// Tool-captured images are deliberately attached to the user message rather
/// than a `role: "tool"` content array, because several OpenAI-compatible
/// providers reject image blocks inside tool-role messages.
pub(crate) fn build_messages_with_images(
    system: &str,
    history: &[AssistantMessage],
    prompt: &str,
    images: &[&str],
) -> Vec<serde_json::Value> {
    let mut messages = Vec::new();
    messages.push(serde_json::json!({ "role": "system", "content": system }));
    for message in history {
        let role = match message.role.as_str() {
            "assistant" => "assistant",
            _ => "user",
        };
        messages.push(serde_json::json!({
            "role": role,
            "content": message.content,
        }));
    }
    let images: Vec<&str> = images
        .iter()
        .copied()
        .filter(|url| !url.trim().is_empty())
        .collect();
    messages.push(if images.is_empty() {
        serde_json::json!({ "role": "user", "content": prompt })
    } else {
        let mut content = vec![serde_json::json!({ "type": "text", "text": prompt })];
        for url in images {
            content.push(serde_json::json!({
                "type": "image_url",
                "image_url": { "url": url },
            }));
        }
        serde_json::json!({ "role": "user", "content": content })
    });
    messages
}

/// Enough room for a prose answer plus a tool fence; the old 800 truncated plans.
/// Output ceiling for one model call.
///
/// Reasoning tokens count against it on reasoning models, so a small cap can
/// truncate a reply to an empty message (`finish_reason: length`). 32k matches
/// the high tier OpenCode uses for these models; `FNSCOPE_MAX_OUTPUT_TOKENS`
/// lowers it for providers with smaller output limits.
const MAX_ANSWER_TOKENS: u32 = 32_000;

/// Parses an optional output-limit override, falling back to the 32k default.
fn parse_output_limit(raw: Option<&str>) -> u32 {
    raw.and_then(|value| value.trim().parse::<u32>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(MAX_ANSWER_TOKENS)
}

/// Effective output ceiling for this process.
fn max_answer_tokens() -> u32 {
    static LIMIT: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *LIMIT.get_or_init(|| {
        parse_output_limit(std::env::var("FNSCOPE_MAX_OUTPUT_TOKENS").ok().as_deref())
    })
}

/// One native tool call returned by a provider.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeToolCall {
    /// Provider call id.
    pub id: String,
    /// Tool name, e.g. `workspace.read_file`.
    pub name: String,
    /// Parsed JSON arguments.
    pub arguments: serde_json::Value,
}

/// Provider reply: prose plus optional reasoning, and optional tool calls.
#[derive(Clone, Debug, PartialEq)]
pub enum BackendReply {
    /// Plain assistant text.
    Text {
        text: String,
        reasoning: Option<String>,
    },
    /// Prose plus tool calls, grouped from one model response.
    ToolCalls {
        text: String,
        reasoning: Option<String>,
        calls: Vec<NativeToolCall>,
    },
}

/// Exact error a backend without native message replay returns.
///
/// Callers compare against it to fall back to the flattened transcript path
/// without hiding a real provider error.
pub(crate) const NATIVE_MESSAGES_UNSUPPORTED: &str =
    "native messages are unsupported by this backend";
/// Stream stop error used when a turn's cooperative cancel token fires mid-read.
pub(crate) const STREAM_CANCELLED_ERROR: &str = "assistant turn cancelled";

/// One model backend; tests inject a fake.
pub trait AssistantBackend: Send + Sync {
    /// Answers one question with the fixed system prompt, prior turns and an
    /// optional viewport image.
    fn answer(
        &self,
        system: &str,
        history: &[AssistantMessage],
        prompt: &str,
        image: Option<&str>,
    ) -> Result<String, String>;

    /// Model and token usage of the most recent call, when the backend reports it.
    fn last_usage(&self) -> Option<BackendUsage> {
        None
    }

    /// Answers with an advertised native tool list. Older/fake backends fall back
    /// to a plain text answer with no tool calls.
    fn answer_with_tools(
        &self,
        system: &str,
        history: &[AssistantMessage],
        prompt: &str,
        image: Option<&str>,
        _tools: &[serde_json::Value],
    ) -> Result<BackendReply, String> {
        self.answer(system, history, prompt, image)
            .map(|text| BackendReply::Text {
                text,
                reasoning: None,
            })
    }

    /// Answers with optional tool-captured images as extra data URLs.
    ///
    /// The default forwards the newest image through the legacy `image` slot so
    /// existing fakes and providers still receive it on the next model step.
    fn answer_with_tools_with_images(
        &self,
        system: &str,
        history: &[AssistantMessage],
        prompt: &str,
        image: Option<&str>,
        tools: &[serde_json::Value],
        images: &[String],
    ) -> Result<BackendReply, String> {
        let fallback = images.last().map(String::as_str).or(image);
        self.answer_with_tools(system, history, prompt, fallback, tools)
    }

    /// Answers one prepared OpenAI-style message list with native tools.
    ///
    /// The default backend has no native replay; returning the exact
    /// unsupported error lets the caller keep the legacy transcript path.
    fn answer_with_messages_with_tools(
        &self,
        _messages: Vec<serde_json::Value>,
        _tools: &[serde_json::Value],
    ) -> Result<BackendReply, String> {
        Err(NATIVE_MESSAGES_UNSUPPORTED.to_owned())
    }

    /// Streaming variant of [`Self::answer_with_messages_with_tools`].
    fn answer_with_messages_streaming(
        &self,
        _messages: Vec<serde_json::Value>,
        _tools: &[serde_json::Value],
        _on_delta: &mut dyn FnMut(&str),
    ) -> Result<BackendReply, String> {
        Err(NATIVE_MESSAGES_UNSUPPORTED.to_owned())
    }

    /// Streams provider reasoning/content fragments before returning the reply.
    ///
    /// The default backend cannot stream; it still forwards one delta so the UI
    /// always receives a `ThoughtDelta` for a reasoning or prose block.
    fn answer_with_tools_streaming(
        &self,
        system: &str,
        history: &[AssistantMessage],
        prompt: &str,
        image: Option<&str>,
        tools: &[serde_json::Value],
        on_delta: &mut dyn FnMut(&str),
    ) -> Result<BackendReply, String> {
        let reply = self.answer_with_tools(system, history, prompt, image, tools)?;
        let text = match &reply {
            BackendReply::Text { text, reasoning } => reasoning.as_deref().unwrap_or(text),
            BackendReply::ToolCalls {
                text, reasoning, ..
            } => reasoning.as_deref().unwrap_or(text),
        };
        if !text.trim().is_empty() {
            on_delta(text);
        }
        Ok(reply)
    }

    /// Streaming variant of [`Self::answer_with_tools_with_images`].
    fn answer_with_tools_streaming_with_images(
        &self,
        system: &str,
        history: &[AssistantMessage],
        prompt: &str,
        image: Option<&str>,
        tools: &[serde_json::Value],
        images: &[String],
        on_delta: &mut dyn FnMut(&str),
    ) -> Result<BackendReply, String> {
        let fallback = images.last().map(String::as_str).or(image);
        self.answer_with_tools_streaming(system, history, prompt, fallback, tools, on_delta)
    }

    /// Cooperative-cancel streaming variant for the legacy prompt path.
    ///
    /// The default keeps fakes and older backends unchanged; a backend that
    /// blocks before producing output only stops after its call returns.
    fn answer_with_tools_streaming_with_images_cancellable(
        &self,
        system: &str,
        history: &[AssistantMessage],
        prompt: &str,
        image: Option<&str>,
        tools: &[serde_json::Value],
        images: &[String],
        on_delta: &mut dyn FnMut(&str),
        _cancel: &fnscope_agent::CancelToken,
    ) -> Result<BackendReply, String> {
        self.answer_with_tools_streaming_with_images(
            system, history, prompt, image, tools, images, on_delta,
        )
    }

    /// Cooperative-cancel streaming variant for the native message path.
    fn answer_with_messages_streaming_cancellable(
        &self,
        messages: Vec<serde_json::Value>,
        tools: &[serde_json::Value],
        on_delta: &mut dyn FnMut(&str),
        _cancel: &fnscope_agent::CancelToken,
    ) -> Result<BackendReply, String> {
        self.answer_with_messages_streaming(messages, tools, on_delta)
    }
}

/// OpenAI-compatible chat completions backend.
pub struct OpenAiAssistant {
    base_url: String,
    api_key: String,
    model: String,
    /// Saved reasoning/thinking variant (`low`, `high`, `max`); empty is the provider default.
    thinking: String,
    /// Stable per-process id for routing/caching gateways such as OpenCode.
    session_id: String,
    agent: ureq::Agent,
    /// Model and usage of the most recent call; shared because the trait takes &self.
    usage: std::sync::Mutex<Option<BackendUsage>>,
    /// Current output ceiling; lowered when a provider rejects the configured one.
    max_output_tokens: std::sync::atomic::AtomicU32,
    /// True once a provider asked for `max_completion_tokens` instead of `max_tokens`.
    use_max_completion_tokens: std::sync::atomic::AtomicBool,
}

impl OpenAiAssistant {
    /// Reads provider settings from the environment.
    pub fn from_env() -> Option<Self> {
        let base_url = env::var("FNSCOPE_LLM_BASE_URL")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_BASE_URL.to_owned());
        let model = env::var("FNSCOPE_LLM_MODEL")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_MODEL.to_owned());
        let api_key = env::var("FNSCOPE_ASSISTANT_API_KEY")
            .ok()
            .or_else(|| env::var("FNSCOPE_LLM_API_KEY").ok())
            .or_else(|| env::var("OPENAI_API_KEY").ok())
            .filter(|value| !value.trim().is_empty());
        Self::from_provider(&base_url, &model, api_key.as_deref())
    }

    /// Builds a backend from explicit saved settings; a loopback URL may omit the key.
    pub fn from_provider(base_url: &str, model: &str, api_key: Option<&str>) -> Option<Self> {
        let base_url = base_url.trim();
        let base_url = if base_url.is_empty() {
            DEFAULT_BASE_URL
        } else {
            base_url
        };
        let model = model.trim();
        let model = if model.is_empty() {
            DEFAULT_MODEL
        } else {
            model
        };
        let api_key = api_key
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .or_else(|| {
                if crate::ai_settings::is_loopback(base_url) {
                    Some("local".to_owned())
                } else {
                    None
                }
            })?;
        let config = ureq::Agent::config_builder()
            // A reasoning stream can be silent for minutes between bytes, but a
            // dead connection should fail fast: bound connect and each read
            // instead of the whole request.
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_resolve(Some(Duration::from_secs(10)))
            .timeout_per_read(Some(Duration::from_secs(300)))
            .http_status_as_error(false)
            .build();
        Some(Self {
            base_url: base_url.to_owned(),
            api_key,
            model: model.to_owned(),
            thinking: String::new(),
            session_id: new_session_id(),
            agent: ureq::Agent::new_with_config(config),
            usage: std::sync::Mutex::new(None),
            max_output_tokens: std::sync::atomic::AtomicU32::new(max_answer_tokens()),
            use_max_completion_tokens: std::sync::atomic::AtomicBool::new(false),
        })
    }

    /// Sets the saved reasoning/thinking variant sent as `reasoning_effort`.
    ///
    /// A hand-edited settings file can carry a stale or unsafe token, so it is
    /// normalized with the same rule curated model variants use; an invalid
    /// value becomes empty and is never sent to the provider.
    pub fn with_thinking(mut self, thinking: &str) -> Self {
        self.thinking = crate::agent::curated::normalize_thinking(thinking);
        self
    }

    /// Applies the saved reasoning effort to one request body.
    ///
    /// Temperature is never sent: OpenCode's `temperature()` is undefined for
    /// this model and the provider's default sampling is the parity target.
    fn apply_model_options(&self, body: &mut serde_json::Value) {
        if !self.thinking.is_empty() {
            body["reasoning_effort"] = serde_json::json!(self.thinking);
        }
    }

    /// Writes the current output ceiling into the field this provider accepts.
    ///
    /// The field name and value are per-backend state because a provider can
    /// reject one name or one value at runtime; retries must use the adapted
    /// shape instead of the configured default.
    fn apply_output_limit(&self, body: &mut serde_json::Value) {
        let limit = self.max_output_tokens.load(Ordering::Relaxed);
        if self.use_max_completion_tokens.load(Ordering::Relaxed) {
            if let Some(object) = body.as_object_mut() {
                object.remove("max_tokens");
            }
            body["max_completion_tokens"] = serde_json::json!(limit);
        } else {
            body["max_tokens"] = serde_json::json!(limit);
        }
    }

    /// Adapts the output limit after a provider rejects it, returning whether
    /// one retry with the adapted body is worthwhile.
    ///
    /// Only 400/422 are inspected: rate limits and overloads are retried by
    /// `send_chat` and say nothing about the limit field. Adaptation is capped
    /// by the caller, so a provider that keeps rejecting cannot loop forever.
    fn adapt_output_error(&self, status: u16, body: &str) -> bool {
        if !matches!(status, 400 | 422) {
            return false;
        }
        let lower = body.to_ascii_lowercase();
        // Some OpenAI models reject `max_tokens` outright and want the newer name.
        if lower.contains("max_completion_tokens")
            && (lower.contains("not supported")
                || lower.contains("unsupported")
                || lower.contains("unknown parameter")
                || lower.contains("instead"))
        {
            // Already switched once: retrying the same body cannot help.
            return !self.use_max_completion_tokens.swap(true, Ordering::Relaxed);
        }
        let mentions_field = lower.contains("max_tokens")
            || lower.contains("max_output_tokens")
            || lower.contains("max_completion_tokens");
        let mentions_limit = [
            "too large",
            "too_large",
            "invalid",
            "exceed",
            "maximum",
            "limit",
        ]
        .iter()
        .any(|needle| lower.contains(needle));
        if !mentions_field || !mentions_limit {
            return false;
        }
        let current = self.max_output_tokens.load(Ordering::Relaxed);
        let lowered = error_integers(body)
            .into_iter()
            .filter(|value| *value >= 256 && *value < u64::from(current))
            .max()
            .map(|value| value as u32);
        if let Some(lowered) = lowered {
            self.max_output_tokens.store(lowered, Ordering::Relaxed);
            return true;
        }
        if current > 1024 {
            self.max_output_tokens.store(current / 2, Ordering::Relaxed);
            return true;
        }
        false
    }

    /// Builds one non-streaming chat body with model options and output limit.
    fn chat_body(
        &self,
        messages: Vec<serde_json::Value>,
        tools: &[serde_json::Value],
    ) -> serde_json::Value {
        let mut body = serde_json::json!({
            "model": self.model,
            "messages": messages,
        });
        if !tools.is_empty() {
            body["tools"] = serde_json::Value::Array(tools.to_vec());
            body["tool_choice"] = serde_json::json!("auto");
        }
        self.apply_model_options(&mut body);
        self.apply_output_limit(&mut body);
        body
    }

    /// Sends one prepared message list through the non-streaming chat path.
    ///
    /// Both the legacy prompt builder and the native message replay share it,
    /// so parsing, logging and usage recording can never drift apart.
    fn answer_with_messages_body(
        &self,
        messages: Vec<serde_json::Value>,
        tools: &[serde_json::Value],
    ) -> Result<BackendReply, String> {
        let url = format!("{}/chat/completions", self.base_url.trim_end_matches('/'));
        let body = self.chat_body(messages, tools);
        let response = self.post_chat(&url, &body, None)?;
        let text = response
            .into_body()
            .read_to_string()
            .map_err(|error| format!("could not read assistant response: {error}"))?;
        self.record_body_usage(&text);
        let parsed = serde_json::from_str::<serde_json::Value>(&text).ok();
        let finish_reason = parsed
            .as_ref()
            .and_then(finish_reason_of)
            .unwrap_or("")
            .to_owned();
        let observed = parsed.as_ref().and_then(usage_from_body);
        match parse_chat_body(&text) {
            Ok(reply) => {
                log_reply_line(&finish_reason, observed.as_ref(), "ok");
                Ok(reply)
            }
            Err(error) => {
                let outcome = if error.contains("empty answer") {
                    "empty"
                } else {
                    "error"
                };
                log_reply_line(&finish_reason, observed.as_ref(), outcome);
                Err(error)
            }
        }
    }
}

/// Generates one stable id per process for session-aware gateways.
fn new_session_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("fnscope-{:x}-{:x}", std::process::id(), nanos)
}

/// True for the OpenCode gateway, which asks for its session header.
fn is_opencode(base_url: &str) -> bool {
    base_url.to_ascii_lowercase().contains("opencode.ai")
}

/// Keeps the provider's own message instead of hiding it behind an HTTP status.
fn provider_error(status: u16, body: &str) -> String {
    let detail = provider_detail(body);
    if detail.is_empty() {
        format!("provider returned HTTP {status}")
    } else {
        format!("provider returned HTTP {status}: {detail}")
    }
}

/// The provider's own message, or a trimmed body when it is not JSON.
fn provider_detail(body: &str) -> String {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|value| {
            value
                .pointer("/error/message")
                .and_then(|message| message.as_str())
                .or_else(|| value.get("message").and_then(|message| message.as_str()))
                .map(str::to_owned)
        })
        .filter(|detail| !detail.trim().is_empty())
        .unwrap_or_else(|| body.trim().chars().take(400).collect())
}

/// Provider-reported token counts for one model call, in disjoint buckets.
///
/// Every adapter normalizes to this shape so consumers can add the buckets
/// without knowing which provider produced them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssistantUsage {
    /// Uncached prompt tokens (fresh input).
    pub input_tokens: u64,
    /// Completion tokens excluding reasoning.
    pub output_tokens: u64,
    /// Reasoning tokens, a separate bucket.
    pub reasoning_tokens: u64,
    /// Prompt tokens served from the provider cache, a separate bucket.
    pub cached_tokens: u64,
    /// Provider total; the sum of the buckets when the provider omits it.
    pub total_tokens: u64,
}

impl AssistantUsage {
    /// True when the provider reported nothing worth showing.
    pub fn is_empty(&self) -> bool {
        self.input_tokens == 0
            && self.output_tokens == 0
            && self.reasoning_tokens == 0
            && self.cached_tokens == 0
            && self.total_tokens == 0
    }
}

/// Model and token usage observed for one backend call.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BackendUsage {
    /// Engine-reported model identifier for the call.
    pub model: Option<String>,
    /// Token counts for the call.
    pub usage: AssistantUsage,
    /// Provider finish reason (`stop`, `length`, `tool_calls`, …) when reported.
    pub finish_reason: Option<String>,
}

/// Accumulated model and usage for one agent turn across its model steps.
#[derive(Clone, Debug, Default)]
pub struct TurnUsage {
    /// Newest model identifier seen in the turn.
    pub model: Option<String>,
    /// Summed token counts across steps.
    pub usage: AssistantUsage,
}

impl TurnUsage {
    /// Merges one backend call: counters add and the newest model wins.
    pub fn merge(&mut self, next: BackendUsage) {
        if next
            .model
            .as_deref()
            .is_some_and(|model| !model.trim().is_empty())
        {
            self.model = next.model;
        }
        self.usage.input_tokens += next.usage.input_tokens;
        self.usage.output_tokens += next.usage.output_tokens;
        self.usage.reasoning_tokens += next.usage.reasoning_tokens;
        self.usage.cached_tokens += next.usage.cached_tokens;
        self.usage.total_tokens += next.usage.total_tokens;
    }

    /// True when the turn captured no model and no token counts.
    pub fn is_empty(&self) -> bool {
        self.model.is_none() && self.usage.is_empty()
    }
}

impl AssistantBackend for OpenAiAssistant {
    fn answer(
        &self,
        system: &str,
        history: &[AssistantMessage],
        prompt: &str,
        image: Option<&str>,
    ) -> Result<String, String> {
        let messages = build_messages(system, history, prompt, image);
        let url = format!("{}/chat/completions", self.base_url.trim_end_matches('/'));
        let body = self.chat_body(messages, &[]);
        let response = self.post_chat(&url, &body, None)?;
        let text = response
            .into_body()
            .read_to_string()
            .map_err(|error| format!("could not read assistant response: {error}"))?;
        self.record_body_usage(&text);
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
            log_reply_line("", None, "error");
            return Err("assistant returned a non-JSON body".to_owned());
        };
        let finish_reason = finish_reason_of(&value).unwrap_or("").to_owned();
        let observed = usage_from_body(&value);
        let content = value
            .pointer("/choices/0/message/content")
            .and_then(|content| content.as_str())
            .map(str::to_owned)
            .filter(|content| !content.trim().is_empty());
        match content {
            Some(content) => {
                log_reply_line(&finish_reason, observed.as_ref(), "ok");
                Ok(content)
            }
            None => {
                log_reply_line(&finish_reason, observed.as_ref(), "empty");
                Err(empty_answer_error(&finish_reason, observed.as_ref()))
            }
        }
    }

    fn last_usage(&self) -> Option<BackendUsage> {
        self.usage
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn answer_with_tools(
        &self,
        system: &str,
        history: &[AssistantMessage],
        prompt: &str,
        image: Option<&str>,
        tools: &[serde_json::Value],
    ) -> Result<BackendReply, String> {
        self.answer_with_tools_with_images(system, history, prompt, image, tools, &[])
    }

    fn answer_with_tools_with_images(
        &self,
        system: &str,
        history: &[AssistantMessage],
        prompt: &str,
        image: Option<&str>,
        tools: &[serde_json::Value],
        images: &[String],
    ) -> Result<BackendReply, String> {
        let mut all_images: Vec<&str> = image.into_iter().collect();
        all_images.extend(images.iter().map(String::as_str));
        let messages = build_messages_with_images(system, history, prompt, &all_images);
        self.answer_with_messages_body(messages, tools)
    }

    fn answer_with_messages_with_tools(
        &self,
        messages: Vec<serde_json::Value>,
        tools: &[serde_json::Value],
    ) -> Result<BackendReply, String> {
        self.answer_with_messages_body(messages, tools)
    }

    fn answer_with_tools_streaming(
        &self,
        system: &str,
        history: &[AssistantMessage],
        prompt: &str,
        image: Option<&str>,
        tools: &[serde_json::Value],
        on_delta: &mut dyn FnMut(&str),
    ) -> Result<BackendReply, String> {
        self.answer_with_tools_streaming_with_images(
            system,
            history,
            prompt,
            image,
            tools,
            &[],
            on_delta,
        )
    }

    fn answer_with_tools_streaming_with_images(
        &self,
        system: &str,
        history: &[AssistantMessage],
        prompt: &str,
        image: Option<&str>,
        tools: &[serde_json::Value],
        images: &[String],
        on_delta: &mut dyn FnMut(&str),
    ) -> Result<BackendReply, String> {
        let cancel = fnscope_agent::CancelToken::new();
        self.answer_with_tools_streaming_with_images_cancellable(
            system, history, prompt, image, tools, images, on_delta, &cancel,
        )
    }

    fn answer_with_tools_streaming_with_images_cancellable(
        &self,
        system: &str,
        history: &[AssistantMessage],
        prompt: &str,
        image: Option<&str>,
        tools: &[serde_json::Value],
        images: &[String],
        on_delta: &mut dyn FnMut(&str),
        cancel: &fnscope_agent::CancelToken,
    ) -> Result<BackendReply, String> {
        // Count streamed fragments: an empty stream must be retried, not re-sent.
        // Falling back to a second full request after a completed stream doubles
        // cost and latency without visibility.
        let deltas = std::cell::Cell::new(0usize);
        let mut counted = |text: &str| {
            // An empty fragment is not output: counting it would suppress the
            // non-streaming fallback for a stream that showed the user nothing.
            if !text.is_empty() {
                deltas.set(deltas.get() + 1);
            }
            on_delta(text);
        };
        match self.stream_with_tools(
            system,
            history,
            prompt,
            image,
            tools,
            images,
            &mut counted,
            cancel,
        ) {
            Ok(reply) => Ok(reply),
            // A gateway that rejects `stream` still answers normally; the
            // fallback forwards its whole reasoning as one delta. Only when the
            // stream produced nothing at all, and the turn was not cancelled.
            Err(error)
                if !cancel.is_cancelled()
                    && deltas.get() == 0
                    && !error.contains("empty answer") =>
            {
                eprintln!(
                    "assistant stream failed before any output ({error}); retrying without streaming"
                );
                let reply = self
                    .answer_with_tools_with_images(system, history, prompt, image, tools, images)?;
                let text = match &reply {
                    BackendReply::Text { text, reasoning } => reasoning.as_deref().unwrap_or(text),
                    BackendReply::ToolCalls {
                        text, reasoning, ..
                    } => reasoning.as_deref().unwrap_or(text),
                };
                if !text.trim().is_empty() {
                    on_delta(text);
                }
                Ok(reply)
            }
            // Anything else is already visible to the user and must not be
            // re-sent as a second full request.
            Err(error) => Err(error),
        }
    }

    fn answer_with_messages_streaming(
        &self,
        messages: Vec<serde_json::Value>,
        tools: &[serde_json::Value],
        on_delta: &mut dyn FnMut(&str),
    ) -> Result<BackendReply, String> {
        let cancel = fnscope_agent::CancelToken::new();
        self.answer_with_messages_streaming_cancellable(messages, tools, on_delta, &cancel)
    }

    fn answer_with_messages_streaming_cancellable(
        &self,
        messages: Vec<serde_json::Value>,
        tools: &[serde_json::Value],
        on_delta: &mut dyn FnMut(&str),
        cancel: &fnscope_agent::CancelToken,
    ) -> Result<BackendReply, String> {
        // Same guard as the legacy wrapper: only retry a stream that produced
        // no output at all, so a rejected `stream` flag still answers once.
        let deltas = std::cell::Cell::new(0usize);
        let mut counted = |text: &str| {
            if !text.is_empty() {
                deltas.set(deltas.get() + 1);
            }
            on_delta(text);
        };
        match self.stream_with_messages(messages.clone(), tools, &mut counted, cancel) {
            Ok(reply) => Ok(reply),
            Err(error)
                if !cancel.is_cancelled()
                    && deltas.get() == 0
                    && !error.contains("empty answer") =>
            {
                eprintln!(
                    "assistant stream failed before any output ({error}); retrying without streaming"
                );
                let reply = self.answer_with_messages_with_tools(messages, tools)?;
                let text = match &reply {
                    BackendReply::Text { text, reasoning } => reasoning.as_deref().unwrap_or(text),
                    BackendReply::ToolCalls {
                        text, reasoning, ..
                    } => reasoning.as_deref().unwrap_or(text),
                };
                if !text.trim().is_empty() {
                    on_delta(text);
                }
                Ok(reply)
            }
            Err(error) => Err(error),
        }
    }
}

impl OpenAiAssistant {
    /// Posts one chat request, retrying rate limits, overloads and transport errors.
    ///
    /// The request is rebuilt per attempt because it is single-use. With
    /// `http_status_as_error(false)` a non-2xx response comes back `Ok`; only a
    /// retryable status is retried here, and [`Self::post_chat`] adapts the
    /// output limit or preserves the provider's message for the caller.
    fn send_chat(
        &self,
        url: &str,
        body: &serde_json::Value,
        accept: Option<&str>,
    ) -> Result<ureq::http::Response<ureq::Body>, String> {
        let mut attempt = 0u32;
        loop {
            attempt += 1;
            let mut request = self
                .agent
                .post(url)
                .header("Authorization", &format!("Bearer {}", self.api_key))
                .header("Content-Type", "application/json")
                .header("User-Agent", concat!("fnscope/", env!("CARGO_PKG_VERSION")));
            if is_opencode(&self.base_url) {
                request = request.header("x-opencode-session", &self.session_id);
            }
            if let Some(accept) = accept {
                request = request.header("Accept", accept);
            }
            match request.send_json(body) {
                Ok(response)
                    if attempt < PROVIDER_ATTEMPTS
                        && !response.status().is_success()
                        && retryable_status(response.status().as_u16()) =>
                {
                    let status = response.status().as_u16();
                    let delay = retry_delay(attempt - 1, retry_after_secs(&response));
                    // Drain the body so the connection can be reused.
                    let _ = response.into_body().read_to_string();
                    // Retries are logged so the retained server log can count them.
                    eprintln!(
                        "assistant retry: attempt={attempt} status={status} delay_ms={}",
                        delay.as_millis()
                    );
                    std::thread::sleep(delay);
                }
                Ok(response) => return Ok(response),
                Err(error) => {
                    if attempt < PROVIDER_ATTEMPTS {
                        let delay = retry_delay(attempt - 1, None);
                        eprintln!(
                            "assistant retry: attempt={attempt} transport {error} delay_ms={}",
                            delay.as_millis()
                        );
                        std::thread::sleep(delay);
                        continue;
                    }
                    return Err(format!("assistant request failed: {error}"));
                }
            }
        }
    }

    /// Posts one chat request and adapts the output limit when the provider rejects it.
    ///
    /// At most one initial send plus two adapted retries run, so a provider
    /// that keeps rejecting the limit cannot loop forever. `send_chat` already
    /// retried transient failures; a remaining non-2xx is a request-shape error.
    fn post_chat(
        &self,
        url: &str,
        body: &serde_json::Value,
        accept: Option<&str>,
    ) -> Result<ureq::http::Response<ureq::Body>, String> {
        let mut body = body.clone();
        let mut adaptations = 0u32;
        loop {
            let response = match self.send_chat(url, &body, accept) {
                Ok(response) => response,
                Err(error) => {
                    eprintln!("assistant call failed: transport {error}");
                    return Err(error);
                }
            };
            let status = response.status();
            if status.is_success() {
                return Ok(response);
            }
            let status = status.as_u16();
            let text = response.into_body().read_to_string().unwrap_or_default();
            if adaptations < OUTPUT_LIMIT_RETRIES && self.adapt_output_error(status, &text) {
                adaptations += 1;
                self.apply_output_limit(&mut body);
                let field = if self.use_max_completion_tokens.load(Ordering::Relaxed) {
                    "max_completion_tokens"
                } else {
                    "max_tokens"
                };
                eprintln!(
                    "assistant output limit adapted: {field}={}",
                    self.max_output_tokens.load(Ordering::Relaxed)
                );
                continue;
            }
            let detail = provider_detail(&text);
            eprintln!("assistant call failed: status={status} {detail}");
            return Err(provider_error(status, &text));
        }
    }

    /// Replaces the recorded usage from one complete response body.
    fn record_body_usage(&self, body: &str) {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
            return;
        };
        *self
            .usage
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = usage_from_body(&value);
    }

    /// Keeps the newest usage frame seen on a stream.
    fn record_stream_usage(&self, usage: Option<BackendUsage>) {
        *self
            .usage
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = usage;
    }

    /// Posts a streaming completion and parses the SSE frames line by line.
    fn stream_with_tools(
        &self,
        system: &str,
        history: &[AssistantMessage],
        prompt: &str,
        image: Option<&str>,
        tools: &[serde_json::Value],
        images: &[String],
        on_delta: &mut dyn FnMut(&str),
        cancel: &fnscope_agent::CancelToken,
    ) -> Result<BackendReply, String> {
        let mut all_images: Vec<&str> = image.into_iter().collect();
        all_images.extend(images.iter().map(String::as_str));
        let messages = build_messages_with_images(system, history, prompt, &all_images);
        self.stream_with_messages(messages, tools, on_delta, cancel)
    }

    /// Streams one prepared message list through the SSE chat path.
    ///
    /// The legacy prompt builder and the native replay share it so stream
    /// options, usage recording and logging stay identical on both paths.
    fn stream_with_messages(
        &self,
        messages: Vec<serde_json::Value>,
        tools: &[serde_json::Value],
        on_delta: &mut dyn FnMut(&str),
        cancel: &fnscope_agent::CancelToken,
    ) -> Result<BackendReply, String> {
        let url = format!("{}/chat/completions", self.base_url.trim_end_matches('/'));
        let mut body = chat_stream_body(&self.model, messages, tools);
        self.apply_model_options(&mut body);
        self.apply_output_limit(&mut body);
        let response = self.post_chat(&url, &body, Some("text/event-stream"))?;
        let reader = std::io::BufReader::new(response.into_body().into_reader());
        let mut usage = None;
        let reply = read_chat_stream_with_cancel(reader, on_delta, &mut usage, Some(cancel))?;
        // A cancelled stream must not leak its partial usage into the next turn's
        // accounting, because the stop happens before this call can finish.
        if !cancel.is_cancelled() {
            self.record_stream_usage(usage);
        }
        Ok(reply)
    }
}

/// Streaming chat body.
///
/// `stream_options.include_usage` makes OpenAI-shaped providers send one final
/// usage-only frame; without it most streams report no token counts at all.
fn chat_stream_body(
    model: &str,
    messages: Vec<serde_json::Value>,
    tools: &[serde_json::Value],
) -> serde_json::Value {
    // The output limit is applied by `apply_output_limit` so it can adapt per backend.
    let mut body = serde_json::json!({
        "model": model,
        "messages": messages,
        "stream": true,
        "stream_options": { "include_usage": true },
    });
    if !tools.is_empty() {
        body["tools"] = serde_json::Value::Array(tools.to_vec());
        body["tool_choice"] = serde_json::json!("auto");
    }
    body
}

/// Parses a non-streaming chat completion body into the backend reply.
fn parse_chat_body(text: &str) -> Result<BackendReply, String> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|_| "assistant returned a non-JSON body".to_owned())?;
    let message = value
        .pointer("/choices/0/message")
        .ok_or_else(|| "assistant returned no message".to_owned())?;
    let prose = message
        .get("content")
        .and_then(|content| content.as_str())
        .unwrap_or("")
        .to_owned();
    let reasoning = ["reasoning_content", "reasoning", "thinking"]
        .iter()
        .find_map(|key| message.get(*key).and_then(|value| value.as_str()))
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned);
    let mut calls = Vec::new();
    if let Some(raw_calls) = message.get("tool_calls").and_then(|value| value.as_array()) {
        for (index, raw) in raw_calls.iter().enumerate() {
            let name = raw
                .pointer("/function/name")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .trim();
            if name.is_empty() {
                continue;
            }
            let arguments = raw
                .pointer("/function/arguments")
                .and_then(|value| value.as_str())
                .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok())
                .unwrap_or_else(|| serde_json::json!({}));
            let id = raw
                .get("id")
                .and_then(|value| value.as_str())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("call-{}", index + 1));
            calls.push(NativeToolCall {
                id,
                name: name.to_owned(),
                arguments,
            });
        }
    }
    if calls.is_empty() {
        if prose.trim().is_empty() {
            let observed = usage_from_body(&value);
            return Err(empty_answer_error(
                finish_reason_of(&value).unwrap_or(""),
                observed.as_ref(),
            ));
        }
        return Ok(BackendReply::Text {
            text: prose,
            reasoning,
        });
    }
    Ok(BackendReply::ToolCalls {
        text: prose,
        reasoning,
        calls,
    })
}

/// Attempts for one provider request before the failure is returned.
const PROVIDER_ATTEMPTS: u32 = 4;
/// Most retries after a provider rejected the output limit: one initial send
/// plus this many adapted sends, so a stubborn provider cannot loop forever.
const OUTPUT_LIMIT_RETRIES: u32 = 2;
/// First backoff for a retryable provider failure; doubles per attempt.
const PROVIDER_BASE_DELAY_MS: u64 = 750;
/// Longest single backoff, so one turn never stalls for long.
const PROVIDER_MAX_DELAY_MS: u64 = 8_000;

/// True for provider statuses worth retrying: rate limit, overload, timeout.
fn retryable_status(status: u16) -> bool {
    matches!(status, 408 | 409 | 425 | 429 | 500 | 502 | 503 | 504 | 524)
}

/// Backoff for one retry.
///
/// A short provider `Retry-After` wins; otherwise the delay doubles from
/// `PROVIDER_BASE_DELAY_MS` and stops at `PROVIDER_MAX_DELAY_MS`. Delays stay
/// deterministic so tests can assert them.
fn retry_delay(attempt: u32, retry_after_secs: Option<u64>) -> std::time::Duration {
    if let Some(secs) = retry_after_secs {
        return std::time::Duration::from_secs(secs.min(PROVIDER_MAX_DELAY_MS / 1000));
    }
    let doubled = PROVIDER_BASE_DELAY_MS.saturating_mul(1u64 << attempt.min(6));
    std::time::Duration::from_millis(doubled.min(PROVIDER_MAX_DELAY_MS))
}

/// Parses a `Retry-After` header in seconds (HTTP dates are ignored).
fn retry_after_secs(response: &ureq::http::Response<ureq::Body>) -> Option<u64> {
    response
        .headers()
        .get("retry-after")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok())
}

/// Provider finish reason of the first choice, when non-empty.
fn finish_reason_of(value: &serde_json::Value) -> Option<&str> {
    value
        .pointer("/choices/0/finish_reason")
        .and_then(serde_json::Value::as_str)
        .filter(|reason| !reason.is_empty())
}

/// Extracts model, token counts and finish reason from one body or stream frame.
fn usage_from_body(value: &serde_json::Value) -> Option<BackendUsage> {
    let model = value
        .get("model")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    let usage = value
        .get("usage")
        .or_else(|| value.pointer("/choices/0/usage"))
        .map(openai_usage)
        .unwrap_or_default();
    let finish_reason = finish_reason_of(value).map(str::to_owned);
    // A frame carrying only the finish reason still tells the orchestrator why
    // the step ended, so it is worth merging even without token counts.
    if model.is_none() && usage.is_empty() && finish_reason.is_none() {
        return None;
    }
    Some(BackendUsage {
        model,
        usage,
        finish_reason,
    })
}

/// Maps an OpenAI `usage` object to disjoint buckets.
///
/// OpenAI's `prompt_tokens` already includes `cached_tokens`, and
/// `completion_tokens` already includes `reasoning_tokens`; storing them
/// as-is would double count every consumer that adds the buckets. `input`
/// is therefore fresh prompt text and `output` is visible completion text.
fn openai_usage(value: &serde_json::Value) -> AssistantUsage {
    let prompt = value
        .get("prompt_tokens")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    let completion = value
        .get("completion_tokens")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    let reasoning = value
        .pointer("/completion_tokens_details/reasoning_tokens")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    let cached = value
        .pointer("/prompt_tokens_details/cached_tokens")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    let input = prompt.saturating_sub(cached);
    let output = completion.saturating_sub(reasoning);
    let total = value
        .get("total_tokens")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(input + cached + output + reasoning);
    AssistantUsage {
        input_tokens: input,
        output_tokens: output,
        reasoning_tokens: reasoning,
        cached_tokens: cached,
        total_tokens: total,
    }
}

/// Merges one stream frame's usage into the accumulated value.
///
/// Frames are cumulative snapshots, so the merge takes the maximum of the
/// *raw* provider counters (reconstructed as input+cached and output+reasoning)
/// and re-derives the disjoint buckets. Merging the derived buckets directly
/// would let a later frame with more cached tokens inflate their sum above the
/// provider total.
fn merge_frame_usage(accumulated: &mut Option<BackendUsage>, observed: BackendUsage) {
    match accumulated {
        Some(current) => {
            if observed.model.is_some() {
                current.model = observed.model;
            }
            if observed.finish_reason.is_some() {
                current.finish_reason = observed.finish_reason;
            }
            let prompt = (current.usage.input_tokens + current.usage.cached_tokens)
                .max(observed.usage.input_tokens + observed.usage.cached_tokens);
            let completion = (current.usage.output_tokens + current.usage.reasoning_tokens)
                .max(observed.usage.output_tokens + observed.usage.reasoning_tokens);
            let reasoning = current
                .usage
                .reasoning_tokens
                .max(observed.usage.reasoning_tokens);
            let cached = current
                .usage
                .cached_tokens
                .max(observed.usage.cached_tokens);
            let total = current.usage.total_tokens.max(observed.usage.total_tokens);
            current.usage = AssistantUsage {
                input_tokens: prompt.saturating_sub(cached),
                output_tokens: completion.saturating_sub(reasoning),
                reasoning_tokens: reasoning,
                cached_tokens: cached,
                total_tokens: total,
            };
        }
        None => *accumulated = Some(observed),
    }
}

/// Reads OpenAI-style SSE frames, forwarding reasoning and pre-tool prose.
#[cfg(test)]
fn read_chat_stream<R: std::io::BufRead>(
    reader: R,
    on_delta: &mut dyn FnMut(&str),
    usage: &mut Option<BackendUsage>,
) -> Result<BackendReply, String> {
    read_chat_stream_with_cancel(reader, on_delta, usage, None)
}

/// Reads SSE frames and stops before parsing the next frame after a cancel.
fn read_chat_stream_with_cancel<R: std::io::BufRead>(
    reader: R,
    on_delta: &mut dyn FnMut(&str),
    usage: &mut Option<BackendUsage>,
    cancel: Option<&fnscope_agent::CancelToken>,
) -> Result<BackendReply, String> {
    let mut prose = String::new();
    let mut reasoning = String::new();
    let mut calls: std::collections::BTreeMap<usize, (String, String, String)> =
        std::collections::BTreeMap::new();
    let mut saw_data = false;
    let mut finish_reason = String::new();
    let mut raw = String::new();
    for line in reader.lines() {
        if cancel.is_some_and(|token| token.is_cancelled()) {
            log_stream_line(&finish_reason, usage.as_ref(), "cancelled");
            return Err(STREAM_CANCELLED_ERROR.to_owned());
        }
        let line = match line {
            Ok(line) => line,
            Err(error) => {
                log_stream_line(&finish_reason, usage.as_ref(), "stream_read_error");
                return Err(format!("assistant stream read failed: {error}"));
            }
        };
        if raw.len() < 64 * 1024 {
            raw.push_str(&line);
            raw.push('\n');
        }
        let Some(payload) = line.trim_start().strip_prefix("data:") else {
            continue;
        };
        let payload = payload.trim();
        if payload == "[DONE]" {
            break;
        }
        let Ok(frame) = serde_json::from_str::<serde_json::Value>(payload) else {
            continue;
        };
        saw_data = true;
        if let Some(error) = frame
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str)
        {
            log_stream_line(&finish_reason, usage.as_ref(), "stream_error");
            return Err(format!("assistant stream error: {error}"));
        }
        // A usage frame may carry no choices at all, so read it before the delta.
        if let Some(observed) = usage_from_body(&frame) {
            merge_frame_usage(usage, observed);
        }
        if let Some(reason) = frame
            .pointer("/choices/0/finish_reason")
            .and_then(serde_json::Value::as_str)
        {
            if !reason.is_empty() {
                finish_reason = reason.to_owned();
            }
        }
        let Some(delta) = frame.pointer("/choices/0/delta") else {
            continue;
        };
        if let Some(text) = delta.get("content").and_then(serde_json::Value::as_str) {
            // A provider that streams both would duplicate text; reasoning wins.
            if reasoning.is_empty() && calls.is_empty() && !text.is_empty() {
                on_delta(text);
            }
            prose.push_str(text);
        }
        for key in ["reasoning_content", "reasoning", "thinking"] {
            if let Some(text) = delta.get(key).and_then(serde_json::Value::as_str) {
                reasoning.push_str(text);
                // Empty fragments are not output; forwarding them would make
                // the caller count a delta that showed the user nothing.
                if !text.is_empty() {
                    on_delta(text);
                }
            }
        }
        if let Some(items) = delta
            .get("tool_calls")
            .and_then(serde_json::Value::as_array)
        {
            for item in items {
                let index = item
                    .get("index")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(calls.len() as u64) as usize;
                let entry = calls.entry(index).or_default();
                if let Some(id) = item.get("id").and_then(serde_json::Value::as_str) {
                    if !id.is_empty() {
                        entry.0 = id.to_owned();
                    }
                }
                if let Some(name) = item
                    .pointer("/function/name")
                    .and_then(serde_json::Value::as_str)
                {
                    entry.1.push_str(name);
                }
                if let Some(arguments) = item
                    .pointer("/function/arguments")
                    .and_then(serde_json::Value::as_str)
                {
                    entry.2.push_str(arguments);
                }
            }
        }
    }
    if !saw_data {
        // The gateway ignored `stream` and answered with one JSON body; parse
        // it before logging so the line carries its finish reason and usage.
        let parsed = serde_json::from_str::<serde_json::Value>(&raw).ok();
        if let Some(value) = &parsed {
            if let Some(observed) = usage_from_body(value) {
                merge_frame_usage(usage, observed);
            }
        }
        let reason = parsed
            .as_ref()
            .and_then(finish_reason_of)
            .unwrap_or("")
            .to_owned();
        log_stream_line(&reason, usage.as_ref(), "non_stream_json");
        return parse_chat_body(&raw);
    }
    let calls: Vec<NativeToolCall> = calls
        .into_values()
        .enumerate()
        .filter_map(|(index, (id, name, arguments))| {
            let name = name.trim();
            if name.is_empty() {
                return None;
            }
            Some(NativeToolCall {
                id: if id.is_empty() {
                    format!("call-{}", index + 1)
                } else {
                    id
                },
                name: name.to_owned(),
                arguments: serde_json::from_str(&arguments)
                    .unwrap_or_else(|_| serde_json::json!({})),
            })
        })
        .collect();
    let reasoning = (!reasoning.trim().is_empty()).then_some(reasoning);
    if calls.is_empty() && prose.trim().is_empty() {
        // Surface why the provider produced nothing so a truncated reasoning
        // step is diagnosed instead of blindly retried.
        log_stream_line(&finish_reason, usage.as_ref(), "empty");
        return Err(empty_stream_answer_error(&finish_reason, usage.as_ref()));
    }
    // One line per stream so the retained server log shows truncation and
    // reasoning volume even when the reply itself is empty.
    log_stream_line(&finish_reason, usage.as_ref(), "ok");
    if calls.is_empty() {
        return Ok(BackendReply::Text {
            text: prose,
            reasoning,
        });
    }
    Ok(BackendReply::ToolCalls {
        text: prose,
        reasoning,
        calls,
    })
}

/// Completion (visible plus reasoning) and reasoning token counts for a log line.
fn usage_counts(usage: Option<&BackendUsage>) -> (u64, u64) {
    usage
        .map(|observed| {
            (
                observed.usage.output_tokens + observed.usage.reasoning_tokens,
                observed.usage.reasoning_tokens,
            )
        })
        .unwrap_or((0, 0))
}

/// One concise provider-call line shared by the stream and non-stream paths.
fn call_log_line(
    kind: &str,
    finish_reason: &str,
    usage: Option<&BackendUsage>,
    outcome: &str,
) -> String {
    let (completion, reasoning) = usage_counts(usage);
    format!(
        "assistant {kind}: finish_reason={} completion_tokens={completion} \
         reasoning_tokens={reasoning} outcome={outcome}",
        if finish_reason.is_empty() {
            "unknown"
        } else {
            finish_reason
        }
    )
}

/// Logs exactly one line for a stream outcome.
fn log_stream_line(finish_reason: &str, usage: Option<&BackendUsage>, outcome: &str) {
    eprintln!("{}", call_log_line("stream", finish_reason, usage, outcome));
}

/// Logs exactly one line for a non-streaming call outcome.
fn log_reply_line(finish_reason: &str, usage: Option<&BackendUsage>, outcome: &str) {
    eprintln!("{}", call_log_line("reply", finish_reason, usage, outcome));
}

/// Empty-answer diagnostic for a complete (non-stream) response.
fn empty_answer_error(finish_reason: &str, usage: Option<&BackendUsage>) -> String {
    let (completion, reasoning) = usage_counts(usage);
    format!(
        "assistant returned an empty answer (finish_reason: {}; completion_tokens {completion}, \
         reasoning_tokens {reasoning})",
        if finish_reason.is_empty() {
            "unknown"
        } else {
            finish_reason
        }
    )
}

/// Empty-answer diagnostic for a stream, keeping the `stream finish_reason` shape.
fn empty_stream_answer_error(finish_reason: &str, usage: Option<&BackendUsage>) -> String {
    let (completion, reasoning) = usage_counts(usage);
    format!(
        "assistant returned an empty answer (stream finish_reason: {}; completion_tokens \
         {completion}, reasoning_tokens {reasoning})",
        if finish_reason.is_empty() {
            "unknown"
        } else {
            finish_reason
        }
    )
}

/// Every unsigned integer mentioned in a provider error body.
fn error_integers(body: &str) -> Vec<u64> {
    body.split(|ch: char| !ch.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse::<u64>().ok())
        .collect()
}

/// Trims a question and returns a readable error when it is empty.
pub fn normalize_question(question: &str) -> Result<String, String> {
    let trimmed = question.trim();
    if trimmed.is_empty() {
        return Err("question must not be empty".to_owned());
    }
    let length = trimmed.chars().count();
    if length > MAX_QUESTION_CHARS {
        return Err(format!(
            "question is too long ({length} characters; limit {MAX_QUESTION_CHARS})"
        ));
    }
    Ok(trimmed.to_owned())
}

/// Joins the hidden focus and context blocks with the typed question for the prompt tail.
///
/// Only the typed question is archived, so hidden context can never surface in a user
/// bubble or be replayed as a prior turn. `compose_tail_question` is the one place that
/// defines the model-visible order: focus, context, then the question.
pub fn compose_tail_question(
    question: &str,
    focus: Option<&str>,
    active_context: Option<&str>,
) -> String {
    let mut parts: Vec<String> = Vec::with_capacity(3);
    for block in [focus, active_context] {
        if let Some(text) = block.map(str::trim).filter(|text| !text.is_empty()) {
            parts.push(clip(text, MAX_QUESTION_CHARS));
        }
    }
    let typed = question.trim();
    if !typed.is_empty() {
        parts.push(typed.to_owned());
    }
    parts.join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use fnscope_model::{FnGraph, FnRecord, ReturnShape, Step, StepKind};

    fn graph() -> FnGraph {
        let caller = FnRecord {
            id: "caller".to_owned(),
            name: "caller".to_owned(),
            module: "src".to_owned(),
            file_path: "src/caller.ts".to_owned(),
            line: 1,
            ast_hash: format!("sha256:{}", "a".repeat(64)),
            description: "Calls the selected function.".to_owned(),
            source_code: "export function caller() { return target(1); }".to_owned(),
            returns: ReturnShape {
                type_: "number".to_owned(),
                fields: Vec::new(),
            },
            steps: vec![Step {
                input_ids: Vec::new(),
                id: "step-1".to_owned(),
                kind: StepKind::Call,
                calls_fn_id: Some("target".to_owned()),
                title: "Call target".to_owned(),
                code: "target(1)".to_owned(),
                inputs: vec!["1".to_owned()],
                output: "result".to_owned(),
                detail: String::new(),
                line: None,
                end_line: None,
                code_hash: None,
            }],
            ..Default::default()
        };
        let target = FnRecord {
            id: "target".to_owned(),
            name: "target".to_owned(),
            module: "src".to_owned(),
            file_path: "src/target.ts".to_owned(),
            line: 10,
            ast_hash: format!("sha256:{}", "b".repeat(64)),
            description: "The selected function.".to_owned(),
            source_code: "export function target(x: number): number { return x + 1; }".to_owned(),
            parameters: vec![Parameter {
                input_id: String::new(),
                name: "x".to_owned(),
                type_: "number".to_owned(),
                required: true,
                default_value: None,
                description: String::new(),
            }],
            returns: ReturnShape {
                type_: "number".to_owned(),
                fields: Vec::new(),
            },
            called_by: vec![fnscope_model::CallerRef {
                fn_id: Some("caller".to_owned()),
                name: "caller".to_owned(),
                module: "src".to_owned(),
                call_site: "src/caller.ts:1".to_owned(),
            }],
            steps: vec![Step {
                input_ids: Vec::new(),
                id: "step-1".to_owned(),
                kind: StepKind::Return,
                calls_fn_id: None,
                title: "Return x + 1".to_owned(),
                code: "return x + 1;".to_owned(),
                inputs: vec!["x".to_owned()],
                output: "number".to_owned(),
                detail: String::new(),
                line: None,
                end_line: None,
                code_hash: None,
            }],
            ..Default::default()
        };
        FnGraph {
            tool: "fnscope".to_owned(),
            schema_version: "1.0.0".to_owned(),
            generated_at: "2026-12-03T00:00:00Z".to_owned(),
            root_dir: "demo".to_owned(),
            functions: vec![caller, target],
        }
    }

    #[test]
    fn context_always_includes_source_and_immediate_callers() {
        let (prompt, summary) = build_context(&graph(), "Demo", "target", &[]).expect("context");
        assert!(prompt.contains("export function target"));
        assert!(prompt.contains("Callers (colors):"));
        assert!(prompt.contains("caller"));
        assert_eq!(summary.callers, 1);
        assert_eq!(summary.callees, 0);
        assert!(summary.source_included);
        assert!(!summary.source_truncated);
    }

    #[test]
    fn context_does_not_leak_unrelated_functions() {
        let (prompt, _) = build_context(&graph(), "Demo", "target", &[]).expect("context");
        assert!(!prompt.contains("src/caller.ts") || !prompt.contains("return target(1)"));
        // Caller source is metadata-only by default.
        assert!(!prompt.contains("export function caller"));
    }

    #[test]
    fn requested_neighbour_is_added_only_when_direct() {
        let (prompt, summary) =
            build_context(&graph(), "Demo", "target", &["caller".to_owned()]).expect("context");
        assert!(prompt.contains("Requested neighbour records"));
        assert!(prompt.contains("export function caller"));
        assert_eq!(summary.included, 1);
    }

    #[test]
    fn source_is_trimmed_for_huge_functions() {
        let mut graph = graph();
        graph.functions[1].source_code = "x".repeat(MAX_SOURCE_CHARS + 100);
        let (prompt, summary) = build_context(&graph, "Demo", "target", &[]).expect("context");
        assert!(summary.source_truncated);
        assert!(prompt.contains("[source trimmed]"));
    }

    #[test]
    fn system_prompt_asks_for_a_brief_grounded_follow_up() {
        let prompt = system_prompt();
        assert!(prompt.contains("under 120 words"));
        assert!(prompt.contains("Follow-up:"));
        assert!(prompt.contains("caller, callee or step"));
    }

    #[test]
    fn provider_error_keeps_the_upstream_message() {
        let body = r#"{"error":{"type":"MissingSessionID","message":"Request is missing x-opencode-session"}}"#;
        let message = provider_error(400, body);
        assert!(message.contains("HTTP 400"));
        assert!(message.contains("Request is missing x-opencode-session"));
    }

    #[test]
    fn provider_error_falls_back_to_body_text() {
        assert!(provider_error(502, "<html>bad gateway</html>").contains("bad gateway"));
    }

    #[test]
    fn opencode_detection_is_host_specific() {
        assert!(is_opencode("https://opencode.ai/inference/go/openai/v1"));
        assert!(!is_opencode("https://api.openai.com/v1"));
    }

    #[test]
    fn system_prompt_has_no_legacy_action_fence_and_keeps_new_project_guidance() {
        let prompt = system_prompt();
        assert!(!prompt.contains("fnscope-actions"));
        assert!(prompt.contains("native tools supplied with the request"));
        assert!(prompt.contains("ui.newProject"));
        assert!(prompt.contains("Do not scaffold the project through terminal.run"));
    }

    #[test]
    fn scope_context_counts_functions_and_files() {
        let graph = graph();
        let (prompt, summary) = build_scope_context(&graph, "project");
        assert!(prompt.contains("Scope: project"));
        assert!(prompt.contains("Function index"));
        assert!(summary.scope_only);
        assert_eq!(summary.fn_id, "");
        assert_eq!(summary.name, "project");
        assert!(!summary.source_included);
    }

    #[test]
    fn text_turns_keep_the_string_content_shape() {
        let messages = build_messages(
            "system",
            &[AssistantMessage {
                role: "user".to_owned(),
                content: "earlier".to_owned(),
            }],
            "question",
            None,
        );
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[2]["content"], "question");
        assert!(messages[2]["content"].is_string());
    }

    #[test]
    fn budgeted_history_is_not_clipped_to_the_legacy_turn_or_char_limits() {
        let history: Vec<AssistantMessage> = (0..MAX_HISTORY + 3)
            .map(|index| AssistantMessage {
                role: if index % 2 == 0 { "user" } else { "assistant" }.to_owned(),
                content: format!("{index}:{}", "x".repeat(5_000)),
            })
            .collect();
        let messages = build_messages("system", &history, "question", None);
        assert_eq!(messages.len(), MAX_HISTORY + 5);
        let second = messages[1]["content"].as_str().expect("content");
        assert_eq!(second.chars().count(), 5_002);
        assert!(second.starts_with("0:"));
    }

    #[test]
    fn an_image_turn_uses_a_content_part_array() {
        let image = "data:image/jpeg;base64,AAAA";
        let messages = build_messages("system", &[], "look", Some(image));
        let parts = messages[1]["content"].as_array().expect("content parts");
        assert_eq!(parts[0]["type"], "text");
        assert_eq!(parts[0]["text"], "look");
        assert_eq!(parts[1]["type"], "image_url");
        assert_eq!(parts[1]["image_url"]["url"], image);
    }

    #[test]
    fn only_png_jpeg_or_webp_data_urls_are_accepted() {
        assert!(validate_image_data_url("data:image/png;base64,AAAA").is_ok());
        assert!(validate_image_data_url("data:image/jpeg;base64,AAAA").is_ok());
        assert!(validate_image_data_url("data:image/webp;base64,AAAA").is_ok());
        assert!(validate_image_data_url("https://example.com/a.png").is_err());
        assert!(validate_image_data_url("data:image/gif;base64,AAAA").is_err());
        let huge = format!("data:image/png;base64,{}", "A".repeat(MAX_IMAGE_CHARS));
        assert!(validate_image_data_url(&huge).is_err());
    }

    #[test]
    fn system_prompt_mentions_the_viewport() {
        assert!(system_prompt().contains("viewport image"));
    }

    #[test]
    fn tail_question_keeps_hidden_blocks_out_of_the_typed_question() {
        // Order is part of the prompt contract: focus, context, then what the user typed.
        assert_eq!(
            compose_tail_question(
                "Let's start a new project",
                Some("The user explicitly mentioned: checkout (src/a.ts:3)."),
                Some("Active context: {\"activeScope\":\"project\"}")
            ),
            "The user explicitly mentioned: checkout (src/a.ts:3).\n\n\
             Active context: {\"activeScope\":\"project\"}\n\n\
             Let's start a new project"
        );
        // A missing block is skipped, never rendered as a blank paragraph.
        assert_eq!(compose_tail_question("why?", None, Some("  ")), "why?");
        assert_eq!(compose_tail_question("why?", None, None), "why?");
        // Oversized hidden blocks are clipped like the question.
        let huge = compose_tail_question("q", Some(&"x".repeat(MAX_QUESTION_CHARS + 50)), None);
        assert_eq!(huge.chars().count(), MAX_QUESTION_CHARS + 4);
        let too_long = normalize_question(&"y".repeat(MAX_QUESTION_CHARS + 1))
            .expect_err("over-limit questions must be rejected, not silently clipped");
        assert!(too_long.contains("limit 50000"));
        assert_eq!(
            normalize_question(&"z".repeat(MAX_QUESTION_CHARS))
                .expect("limit itself is allowed")
                .chars()
                .count(),
            MAX_QUESTION_CHARS
        );
    }

    #[test]
    fn streaming_sse_forwards_reasoning_and_accumulates_tool_calls() {
        // Fragmented tool-call names and arguments are the shape every
        // OpenAI-compatible stream uses; they must join before parsing.
        let frames = concat!(
            "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"Think \"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"first.\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",",
            "\"function\":{\"name\":\"workspace.\",\"arguments\":\"{\\\"fnId\\\":\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,",
            "\"function\":{\"name\":\"setFocus\",\"arguments\":\"\\\"x\\\"}\"}}]}}]}\n\n",
            "data: [DONE]\n\n"
        );
        let mut deltas: Vec<String> = Vec::new();
        let mut usage = None;
        let reply = read_chat_stream(
            std::io::Cursor::new(frames),
            &mut |text| deltas.push(text.to_owned()),
            &mut usage,
        )
        .expect("stream");
        assert_eq!(deltas, vec!["Think ".to_owned(), "first.".to_owned()]);
        match reply {
            BackendReply::ToolCalls {
                reasoning, calls, ..
            } => {
                assert_eq!(reasoning.as_deref(), Some("Think first."));
                assert_eq!(calls.len(), 1);
                assert_eq!(calls[0].name, "workspace.setFocus");
                assert_eq!(calls[0].arguments["fnId"], "x");
            }
            other => panic!("expected tool calls, got {other:?}"),
        }
    }

    #[test]
    fn openai_usage_reads_provider_totals_and_detail_subsets() {
        let body = serde_json::json!({
            "model": "gpt-4o-mini",
            "usage": {
                "prompt_tokens": 1200,
                "completion_tokens": 340,
                "total_tokens": 1540,
                "prompt_tokens_details": { "cached_tokens": 800 },
                "completion_tokens_details": { "reasoning_tokens": 120 }
            }
        });
        let observed = usage_from_body(&body).expect("usage");
        assert_eq!(observed.model.as_deref(), Some("gpt-4o-mini"));
        // OpenAI prompt includes the cache read and completion includes reasoning;
        // the stored buckets are disjoint, so both are subtracted.
        assert_eq!(observed.usage.input_tokens, 400);
        assert_eq!(observed.usage.output_tokens, 220);
        assert_eq!(observed.usage.reasoning_tokens, 120);
        assert_eq!(observed.usage.cached_tokens, 800);
        assert_eq!(observed.usage.total_tokens, 1540);

        // Some gateways put usage under the choice instead of the frame.
        let nested = serde_json::json!({
            "choices": [{ "usage": { "prompt_tokens": 10, "completion_tokens": 5 } }]
        });
        let observed = usage_from_body(&nested).expect("nested");
        assert_eq!(observed.usage.total_tokens, 15);
        assert!(usage_from_body(&serde_json::json!({ "choices": [] })).is_none());
    }

    #[test]
    fn openai_usage_normalizes_inclusive_subsets_to_disjoint_buckets() {
        let no_total = serde_json::json!({
            "usage": {
                "prompt_tokens": 1200,
                "completion_tokens": 340,
                "prompt_tokens_details": { "cached_tokens": 800 },
                "completion_tokens_details": { "reasoning_tokens": 120 }
            }
        });
        let observed = usage_from_body(&no_total).expect("usage");
        assert_eq!(observed.usage.input_tokens, 400);
        assert_eq!(observed.usage.cached_tokens, 800);
        assert_eq!(observed.usage.output_tokens, 220);
        assert_eq!(observed.usage.reasoning_tokens, 120);
        // Without a provider total the buckets add up to the full processed count.
        assert_eq!(observed.usage.total_tokens, 1540);
    }

    #[test]
    fn stream_usage_frames_merge_field_by_field() {
        let mut usage = None;
        merge_frame_usage(
            &mut usage,
            BackendUsage {
                model: Some("m".to_owned()),
                usage: AssistantUsage {
                    input_tokens: 10,
                    ..Default::default()
                },
                finish_reason: None,
            },
        );
        merge_frame_usage(
            &mut usage,
            BackendUsage {
                model: None,
                usage: AssistantUsage {
                    output_tokens: 5,
                    ..Default::default()
                },
                finish_reason: None,
            },
        );
        merge_frame_usage(
            &mut usage,
            BackendUsage {
                model: None,
                usage: AssistantUsage {
                    total_tokens: 15,
                    ..Default::default()
                },
                finish_reason: None,
            },
        );
        let merged = usage.expect("usage");
        assert_eq!(merged.model.as_deref(), Some("m"));
        assert_eq!(
            (
                merged.usage.input_tokens,
                merged.usage.output_tokens,
                merged.usage.total_tokens
            ),
            (10, 5, 15)
        );

        // A later cumulative frame with more cached tokens must not inflate the
        // bucket sum above the provider total (critic 1 P1).
        let mut usage = None;
        merge_frame_usage(
            &mut usage,
            BackendUsage {
                model: None,
                usage: AssistantUsage {
                    input_tokens: 120,
                    total_tokens: 120,
                    ..Default::default()
                },
                finish_reason: None,
            },
        );
        merge_frame_usage(
            &mut usage,
            BackendUsage {
                model: None,
                usage: AssistantUsage {
                    input_tokens: 20,
                    cached_tokens: 100,
                    total_tokens: 120,
                    ..Default::default()
                },
                finish_reason: None,
            },
        );
        let merged = usage.expect("usage");
        assert_eq!(merged.usage.input_tokens, 20);
        assert_eq!(merged.usage.cached_tokens, 100);
        assert_eq!(
            merged.usage.input_tokens + merged.usage.cached_tokens,
            120,
            "buckets stay consistent with the provider prompt total"
        );
    }

    #[test]
    fn usage_only_final_frame_is_read() {
        let frames = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\n",
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":12,\"completion_tokens\":3,\"total_tokens\":15}}\n\n",
            "data: [DONE]\n\n"
        );
        let mut usage = None;
        let reply = read_chat_stream(std::io::Cursor::new(frames), &mut |_| {}, &mut usage)
            .expect("stream");
        assert!(matches!(reply, BackendReply::Text { .. }));
        assert_eq!(usage.expect("usage").usage.total_tokens, 15);
    }

    #[test]
    fn stream_request_asks_for_the_final_usage_frame() {
        let body = chat_stream_body("m", Vec::new(), &[]);
        assert_eq!(body["stream_options"]["include_usage"], true);
        let with_tools = chat_stream_body(
            "m",
            Vec::new(),
            &[serde_json::json!({ "type": "function" })],
        );
        assert_eq!(with_tools["stream_options"]["include_usage"], true);
        assert_eq!(with_tools["tools"][0]["type"], "function");
    }

    #[test]
    fn output_limit_override_is_bounded_to_positive_values() {
        assert_eq!(parse_output_limit(None), 32_000);
        assert_eq!(parse_output_limit(Some("8000")), 8_000);
        assert_eq!(parse_output_limit(Some("bad")), 32_000);
        assert_eq!(parse_output_limit(Some("0")), 32_000);
    }

    #[test]
    fn reasoning_effort_is_sent_only_for_a_valid_thinking_variant() {
        let backend = OpenAiAssistant::from_provider("http://127.0.0.1:9", "m", None)
            .expect("loopback needs no key")
            .with_thinking("max");
        let mut body = serde_json::json!({});
        backend.apply_model_options(&mut body);
        assert_eq!(body["reasoning_effort"], "max");
        // Default provider sampling is the parity target; temperature is never sent.
        assert!(body.get("temperature").is_none());

        let plain =
            OpenAiAssistant::from_provider("http://127.0.0.1:9", "m", None).expect("backend");
        let mut body = serde_json::json!({});
        plain.apply_model_options(&mut body);
        assert!(body.get("temperature").is_none());
        assert!(body.get("reasoning_effort").is_none());

        // A stale hand-edited value is sanitized away instead of being sent.
        let stale = OpenAiAssistant::from_provider("http://127.0.0.1:9", "m", None)
            .expect("backend")
            .with_thinking("bad value!");
        let mut body = serde_json::json!({});
        stale.apply_model_options(&mut body);
        assert!(body.get("reasoning_effort").is_none());
        assert!(body.get("temperature").is_none());
    }

    #[test]
    fn request_bodies_carry_reasoning_effort_and_never_temperature() {
        let backend = OpenAiAssistant::from_provider("http://127.0.0.1:9", "m", None)
            .expect("backend")
            .with_thinking("max");
        // The legacy answer and the tool call share `chat_body`.
        let body = backend.chat_body(Vec::new(), &[]);
        assert_eq!(body["reasoning_effort"], "max");
        assert!(body.get("temperature").is_none());
        assert!(body.get("max_tokens").is_some());
        let tool_body = backend.chat_body(Vec::new(), &[serde_json::json!({ "type": "function" })]);
        assert_eq!(tool_body["reasoning_effort"], "max");
        assert!(tool_body.get("temperature").is_none());
        assert_eq!(tool_body["tools"][0]["type"], "function");
        // The streaming body takes the same options plus the stream fields.
        let mut stream = chat_stream_body("m", Vec::new(), &[]);
        backend.apply_model_options(&mut stream);
        backend.apply_output_limit(&mut stream);
        assert_eq!(stream["reasoning_effort"], "max");
        assert!(stream.get("temperature").is_none());
        assert!(stream.get("max_tokens").is_some());
        assert_eq!(stream["stream"], true);
    }

    #[test]
    fn apply_output_limit_writes_the_active_field() {
        let backend =
            OpenAiAssistant::from_provider("http://127.0.0.1:9", "m", None).expect("backend");
        backend.max_output_tokens.store(1_234, Ordering::Relaxed);
        let mut body = serde_json::json!({ "model": "m" });
        backend.apply_output_limit(&mut body);
        assert_eq!(body["max_tokens"], 1_234);
        assert!(body.get("max_completion_tokens").is_none());
        backend
            .use_max_completion_tokens
            .store(true, Ordering::Relaxed);
        backend.apply_output_limit(&mut body);
        assert_eq!(body["max_completion_tokens"], 1_234);
        // The rejected field is removed so the provider sees only the accepted one.
        assert!(body.get("max_tokens").is_none());
    }

    #[test]
    fn adapt_output_error_clamps_an_excessive_limit() {
        let backend =
            OpenAiAssistant::from_provider("http://127.0.0.1:9", "m", None).expect("backend");
        backend.max_output_tokens.store(32_000, Ordering::Relaxed);
        assert!(backend.adapt_output_error(
            400,
            r#"{"error":{"message":"max_tokens 32000 is too large: maximum value is 16384"}}"#
        ));
        assert_eq!(backend.max_output_tokens.load(Ordering::Relaxed), 16_384);
    }

    #[test]
    fn adapt_output_error_switches_to_max_completion_tokens() {
        let backend =
            OpenAiAssistant::from_provider("http://127.0.0.1:9", "m", None).expect("backend");
        let body = "Unsupported parameter: 'max_tokens' is not supported with this model. \
                    Use 'max_completion_tokens' instead.";
        assert!(backend.adapt_output_error(400, body));
        assert!(backend.use_max_completion_tokens.load(Ordering::Relaxed));
        // The same error cannot adapt twice; the retry cap also bounds it.
        assert!(!backend.adapt_output_error(400, body));
    }

    #[test]
    fn adapt_output_error_ignores_unrelated_errors() {
        let backend =
            OpenAiAssistant::from_provider("http://127.0.0.1:9", "m", None).expect("backend");
        backend.max_output_tokens.store(32_000, Ordering::Relaxed);
        assert!(!backend.adapt_output_error(400, r#"{"error":{"message":"model is required"}}"#));
        assert!(!backend.adapt_output_error(500, "max_tokens 32000 is too large"));
        assert!(!backend.adapt_output_error(429, "rate limit exceeded"));
        assert_eq!(backend.max_output_tokens.load(Ordering::Relaxed), 32_000);
        assert!(!backend.use_max_completion_tokens.load(Ordering::Relaxed));
    }

    #[test]
    fn adapt_output_error_halves_when_no_usable_integer_is_named() {
        let backend =
            OpenAiAssistant::from_provider("http://127.0.0.1:9", "m", None).expect("backend");
        backend.max_output_tokens.store(32_000, Ordering::Relaxed);
        assert!(backend.adapt_output_error(422, "max_tokens is invalid for this model"));
        assert_eq!(backend.max_output_tokens.load(Ordering::Relaxed), 16_000);
        // A tiny ceiling stops adapting instead of shrinking without bound.
        backend.max_output_tokens.store(1_024, Ordering::Relaxed);
        assert!(!backend.adapt_output_error(422, "max_tokens is invalid for this model"));
        assert_eq!(backend.max_output_tokens.load(Ordering::Relaxed), 1_024);
    }

    #[test]
    fn error_integers_reads_every_number() {
        assert_eq!(
            error_integers("max_tokens 32000 is above the maximum 16384 (limit)"),
            vec![32_000, 16_384]
        );
        assert!(error_integers("no numbers here").is_empty());
    }

    #[test]
    fn call_log_lines_name_finish_reason_and_token_counts() {
        let usage = BackendUsage {
            model: None,
            usage: AssistantUsage {
                output_tokens: 100,
                reasoning_tokens: 80,
                ..Default::default()
            },
            finish_reason: Some("length".to_owned()),
        };
        let line = call_log_line("stream", "length", Some(&usage), "empty");
        assert!(
            line.starts_with("assistant stream: finish_reason=length"),
            "{line}"
        );
        assert!(line.contains("completion_tokens=180"), "{line}");
        assert!(line.contains("reasoning_tokens=80"), "{line}");
        assert!(line.ends_with("outcome=empty"), "{line}");
        let unknown = call_log_line("reply", "", None, "ok");
        assert!(unknown.contains("finish_reason=unknown"), "{unknown}");
        assert!(unknown.contains("completion_tokens=0"), "{unknown}");
        assert!(unknown.contains("reasoning_tokens=0"), "{unknown}");
    }

    #[test]
    fn finish_reason_is_recorded_in_backend_usage_and_merged() {
        let body = serde_json::json!({
            "model": "m",
            "choices": [{ "finish_reason": "length", "message": { "content": "" } }],
            "usage": { "prompt_tokens": 10, "completion_tokens": 4 }
        });
        let observed = usage_from_body(&body).expect("usage");
        assert_eq!(observed.finish_reason.as_deref(), Some("length"));
        let mut merged = None;
        merge_frame_usage(&mut merged, observed);
        merge_frame_usage(
            &mut merged,
            BackendUsage {
                finish_reason: Some("stop".to_owned()),
                ..Default::default()
            },
        );
        let merged = merged.expect("merged");
        assert_eq!(merged.finish_reason.as_deref(), Some("stop"));
        assert_eq!(merged.usage.total_tokens, 14);
    }

    #[test]
    fn an_empty_plain_body_reports_finish_reason_and_tokens() {
        let body = concat!(
            r#"{"choices":[{"finish_reason":"length","message":{"content":""}}],"#,
            r#""usage":{"completion_tokens":4096,"completion_tokens_details":{"reasoning_tokens":4000}}}"#
        );
        let error = parse_chat_body(body).expect_err("an empty body is an error");
        assert!(error.contains("empty answer"), "{error}");
        assert!(error.contains("finish_reason: length"), "{error}");
        assert!(error.contains("completion_tokens 4096"), "{error}");
        assert!(error.contains("reasoning_tokens 4000"), "{error}");
    }

    #[test]
    fn empty_stream_fragments_are_not_forwarded() {
        let frames = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\n",
            "data: [DONE]\n\n"
        );
        let mut deltas: Vec<String> = Vec::new();
        read_chat_stream(
            std::io::Cursor::new(frames),
            &mut |text| deltas.push(text.to_owned()),
            &mut None,
        )
        .expect("stream");
        assert_eq!(deltas, vec!["hi".to_owned()]);
    }

    #[test]
    fn an_empty_stream_reports_finish_reason_and_reasoning_tokens() {
        let frames = concat!(
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"length\"}]}\n\n",
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":1200,\"completion_tokens\":4096,\"total_tokens\":5296,\"completion_tokens_details\":{\"reasoning_tokens\":4000}}}\n\n",
            "data: [DONE]\n\n"
        );
        let mut usage = None;
        let error = read_chat_stream(std::io::Cursor::new(frames), &mut |_| {}, &mut usage)
            .expect_err("an empty stream is an error");
        assert!(error.contains("empty answer"), "{error}");
        assert!(error.contains("finish_reason: length"), "{error}");
        assert!(error.contains("reasoning_tokens 4000"), "{error}");
    }

    #[test]
    fn provider_retry_classification_and_backoff_are_bounded() {
        assert!(retryable_status(429));
        assert!(retryable_status(503));
        assert!(!retryable_status(400));
        assert_eq!(retry_delay(0, None), std::time::Duration::from_millis(750));
        assert_eq!(retry_delay(1, None), std::time::Duration::from_millis(1500));
        assert_eq!(
            retry_delay(9, None),
            std::time::Duration::from_millis(8_000)
        );
        assert_eq!(retry_delay(0, Some(2)), std::time::Duration::from_secs(2));
        assert_eq!(retry_delay(0, Some(60)), std::time::Duration::from_secs(8));
    }

    #[test]
    fn a_stream_without_reasoning_forwards_content_and_a_plain_body_falls_back() {
        let mut deltas: Vec<String> = Vec::new();
        let frames = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"Hello \"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"world\"}}]}\n\n",
            "data: [DONE]\n\n"
        );
        let mut usage = None;
        let reply = read_chat_stream(
            std::io::Cursor::new(frames),
            &mut |text| deltas.push(text.to_owned()),
            &mut usage,
        )
        .expect("stream");
        assert_eq!(deltas.concat(), "Hello world");
        assert!(matches!(reply, BackendReply::Text { .. }));

        // A gateway that ignored `stream` answers with one JSON body.
        let body = r#"{"choices":[{"message":{"content":"plain"}}]}"#;
        let reply = read_chat_stream(std::io::Cursor::new(body), &mut |_| {}, &mut None)
            .expect("plain body");
        assert_eq!(
            reply,
            BackendReply::Text {
                text: "plain".to_owned(),
                reasoning: None,
            }
        );
    }

    #[test]
    fn multimodal_messages_attach_images_to_user_not_tool_role() {
        let history = vec![AssistantMessage {
            role: "user".to_owned(),
            content: "earlier".to_owned(),
        }];
        let messages = build_messages_with_images(
            "system",
            &history,
            "question",
            &[
                "data:image/jpeg;base64,/9j/AAAA",
                "data:image/png;base64,iVBORw0KGgo=",
            ],
        );
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[1]["role"], "user");
        assert_eq!(messages[2]["role"], "user");
        let parts = messages[2]["content"].as_array().expect("content parts");
        assert_eq!(parts[0]["type"], "text");
        assert_eq!(parts[1]["type"], "image_url");
        assert_eq!(
            parts[1]["image_url"]["url"],
            "data:image/jpeg;base64,/9j/AAAA"
        );
        assert_eq!(parts[2]["type"], "image_url");
        assert_eq!(
            parts[2]["image_url"]["url"],
            "data:image/png;base64,iVBORw0KGgo="
        );
        assert!(messages
            .iter()
            .all(|message| message["role"] != "tool" || message["content"].is_string()));
    }

    #[test]
    fn a_screen_snapshot_resolves_to_a_boundary_and_project_is_ignored() {
        fn snapshot(scope: serde_json::Value) -> ScreenSnapshot {
            serde_json::from_value(serde_json::json!({
                "view": "node",
                "theme": "graphite",
                "inspectorOpen": false,
                "hasBlueprint": true,
                "scope": scope,
                "selection": {
                    "nodeIds": ["Order"],
                    "edgeIds": ["rel_owner"],
                    "draftSelectedIds": ["dfn_checkout"],
                    "schemaSelectedIds": ["sch_order"]
                },
                "draftSelectedIds": ["dfn_checkout"],
                "schemaSelectedIds": ["sch_order"],
                "panels": {
                    "assistant": { "open": true, "mode": "floating" },
                    "terminal": { "open": false, "mode": "docked" },
                    "inspector": { "open": false, "mode": "docked" },
                    "diff": { "open": false, "mode": "docked" },
                    "breadcrumbs": { "open": true, "mode": "docked" }
                },
                "terminal": { "open": false, "tab": "pty", "sessionId": null },
                "invokeMode": "simulate"
            }))
            .expect("valid snapshot")
        }
        let graph = graph();
        let file = snapshot(serde_json::json!({
            "level": "file",
            "id": "src/target.ts",
            "name": "target.ts",
            "file": "src/target.ts"
        }));
        let boundary = snapshot_boundary(&graph, &file).expect("file boundary");
        assert_eq!(boundary.level, fnscope_core::ScopeLevel::File);
        assert_eq!(boundary.name, "target.ts");
        assert_eq!(boundary.inbound.len(), 1);
        assert!(
            snapshot_boundary(&graph, &snapshot(serde_json::json!({ "level": "project" })))
                .is_none()
        );
        assert!(snapshot_boundary(
            &graph,
            &snapshot(serde_json::json!({ "level": "file", "id": "nope.ts" }))
        )
        .is_none());
    }

    #[test]
    fn screen_snapshot_round_trips_and_rejects_invalid_shapes() {
        let raw = serde_json::json!({
            "view": "node",
            "theme": "paper",
            "inspectorOpen": false,
            "hasBlueprint": true,
            "scope": { "level": "project" },
            "selection": {
                "nodeIds": ["Order"],
                "edgeIds": ["rel_owner"],
                "draftSelectedIds": ["dfn_checkout"],
                "schemaSelectedIds": ["sch_order"]
            },
            "draftSelectedIds": ["dfn_checkout"],
            "schemaSelectedIds": ["sch_order"],
            "panels": {
                "assistant": { "open": false, "mode": "docked" },
                "terminal": { "open": true, "mode": "window" },
                "inspector": { "open": true, "mode": "floating" },
                "diff": { "open": false, "mode": "docked" },
                "breadcrumbs": { "open": false, "mode": "docked" }
            },
            "terminal": { "open": true, "tab": "cards", "sessionId": "term-1" },
            "invokeMode": "live"
        });
        let parsed: ScreenSnapshot = serde_json::from_value(raw.clone()).expect("round trip input");
        let encoded = serde_json::to_value(&parsed).expect("serialize");
        assert_eq!(encoded["selection"]["edgeIds"][0], "rel_owner");
        assert_eq!(encoded["draftSelectedIds"][0], "dfn_checkout");
        assert_eq!(encoded["schemaSelectedIds"][0], "sch_order");
        assert_eq!(encoded["theme"], "paper");
        assert_eq!(encoded["terminal"]["tab"], "cards");
        assert_eq!(encoded["terminal"]["sessionId"], "term-1");
        assert_eq!(encoded["panels"]["terminal"]["mode"], "window");
        let again: ScreenSnapshot = serde_json::from_value(encoded).expect("deserialize");
        assert_eq!(again, parsed);

        let mut bad = raw.clone();
        bad["theme"] = serde_json::json!("neon");
        assert!(serde_json::from_value::<ScreenSnapshot>(bad).is_err());
        let mut missing = raw.clone();
        missing.as_object_mut().expect("object").remove("selection");
        assert!(serde_json::from_value::<ScreenSnapshot>(missing).is_err());
        let mut wrong = raw;
        wrong["selection"]["edgeIds"] = serde_json::json!("not-an-array");
        assert!(serde_json::from_value::<ScreenSnapshot>(wrong).is_err());
    }

    #[test]
    fn a_backend_without_native_replay_reports_the_exact_unsupported_error() {
        struct Plain;
        impl AssistantBackend for Plain {
            fn answer(
                &self,
                _system: &str,
                _history: &[AssistantMessage],
                _prompt: &str,
                _image: Option<&str>,
            ) -> Result<String, String> {
                Ok("plain".to_owned())
            }
        }
        let backend = Plain;
        assert_eq!(
            backend
                .answer_with_messages_with_tools(Vec::new(), &[])
                .expect_err("native messages are unsupported"),
            NATIVE_MESSAGES_UNSUPPORTED
        );
        assert_eq!(
            backend
                .answer_with_messages_streaming(Vec::new(), &[], &mut |_| {})
                .expect_err("native streaming is unsupported"),
            NATIVE_MESSAGES_UNSUPPORTED
        );
    }
}

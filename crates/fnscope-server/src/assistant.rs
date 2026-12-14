//! Bounded, source-grounded function explanations for the workspace assistant.
//!
//! The model only sees the selected record, its source, its immediate callers
//! and callees, and at most three explicitly requested direct neighbours. It
//! never receives the rest of the project graph.

use std::{
    collections::{HashMap, HashSet},
    env,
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
pub const MAX_QUESTION_CHARS: usize = 2_000;
/// Largest accepted data-URL image, roughly two megabytes decoded.
pub const MAX_IMAGE_CHARS: usize = 2_800_000;
/// Longest source slice kept for an included neighbour.
const MAX_INCLUDED_SOURCE_CHARS: usize = 6_000;
/// Longest step code kept in the prompt.
const MAX_STEP_CODE_CHARS: usize = 500;

const DEFAULT_BASE_URL: &str = "https://api.openai.com/v1";
const DEFAULT_MODEL: &str = "gpt-4o-mini";

/// One chat turn sent by the browser.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssistantMessage {
    /// `user` or `assistant`.
    pub role: String,
    /// Message text.
    pub content: String,
}

/// Request body of the assistant route.
#[derive(Clone, Debug, Deserialize, Serialize)]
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

/// One validated instruction the model asked the workspace to perform.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssistantActionEnvelope {
    /// One of `ui`, `blueprint`, `workspace`, `terminal`.
    pub verb: String,
    /// Catalog action name.
    pub action: String,
    /// Action arguments; the UI validates each one again.
    #[serde(default)]
    pub args: serde_json::Map<String, serde_json::Value>,
    /// Optional short reason shown in the chip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Closed server-side allowlist; the UI catalog is the second check.
const ACTION_ALLOWLIST: &[(&str, &[&str])] = &[
    (
        "ui",
        &[
            "switchView",
            "selectBlock",
            "openDrawer",
            "closeDrawer",
            "focusBlock",
            "toggleTerminal",
            "captureViewport",
            "newProject",
        ],
    ),
    (
        "blueprint",
        &[
            "upsertSchema",
            "deleteSchema",
            "upsertDraft",
            "deleteDraft",
            "wireEdge",
            "upsertEdge",
            "listSchemas",
            "listDrafts",
            "getDraft",
            "getSchema",
        ],
    ),
    ("tools", &["discover"]),
    (
        "workspace",
        &[
            "checkBlueprint",
            "applyFix",
            "generateCode",
            "scanProject",
            "invokeFn",
            "read_file",
            "list_dir",
            "searchFunctions",
            "getFunction",
        ],
    ),
    ("terminal", &["open", "run", "send", "read"]),
];

/// Opening fence the model must use for executable instructions.
const ACTION_BLOCK_OPEN: &str = "```fnscope-actions";
/// Most actions executed from one answer.
const MAX_ACTIONS: usize = 4;
/// Longest reason kept from the model.
const MAX_ACTION_REASON_CHARS: usize = 200;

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
    /// Answer text when `ok`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
    /// Recoverable error when not `ok`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// What context the server used.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<AssistantContextSummary>,
    /// Validated workspace instructions extracted from the answer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<AssistantActionEnvelope>,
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
    /// Creation instant.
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
            created_at: message.created_at.clone(),
        }
    }
}

/// True when the UI would stop this envelope for explicit confirmation.
///
/// Mirrors `isDestructiveEnvelope` in `ui/src/actions/types.ts`: deletes and
/// terminal writes always confirm; `generateCode` and `applyFix` are not in the
/// UI's destructive set.
pub fn action_is_destructive(action: &AssistantActionEnvelope) -> bool {
    match (action.verb.as_str(), action.action.as_str()) {
        ("blueprint", "deleteSchema" | "deleteDraft") => true,
        ("terminal", "run" | "send") => true,
        _ => false,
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
/// function would make the action bus unreachable exactly when it is needed.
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
     secrets unnecessarily. When the user asks for a workspace change, reply briefly and \
     append exactly one fenced block named fnscope-actions containing a JSON array of at \
     most four actions from this closed catalog: ui.switchView, ui.selectBlock, \
     ui.openDrawer, ui.closeDrawer, ui.focusBlock, ui.toggleTerminal, ui.captureViewport, \
     ui.newProject; blueprint.upsertSchema, blueprint.deleteSchema, blueprint.upsertDraft, \
     blueprint.deleteDraft, blueprint.wireEdge; workspace.checkBlueprint, \
     workspace.applyFix, workspace.generateCode, workspace.scanProject, \
     workspace.invokeFn; terminal.open, terminal.run, terminal.send, terminal.read. Each item \
     looks like {\"verb\":\"ui\",\"action\":\"switchView\",\"args\":{\"view\":\"map\"}}. \
     For a request to create or start a new fnscope project/scope, call ui.newProject with \
     optional name, path, language, framework, database and notes. It opens the New Project \
     dialog; the user chooses the folder and confirms. Do not scaffold the project through \
     terminal.run unless the user explicitly asks for a shell scaffold. \
     terminal.run takes command, an optional sessionId to target an existing PTY and an optional \
     timeoutMs; terminal.send writes input to sessionId verbatim; terminal.read reads its tail. \
     Never put prose inside the block. A destructive action still waits for the user's \
     confirmation, so do not claim it succeeded until the workspace reports it. If a viewport \
     image is attached, describe only what is visible in it and use it for layout, clipping or \
     overlap questions. When cross-scope breadcrumbs list external or untrusted-boundary \
     callers, trace at least the highest-risk caller with workspace.traceSymbol and \
     workspace.read_file before judging loopholes, exploitability or dead code. State a grounded \
     verdict only from those traces. Use app.navigate, app.focus, app.openPanel, app.highlight, \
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

/// True when the action is in the server allowlist.
fn action_is_allowed(verb: &str, action: &str) -> bool {
    ACTION_ALLOWLIST
        .iter()
        .any(|(candidate, actions)| *candidate == verb && actions.contains(&action))
}

/// Parses the executable fence out of one answer.
///
/// A malformed or unknown block is removed but never fails the answer: the
/// user still gets the prose, and no instruction reaches the dispatcher.
pub fn parse_action_block(answer: &str) -> (String, Vec<AssistantActionEnvelope>) {
    let Some(open) = answer.find(ACTION_BLOCK_OPEN) else {
        return (answer.to_owned(), Vec::new());
    };
    let body_start = open + ACTION_BLOCK_OPEN.len();
    let rest = &answer[body_start..];
    let Some(close) = rest.find("```") else {
        return (answer.to_owned(), Vec::new());
    };
    let body = rest[..close].trim();
    let mut cleaned = String::with_capacity(answer.len());
    cleaned.push_str(&answer[..open]);
    cleaned.push_str(&rest[close + 3..]);
    (cleaned.trim_end().to_owned(), parse_actions_json(body))
}

/// Decodes zero to four validated envelopes from the fence body.
fn parse_actions_json(body: &str) -> Vec<AssistantActionEnvelope> {
    let values = match serde_json::from_str::<serde_json::Value>(body) {
        Ok(serde_json::Value::Array(values)) => values,
        Ok(value @ serde_json::Value::Object(_)) => vec![value],
        _ => return Vec::new(),
    };
    let mut actions = Vec::new();
    for value in values.into_iter().take(MAX_ACTIONS) {
        let Ok(mut action) = serde_json::from_value::<AssistantActionEnvelope>(value) else {
            continue;
        };
        if !action_is_allowed(&action.verb, &action.action) {
            continue;
        }
        action.reason = action
            .reason
            .map(|reason| clip(&reason, MAX_ACTION_REASON_CHARS))
            .filter(|reason| !reason.trim().is_empty());
        actions.push(action);
    }
    actions
}

/// Extracts internal `session.recall` envelopes from one answer.
///
/// `session` is deliberately absent from the UI allowlist: the server resolves these
/// lookups itself and re-invokes the model. A malformed envelope is ignored, never fatal.
pub fn parse_session_recalls(answer: &str) -> Vec<fnscope_store::RecallQuery> {
    let Some(open) = answer.find(ACTION_BLOCK_OPEN) else {
        return Vec::new();
    };
    let rest = &answer[open + ACTION_BLOCK_OPEN.len()..];
    let Some(close) = rest.find("```") else {
        return Vec::new();
    };
    let body = rest[..close].trim();
    let values = match serde_json::from_str::<serde_json::Value>(body) {
        Ok(serde_json::Value::Array(values)) => values,
        Ok(value @ serde_json::Value::Object(_)) => vec![value],
        _ => return Vec::new(),
    };
    values.iter().filter_map(recall_query).collect()
}

/// Decodes one `{verb:"session",action:"recall",args:{…}}` object; unknown shapes are dropped.
fn recall_query(value: &serde_json::Value) -> Option<fnscope_store::RecallQuery> {
    let object = value.as_object()?;
    if object.get("verb")?.as_str()? != "session" {
        return None;
    }
    if object.get("action")?.as_str()? != "recall" {
        return None;
    }
    let args = object.get("args")?.as_object()?;
    let ids = args
        .get("ids")
        .and_then(serde_json::Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    // The store clamps the radius again; keeping it raw here preserves the request.
    let radius = args
        .get("radius")
        .and_then(serde_json::Value::as_u64)
        .and_then(|value| usize::try_from(value).ok())
        .unwrap_or(0);
    let from = args
        .get("from")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    let to = args
        .get("to")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    let query = args
        .get("query")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned);
    let limit = args
        .get("limit")
        .and_then(serde_json::Value::as_u64)
        .and_then(|value| usize::try_from(value).ok());
    let include_actions = args
        .get("includeActions")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    if ids.is_empty() && from.is_none() && to.is_none() && query.is_none() {
        return None;
    }
    Some(fnscope_store::RecallQuery {
        ids,
        radius,
        from,
        to,
        query,
        limit,
        include_actions,
    })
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
const MAX_ANSWER_TOKENS: u32 = 4096;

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

    /// Answers with an advertised native tool list. Older/fake backends fall back
    /// to the text answer so the fenced-action path keeps working.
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
}

/// OpenAI-compatible chat completions backend.
pub struct OpenAiAssistant {
    base_url: String,
    api_key: String,
    model: String,
    /// Stable per-process id for routing/caching gateways such as OpenCode.
    session_id: String,
    agent: ureq::Agent,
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
            .timeout_global(Some(Duration::from_secs(120)))
            .http_status_as_error(false)
            .build();
        Some(Self {
            base_url: base_url.to_owned(),
            api_key,
            model: model.to_owned(),
            session_id: new_session_id(),
            agent: ureq::Agent::new_with_config(config),
        })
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
    let detail = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|value| {
            value
                .pointer("/error/message")
                .and_then(|message| message.as_str())
                .or_else(|| value.get("message").and_then(|message| message.as_str()))
                .map(str::to_owned)
        })
        .filter(|detail| !detail.trim().is_empty())
        .unwrap_or_else(|| body.trim().chars().take(400).collect());
    if detail.is_empty() {
        format!("provider returned HTTP {status}")
    } else {
        format!("provider returned HTTP {status}: {detail}")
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
        let body = serde_json::json!({
            "model": self.model,
            "messages": messages,
            "temperature": 0.2,
            "max_tokens": MAX_ANSWER_TOKENS,
        });
        let mut request = self
            .agent
            .post(&url)
            .header("Authorization", &format!("Bearer {}", self.api_key))
            .header("Content-Type", "application/json")
            .header("User-Agent", concat!("fnscope/", env!("CARGO_PKG_VERSION")));
        if is_opencode(&self.base_url) {
            request = request.header("x-opencode-session", &self.session_id);
        }
        let response = request
            .send_json(&body)
            .map_err(|error| format!("assistant request failed: {error}"))?;
        let status = response.status();
        let text = response
            .into_body()
            .read_to_string()
            .map_err(|error| format!("could not read assistant response: {error}"))?;
        if !status.is_success() {
            return Err(provider_error(status.as_u16(), &text));
        }
        let value: serde_json::Value = serde_json::from_str(&text)
            .map_err(|_| "assistant returned a non-JSON body".to_owned())?;
        value
            .pointer("/choices/0/message/content")
            .and_then(|content| content.as_str())
            .map(str::to_owned)
            .filter(|content| !content.trim().is_empty())
            .ok_or_else(|| "assistant returned an empty answer".to_owned())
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
        let url = format!("{}/chat/completions", self.base_url.trim_end_matches('/'));
        let mut body = serde_json::json!({
            "model": self.model,
            "messages": messages,
            "temperature": 0.2,
            "max_tokens": MAX_ANSWER_TOKENS,
        });
        if !tools.is_empty() {
            body["tools"] = serde_json::Value::Array(tools.to_vec());
            body["tool_choice"] = serde_json::json!("auto");
        }
        let mut request = self
            .agent
            .post(&url)
            .header("Authorization", &format!("Bearer {}", self.api_key))
            .header("Content-Type", "application/json")
            .header("User-Agent", concat!("fnscope/", env!("CARGO_PKG_VERSION")));
        if is_opencode(&self.base_url) {
            request = request.header("x-opencode-session", &self.session_id);
        }
        let response = request
            .send_json(&body)
            .map_err(|error| format!("assistant request failed: {error}"))?;
        let status = response.status();
        let text = response
            .into_body()
            .read_to_string()
            .map_err(|error| format!("could not read assistant response: {error}"))?;
        if !status.is_success() {
            return Err(provider_error(status.as_u16(), &text));
        }
        parse_chat_body(&text)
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
        match self.stream_with_tools(system, history, prompt, image, tools, images, on_delta) {
            Ok(reply) => Ok(reply),
            // A gateway that rejects `stream` still answers normally; the
            // fallback forwards its whole reasoning as one delta.
            Err(_) => {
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
        }
    }
}

impl OpenAiAssistant {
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
    ) -> Result<BackendReply, String> {
        let mut all_images: Vec<&str> = image.into_iter().collect();
        all_images.extend(images.iter().map(String::as_str));
        let messages = build_messages_with_images(system, history, prompt, &all_images);
        let url = format!("{}/chat/completions", self.base_url.trim_end_matches('/'));
        let mut body = serde_json::json!({
            "model": self.model,
            "messages": messages,
            "temperature": 0.2,
            "max_tokens": MAX_ANSWER_TOKENS,
            "stream": true,
        });
        if !tools.is_empty() {
            body["tools"] = serde_json::Value::Array(tools.to_vec());
            body["tool_choice"] = serde_json::json!("auto");
        }
        let mut request = self
            .agent
            .post(&url)
            .header("Authorization", &format!("Bearer {}", self.api_key))
            .header("Content-Type", "application/json")
            .header("Accept", "text/event-stream")
            .header("User-Agent", concat!("fnscope/", env!("CARGO_PKG_VERSION")));
        if is_opencode(&self.base_url) {
            request = request.header("x-opencode-session", &self.session_id);
        }
        let mut response = request
            .send_json(&body)
            .map_err(|error| format!("assistant stream failed: {error}"))?;
        let status = response.status();
        if !status.is_success() {
            let text = response.body_mut().read_to_string().unwrap_or_default();
            return Err(provider_error(status.as_u16(), &text));
        }
        let reader = std::io::BufReader::new(response.into_body().into_reader());
        read_chat_stream(reader, on_delta)
    }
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
            return Err("assistant returned an empty answer".to_owned());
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

/// Reads OpenAI-style SSE frames, forwarding reasoning and pre-tool prose.
fn read_chat_stream<R: std::io::BufRead>(
    reader: R,
    on_delta: &mut dyn FnMut(&str),
) -> Result<BackendReply, String> {
    let mut prose = String::new();
    let mut reasoning = String::new();
    let mut calls: std::collections::BTreeMap<usize, (String, String, String)> =
        std::collections::BTreeMap::new();
    let mut saw_data = false;
    let mut raw = String::new();
    for line in reader.lines() {
        let line = line.map_err(|error| format!("assistant stream read failed: {error}"))?;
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
            return Err(format!("assistant stream error: {error}"));
        }
        let Some(delta) = frame.pointer("/choices/0/delta") else {
            continue;
        };
        if let Some(text) = delta.get("content").and_then(serde_json::Value::as_str) {
            // A provider that streams both would duplicate text; reasoning wins.
            if reasoning.is_empty() && calls.is_empty() {
                on_delta(text);
            }
            prose.push_str(text);
        }
        for key in ["reasoning_content", "reasoning", "thinking"] {
            if let Some(text) = delta.get(key).and_then(serde_json::Value::as_str) {
                reasoning.push_str(text);
                on_delta(text);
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
        // The gateway ignored `stream` and answered with one JSON body.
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
    if calls.is_empty() {
        if prose.trim().is_empty() {
            return Err("assistant stream ended without an answer".to_owned());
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

/// Trims a question and returns a readable error when it is empty.
pub fn normalize_question(question: &str) -> Result<String, String> {
    let trimmed = question.trim();
    if trimmed.is_empty() {
        return Err("question must not be empty".to_owned());
    }
    Ok(clip(trimmed, MAX_QUESTION_CHARS))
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
    fn system_prompt_names_the_action_fence_and_catalog() {
        let prompt = system_prompt();
        assert!(prompt.contains("fnscope-actions"));
        assert!(prompt.contains("blueprint.upsertSchema"));
        assert!(prompt.contains("terminal.run"));
        assert!(prompt.contains("terminal.send"));
        assert!(prompt.contains("terminal.read"));
        assert!(prompt.contains("at most four actions"));
    }

    #[test]
    fn terminal_verbs_are_allowlisted() {
        for action in ["open", "run", "send", "read"] {
            assert!(action_is_allowed("terminal", action), "{action}");
        }
        assert!(!action_is_allowed("terminal", "delete"));
    }

    #[test]
    fn new_project_is_a_first_class_ui_action() {
        assert!(action_is_allowed("ui", "newProject"));
        let prompt = system_prompt();
        assert!(prompt.contains("ui.newProject"));
        assert!(prompt.contains("Do not scaffold the project through terminal.run"));
    }

    #[test]
    fn a_valid_action_block_is_stripped_and_parsed() {
        let answer = "Creating the schema.\n\n```fnscope-actions\n[\
            {\"verb\":\"blueprint\",\"action\":\"upsertSchema\",\"args\":{\"schema\":{\"name\":\"User\"}},\"reason\":\"requested\"},\
            {\"verb\":\"ui\",\"action\":\"switchView\",\"args\":{\"view\":\"map\"}}\
        ]\n```\n";
        let (cleaned, actions) = parse_action_block(answer);
        assert_eq!(cleaned, "Creating the schema.");
        assert_eq!(actions.len(), 2);
        assert_eq!(actions[0].verb, "blueprint");
        assert_eq!(actions[0].action, "upsertSchema");
        assert_eq!(
            actions[1].args.get("view").and_then(|value| value.as_str()),
            Some("map")
        );
        assert_eq!(actions[0].reason.as_deref(), Some("requested"));
    }

    #[test]
    fn unknown_and_malformed_actions_are_dropped_without_failing_the_answer() {
        let answer = "No change.\n```fnscope-actions\n[{\"verb\":\"ui\",\"action\":\"launchMissiles\",\"args\":{}},{\"verb\":\"blueprint\",\"action\":\"upsertSchema\",\"args\":{\"schema\":{\"name\":\"User\"}}},42]\n```";
        let (cleaned, actions) = parse_action_block(answer);
        assert_eq!(cleaned, "No change.");
        assert_eq!(actions.len(), 1);
        assert_eq!(actions[0].action, "upsertSchema");

        let (cleaned, actions) =
            parse_action_block("Still fine.\n```fnscope-actions\nnot json\n```");
        assert_eq!(cleaned, "Still fine.");
        assert!(actions.is_empty());
    }

    #[test]
    fn at_most_four_actions_survive() {
        let body = (0..8)
            .map(|_| "{\"verb\":\"ui\",\"action\":\"closeDrawer\",\"args\":{}}")
            .collect::<Vec<_>>()
            .join(",");
        let (_, actions) = parse_action_block(&format!("ok\n```fnscope-actions\n[{body}]\n```"));
        assert_eq!(actions.len(), MAX_ACTIONS);
    }

    #[test]
    fn session_recall_envelopes_parse_without_entering_the_ui_catalog() {
        let answer = "Checking.\n```fnscope-actions\n[\
            {\"verb\":\"session\",\"action\":\"recall\",\"args\":{\"ids\":[\"m14\"],\"radius\":1,\"includeActions\":true}},\
            {\"verb\":\"session\",\"action\":\"recall\",\"args\":{\"from\":\"m12\",\"to\":\"m18\"}},\
            {\"verb\":\"session\",\"action\":\"recall\",\"args\":{\"query\":\"DictationSession\",\"limit\":6}}\
        ]\n```";
        let recalls = parse_session_recalls(answer);
        assert_eq!(recalls.len(), 3);
        assert_eq!(recalls[0].ids, vec!["m14"]);
        assert_eq!(recalls[0].radius, 1);
        assert!(recalls[0].include_actions);
        assert_eq!(recalls[1].from.as_deref(), Some("m12"));
        assert_eq!(recalls[1].to.as_deref(), Some("m18"));
        assert_eq!(recalls[2].query.as_deref(), Some("DictationSession"));
        assert_eq!(recalls[2].limit, Some(6));
        assert!(!recalls[2].include_actions);

        // The UI path must keep ignoring the envelope so it never reaches the ActionBus.
        assert!(!action_is_allowed("session", "recall"));
        let (cleaned, actions) = parse_action_block(answer);
        assert_eq!(cleaned, "Checking.");
        assert!(actions.is_empty());
    }

    #[test]
    fn malformed_session_recalls_are_ignored_not_fatal() {
        let answer = "Mixed.\n```fnscope-actions\n[\
            {\"verb\":\"session\",\"action\":\"recall\"},\
            {\"verb\":\"session\",\"action\":\"recall\",\"args\":{}},\
            {\"verb\":\"session\",\"action\":\"forget\",\"args\":{\"ids\":[\"m1\"]}},\
            {\"verb\":\"ui\",\"action\":\"switchView\",\"args\":{\"view\":\"map\"}},\
            {\"verb\":\"session\",\"action\":\"recall\",\"args\":{\"ids\":[\"m2\"]}}\
        ]\n```";
        let recalls = parse_session_recalls(answer);
        assert_eq!(recalls.len(), 1);
        assert_eq!(recalls[0].ids, vec!["m2"]);

        assert!(parse_session_recalls("no fence here").is_empty());
        assert!(parse_session_recalls("x\n```fnscope-actions\nnot json\n```").is_empty());
        assert!(parse_session_recalls("x\n```fnscope-actions\n[42]\n```").is_empty());
    }

    #[test]
    fn an_answer_without_a_block_is_untouched() {
        let answer = "Just prose.\n\nFollow-up: try the map view.";
        let (cleaned, actions) = parse_action_block(answer);
        assert_eq!(cleaned, answer);
        assert!(actions.is_empty());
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
    fn destructive_set_matches_the_browser_catalog() {
        let envelope =
            |verb: &str, action: &str, args: serde_json::Value| AssistantActionEnvelope {
                verb: verb.to_owned(),
                action: action.to_owned(),
                args: args.as_object().cloned().unwrap_or_default(),
                reason: None,
            };
        assert!(action_is_destructive(&envelope(
            "blueprint",
            "deleteSchema",
            serde_json::json!({})
        )));
        assert!(action_is_destructive(&envelope(
            "blueprint",
            "deleteDraft",
            serde_json::json!({})
        )));
        assert!(action_is_destructive(&envelope(
            "terminal",
            "run",
            serde_json::json!({})
        )));
        assert!(action_is_destructive(&envelope(
            "terminal",
            "send",
            serde_json::json!({})
        )));
        assert!(!action_is_destructive(&envelope(
            "workspace",
            "generateCode",
            serde_json::json!({ "dryRun": false })
        )));
        assert!(!action_is_destructive(&envelope(
            "workspace",
            "generateCode",
            serde_json::json!({ "dryRun": true })
        )));
        assert!(!action_is_destructive(&envelope(
            "blueprint",
            "upsertSchema",
            serde_json::json!({})
        )));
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
        let reply = read_chat_stream(std::io::Cursor::new(frames), &mut |text| {
            deltas.push(text.to_owned())
        })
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
    fn a_stream_without_reasoning_forwards_content_and_a_plain_body_falls_back() {
        let mut deltas: Vec<String> = Vec::new();
        let frames = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"Hello \"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"world\"}}]}\n\n",
            "data: [DONE]\n\n"
        );
        let reply = read_chat_stream(std::io::Cursor::new(frames), &mut |text| {
            deltas.push(text.to_owned())
        })
        .expect("stream");
        assert_eq!(deltas.concat(), "Hello world");
        assert!(matches!(reply, BackendReply::Text { .. }));

        // A gateway that ignored `stream` answers with one JSON body.
        let body = r#"{"choices":[{"message":{"content":"plain"}}]}"#;
        let reply = read_chat_stream(std::io::Cursor::new(body), &mut |_| {}).expect("plain body");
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
}

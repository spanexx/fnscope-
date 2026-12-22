//! Unified tool contract, registry and backend dispatcher.
//!
//! Wave 1 keeps the existing `Tool` adapters working, but every backend call now
//! has one schema, one permission decision, one execution and one observation.
//! Frontend-owned tools remain advertised specs until Wave 2 moves them onto the
//! UI bridge.

use crate::mutation;
use crate::permission::{Effect, PermissionGate, PermissionReply};
use crate::spill;
use crate::tool_names::resolve_tool_name;
use crate::tools::{validate_arguments, Tool, ToolCall, ToolResult, ToolSpec};
use schemars::schema_for;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// Where a tool's effect actually happens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolOrigin {
    /// Runs against the canonical workspace/store inside the Rust process.
    Backend,
    /// Runs in the browser/WebView and must be bridged.
    Frontend,
}

impl ToolOrigin {
    /// App and UI verbs are frontend effects; everything else is backend-native.
    pub fn for_name(name: &str) -> Self {
        if name.starts_with("app.") || name.starts_with("ui.") {
            Self::Frontend
        } else {
            Self::Backend
        }
    }
}

/// One piece of observation content; text now, image/file for later waves.
#[derive(Clone, Debug, PartialEq)]
pub enum ToolContent {
    /// Plain text the model can read.
    Text(String),
    /// An image produced by a viewport/capture tool.
    Image { mime: String, data: String },
    /// A referenced file attachment.
    File { path: String, mime: String },
}

/// Structured failure carried by an observation.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolError {
    /// Stable machine-readable kind used by the loop and clients.
    pub kind: String,
    /// Human/model-readable message.
    pub message: String,
}

impl ToolError {
    /// Build one typed error.
    pub fn new(kind: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            message: message.into(),
        }
    }
}

/// The single result type every tool call resolves to.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolObservation {
    /// The provider/local call id this observation answers.
    pub call_id: String,
    /// Tool name.
    pub tool: String,
    /// Whether the requested effect completed.
    pub ok: bool,
    /// One-line summary for scope rows and model feedback.
    pub summary: String,
    /// Structured data for later tools/prompt context.
    pub data: Value,
    /// Text/image/file attachments.
    pub content: Vec<ToolContent>,
    /// Freeform metadata (simulated, child scope, truncation, ...).
    pub metadata: Value,
    /// Backend or frontend execution.
    pub source: ToolOrigin,
    /// Wall-clock execution duration.
    pub duration_ms: u64,
    /// Present exactly when `ok == false`.
    pub error: Option<ToolError>,
    /// True when no real execution happened.
    pub simulated: bool,
}

/// Registered tool used by `flow.run`'s `fnId` shorthand.
pub(crate) const INVOKE_FN_TOOL: &str = "workspace.invokeFn";

/// Observations are normalized to a bounded inline payload before they reach the model.
/// Anything larger is spilled to `<temp_dir>/fnscope-spill/<scope_id>/` in full.
pub const MAX_OBSERVATION_CHARS: usize = spill::INLINE_OBSERVATION_CHARS;

/// Builds the structured preview metadata returned in place of an oversized payload.
fn spill_metadata(full_text: &str, spill_path: Option<&str>) -> Value {
    let mut value = json!({
        "truncated": true,
        "fullChars": full_text.chars().count(),
        "totalLines": spill::total_lines(full_text),
        "headPreview": spill::head_preview(full_text, spill::HEAD_PREVIEW_CHARS),
        "tailPreview": spill::tail_preview(full_text, spill::TAIL_PREVIEW_CHARS),
        "hint": spill::SPILL_HINT,
    });
    if let Some(path) = spill_path {
        value["spillPath"] = json!(path);
    }
    value
}

/// Writes one complete payload to the scope's spill folder, returning its path.
fn spill_text(scope_id: &str, call_id: &str, suffix: &str, content: &str) -> Option<String> {
    let file_name = format!("{}{}", spill::sanitize_component(call_id), suffix);
    spill::write_file(scope_id, &file_name, content)
        .ok()
        .map(|path| path.to_string_lossy().into_owned())
}

fn bounded_data(
    data: Value,
    call_id: &str,
    spill_scope: &str,
) -> (Value, bool, usize, Option<String>) {
    let text = data.to_string();
    let full = text.chars().count();
    if full <= MAX_OBSERVATION_CHARS {
        return (data, false, full, None);
    }
    let spill_path = spill_text(spill_scope, call_id, ".json", &text);
    let metadata = spill_metadata(&text, spill_path.as_deref());
    (metadata, true, full, spill_path)
}

impl ToolObservation {
    /// Convert an existing adapter result into the unified observation.
    pub fn from_result(
        call: &ToolCall,
        result: ToolResult,
        duration: Duration,
        source: ToolOrigin,
    ) -> Self {
        Self::from_result_in_scope(call, result, duration, source, "unscoped")
    }

    /// Convert a result while spilling oversized payloads into one scope's folder.
    pub fn from_result_in_scope(
        call: &ToolCall,
        result: ToolResult,
        duration: Duration,
        source: ToolOrigin,
        spill_scope: &str,
    ) -> Self {
        let error_kind = result
            .data
            .get("errorKind")
            .and_then(Value::as_str)
            .unwrap_or("execution")
            .to_owned();
        let (data, truncated, full_chars, spill_path) =
            bounded_data(result.data, &call.id, spill_scope);
        let mut text_spill_path: Option<String> = None;
        let mut content = Vec::with_capacity(result.content.len());
        for (index, part) in result.content.into_iter().enumerate() {
            match part {
                ToolContent::Text(value) if value.chars().count() > MAX_OBSERVATION_CHARS => {
                    let suffix = format!("-content-{}.txt", index + 1);
                    let path = spill_text(spill_scope, &call.id, &suffix, &value);
                    if text_spill_path.is_none() {
                        text_spill_path = path.clone();
                    }
                    let meta = spill_metadata(&value, path.as_deref());
                    content.push(ToolContent::Text(meta.to_string()));
                }
                other => content.push(other),
            }
        }
        // A successful mutation already landed; say so once so the model does
        // not spend a follow-up get*/list* call re-reading what it just wrote.
        if result.ok && !result.simulated {
            if let Some(line) = persisted_confirmation(call, &result.summary, &data) {
                content.push(ToolContent::Text(line));
            }
        }
        let mut metadata = json!({ "simulated": result.simulated });
        if truncated {
            metadata["truncated"] = json!(true);
            metadata["fullChars"] = json!(full_chars);
            if let Some(path) = &spill_path {
                metadata["spillPath"] = json!(path);
            }
            metadata["totalLines"] = data.get("totalLines").cloned().unwrap_or(Value::Null);
            metadata["headPreview"] = data.get("headPreview").cloned().unwrap_or(Value::Null);
            metadata["tailPreview"] = data.get("tailPreview").cloned().unwrap_or(Value::Null);
            metadata["hint"] = json!(spill::SPILL_HINT);
        } else if let Some(path) = &text_spill_path {
            metadata["truncated"] = json!(true);
            metadata["spillPath"] = json!(path);
        }
        Self {
            call_id: call.id.clone(),
            tool: call.name.clone(),
            ok: result.ok,
            summary: result.summary.clone(),
            data,
            content,
            metadata,
            source,
            duration_ms: duration.as_millis() as u64,
            error: (!result.ok).then(|| ToolError::new(error_kind, result.summary.clone())),
            simulated: result.simulated,
        }
    }

    /// A failure that never reached a handler.
    pub fn failed(call: &ToolCall, kind: &str, message: impl Into<String>) -> Self {
        let message = message.into();
        Self {
            call_id: call.id.clone(),
            tool: call.name.clone(),
            ok: false,
            summary: message.clone(),
            data: Value::Null,
            content: Vec::new(),
            metadata: json!({ "simulated": false }),
            source: ToolOrigin::for_name(&call.name),
            duration_ms: 0,
            error: Some(ToolError::new(kind, message)),
            simulated: false,
        }
    }

    /// The transcript row the model reads for this call.
    pub fn transcript(&self) -> String {
        let mut text = format!(
            "{}: {} -> {}",
            self.tool,
            if self.ok { "ok" } else { "error" },
            self.summary
        );
        if !self.data.is_null() {
            text.push_str(" | data=");
            text.push_str(&self.data.to_string());
        }
        if let Some(error) = &self.error {
            text.push_str(" | error_kind=");
            text.push_str(&error.kind);
        }
        for part in &self.content {
            match part {
                ToolContent::Text(value) => {
                    text.push_str(" | text=");
                    text.push_str(value);
                }
                ToolContent::Image { mime, data } => {
                    text.push_str(&format!(" | image={mime} ({} bytes)", data.len()));
                }
                ToolContent::File { path, mime } => {
                    text.push_str(&format!(" | file={path} ({mime})"));
                }
            }
        }
        text
    }
}

/// Ids worth surfacing after a write, most specific first.
const PERSISTED_ID_KEYS: [&str; 6] = ["schemaId", "fnId", "edgeId", "path", "planId", "goalId"];

/// Longest detail kept in the persistence hint.
const PERSISTED_DETAIL_CHARS: usize = 160;

/// Clips at a char boundary so one long summary cannot become a second payload.
fn clip_detail(text: &str) -> String {
    if text.chars().count() <= PERSISTED_DETAIL_CHARS {
        return text.to_owned();
    }
    let mut clipped: String = text.chars().take(PERSISTED_DETAIL_CHARS - 1).collect();
    clipped.push('…');
    clipped
}

/// The one-line persistence confirmation for a successful call, or `None`.
fn persisted_confirmation(call: &ToolCall, summary: &str, data: &Value) -> Option<String> {
    if !mutation::persists_after_success(&call.name, &call.args) {
        return None;
    }
    let summary = summary.split_whitespace().collect::<Vec<_>>().join(" ");
    let id = PERSISTED_ID_KEYS.iter().find_map(|key| {
        data.get(*key)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
    });
    let detail = match id {
        // Skip an id the summary already carries so the hint stays short.
        Some(id) if !summary.contains(id) => format!("{summary} [{id}]"),
        _ => summary.clone(),
    };
    let detail = clip_detail(&detail);
    // An idempotent edge re-wire succeeds without changing anything; say so
    // instead of claiming a write that did not happen.
    let prefix = if detail.contains("already exists") {
        "no change: "
    } else {
        ""
    };
    Some(format!(
        "Persisted ({prefix}{detail}). Do not call get*/list*/read_file to re-verify unless recovering from an error."
    ))
}

/// One executable backend tool.
pub trait ToolHandler: Send + Sync {
    /// The tool's one advertised schema and description.
    fn spec(&self) -> ToolSpec;

    /// Executes one already-validated call.
    fn execute(&self, call: &ToolCall) -> ToolResult;
}

struct LegacyHandler {
    spec: ToolSpec,
    tool: Box<dyn Tool>,
}

impl ToolHandler for LegacyHandler {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        self.tool.execute(call)
    }
}

struct RegisteredTool {
    spec: ToolSpec,
    handler: Option<Box<dyn ToolHandler>>,
    origin: ToolOrigin,
    visible: bool,
}

/// Ordered registry: one spec per name, one optional handler per spec.
#[derive(Default)]
pub struct ToolRegistry {
    entries: Vec<RegisteredTool>,
}

impl ToolRegistry {
    /// Empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a legacy adapter. A catalog spec with the same name wins so the
    /// model sees the richer schema.
    pub fn register(&mut self, tool: Box<dyn Tool>) {
        let fallback = tool.spec();
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| entry.spec.name == fallback.name)
        {
            let spec = entry.spec.clone();
            entry.handler = Some(Box::new(LegacyHandler { spec, tool }));
            return;
        }
        self.entries.push(RegisteredTool {
            spec: fallback.clone(),
            handler: Some(Box::new(LegacyHandler {
                spec: fallback.clone(),
                tool,
            })),
            origin: ToolOrigin::for_name(&fallback.name),
            visible: false,
        });
    }

    /// Register an explicit handler with its authoritative spec.
    pub fn register_handler(&mut self, spec: ToolSpec, handler: Box<dyn ToolHandler>) {
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| entry.spec.name == spec.name)
        {
            entry.spec = spec;
            entry.handler = Some(handler);
            return;
        }
        let origin = ToolOrigin::for_name(&spec.name);
        self.entries.push(RegisteredTool {
            spec,
            handler: Some(handler),
            origin,
            visible: false,
        });
    }

    /// Advertise a tool the server does not execute (frontend-owned in Wave 1).
    pub fn register_spec(&mut self, spec: ToolSpec) {
        if self.contains(&spec.name) {
            return;
        }
        let origin = ToolOrigin::for_name(&spec.name);
        self.entries.push(RegisteredTool {
            spec,
            handler: None,
            origin,
            visible: false,
        });
    }

    /// Attach an executor while keeping the catalog spec byte-identical.
    pub fn register_executor(&mut self, name: &str, handler: Box<dyn ToolHandler>) -> bool {
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| entry.spec.name == name)
        {
            entry.handler = Some(handler);
            return true;
        }
        false
    }

    /// Attach a browser-executed handler and mark its origin frontend, even when
    /// the tool name has no `ui.`/`app.` prefix (`workspace.applyFix`, terminal verbs).
    pub fn register_frontend_executor(
        &mut self,
        name: &str,
        handler: Box<dyn ToolHandler>,
    ) -> bool {
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| entry.spec.name == name)
        {
            entry.handler = Some(handler);
            entry.origin = ToolOrigin::Frontend;
            return true;
        }
        false
    }

    /// All specs in registration order (the single schema source).
    pub fn specs(&self) -> Vec<ToolSpec> {
        self.entries
            .iter()
            .map(|entry| entry.spec.clone())
            .collect()
    }

    /// Specs currently visible to the model for this turn.
    pub fn visible_specs(&self) -> Vec<ToolSpec> {
        self.entries
            .iter()
            .filter(|entry| entry.visible)
            .map(|entry| entry.spec.clone())
            .collect()
    }

    /// Returns one spec by name.
    pub fn spec(&self, name: &str) -> Option<&ToolSpec> {
        self.entries
            .iter()
            .find(|entry| entry.spec.name == name)
            .map(|entry| &entry.spec)
    }

    /// True when the registry knows the name (executable or deferred).
    pub fn contains(&self, name: &str) -> bool {
        self.entries.iter().any(|entry| entry.spec.name == name)
    }

    /// True when this process owns execution for the name.
    pub fn is_executable(&self, name: &str) -> bool {
        self.entries
            .iter()
            .any(|entry| entry.spec.name == name && entry.handler.is_some())
    }

    /// Execution origin for a known tool.
    pub fn origin(&self, name: &str) -> Option<ToolOrigin> {
        self.entries
            .iter()
            .find(|entry| entry.spec.name == name)
            .map(|entry| entry.origin)
    }

    /// Make a spec visible for the current turn.
    pub fn advertise(&mut self, name: &str) -> bool {
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| entry.spec.name == name)
        {
            entry.visible = true;
            return true;
        }
        false
    }

    /// True when a spec is visible in the current turn.
    pub fn is_visible(&self, name: &str) -> bool {
        self.entries
            .iter()
            .any(|entry| entry.spec.name == name && entry.visible)
    }

    /// Executes a known backend handler, or returns a failed result.
    pub fn execute(&self, call: &ToolCall) -> ToolResult {
        match self
            .entries
            .iter()
            .find(|entry| entry.spec.name == call.name)
            .and_then(|entry| entry.handler.as_ref())
        {
            Some(handler) => handler.execute(call),
            None => ToolResult::failed(format!("tool is not server-executable: {}", call.name)),
        }
    }

    /// Number of registered names.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when nothing is registered.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Event hooks the controller supplies so permission prompts stay visible.
pub trait DispatchObserver {
    /// Called after validation and before a permission decision is requested.
    fn permission_asked(&mut self, call: &ToolCall);
    /// Called after the user answers a permission prompt.
    fn permission_replied(&mut self, call: &ToolCall, reply: &str, feedback: Option<&str>);
    /// Called immediately before the handler runs.
    fn action_started(&mut self, call: &ToolCall);
}

/// Observer for tests and headless callers.
#[derive(Default)]
pub struct NoopObserver;

impl DispatchObserver for NoopObserver {
    fn permission_asked(&mut self, _call: &ToolCall) {}
    fn permission_replied(&mut self, _call: &ToolCall, _reply: &str, _feedback: Option<&str>) {}
    fn action_started(&mut self, _call: &ToolCall) {}
}

/// The one backend execution path.
pub struct ToolDispatcher<'a> {
    registry: &'a ToolRegistry,
    gate: &'a mut dyn PermissionGate,
    observer: &'a mut dyn DispatchObserver,
    spill_scope: String,
}

impl<'a> ToolDispatcher<'a> {
    /// Build a dispatcher for one controller step.
    pub fn new(
        registry: &'a ToolRegistry,
        gate: &'a mut dyn PermissionGate,
        observer: &'a mut dyn DispatchObserver,
    ) -> Self {
        Self {
            registry,
            gate,
            observer,
            spill_scope: "unscoped".to_owned(),
        }
    }

    /// Route oversized observation payloads into one execution scope's spill folder.
    pub fn with_scope(mut self, scope_id: impl Into<String>) -> Self {
        self.spill_scope = scope_id.into();
        self
    }

    /// Validates one known tool call against its advertised schema.
    fn validate_call(&self, call: &ToolCall) -> Result<(), ToolObservation> {
        if !self.registry.contains(&call.name) {
            return Err(ToolObservation::failed(
                call,
                "not_found",
                format!("unknown tool `{}`", call.name),
            ));
        }
        let Some(spec) = self.registry.spec(&call.name) else {
            return Err(ToolObservation::failed(
                call,
                "not_found",
                format!("unknown tool `{}`", call.name),
            ));
        };
        if let Err(error) = validate_arguments(spec, &call.args) {
            let hint = expected_shape(&call.name, &call.args)
                .map(|shape| format!("; expected {shape}"))
                .unwrap_or_default();
            return Err(ToolObservation::failed(
                call,
                "validation",
                format!("{}: {error}{hint}", call.name),
            ));
        }
        Ok(())
    }

    /// Applies the permission gate and reports its lifecycle to the observer.
    fn authorize_permission(&mut self, call: &ToolCall) -> Result<(), ToolObservation> {
        match self.gate.check(call) {
            Effect::Allow => {}
            Effect::Deny => {
                return Err(ToolObservation::failed(
                    call,
                    "permission",
                    format!("permission denied: {}", call.name),
                ));
            }
            Effect::Ask => {
                self.observer.permission_asked(call);
                match self.gate.ask(call) {
                    PermissionReply::Once => {
                        self.observer.permission_replied(call, "once", None);
                    }
                    PermissionReply::Always => {
                        self.observer.permission_replied(call, "always", None);
                        self.gate.remember(call);
                    }
                    PermissionReply::Reject(feedback) => {
                        self.observer
                            .permission_replied(call, "reject", feedback.as_deref());
                        let message = feedback
                            .filter(|text| !text.trim().is_empty())
                            .unwrap_or_else(|| "permission rejected".to_owned());
                        return Err(ToolObservation::failed(call, "permission", message));
                    }
                }
            }
        }
        Ok(())
    }

    /// Validate and authorize a tool executed outside the dispatcher's own call
    /// path (for example the outer `flow.run` call whose steps re-enter dispatch).
    pub fn authorize_custom(&mut self, call: &ToolCall) -> Result<(), ToolObservation> {
        self.validate_call(call)?;
        self.authorize_permission(call)
    }

    /// Validate, authorize, execute and normalize exactly one call.
    pub fn dispatch(&mut self, call: &ToolCall) -> ToolObservation {
        if let Err(observation) = self.validate_call(call) {
            return observation;
        }
        if !self.registry.is_executable(&call.name) {
            return ToolObservation::failed(
                call,
                "not_executable",
                format!("tool is not server-executable: {}", call.name),
            );
        }
        if let Err(observation) = self.authorize_permission(call) {
            return observation;
        }

        self.observer.action_started(call);
        let started = Instant::now();
        let result = self.registry.execute(call);
        let source = self
            .registry
            .origin(&call.name)
            .unwrap_or(ToolOrigin::Backend);
        ToolObservation::from_result_in_scope(
            call,
            result,
            started.elapsed(),
            source,
            &self.spill_scope,
        )
    }
}

/// A typed, schema-owning `todo_write` handler.
pub struct TodoWriteHandler;

#[allow(dead_code)]
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
enum TodoStatus {
    Pending,
    InProgress,
    Completed,
}

#[allow(dead_code)]
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TodoTaskInput {
    id: String,
    title: String,
    status: TodoStatus,
}

#[allow(dead_code)]
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TodoWriteArgs {
    tasks: Vec<TodoTaskInput>,
}

/// Typed schema for `todo_write`.
pub fn todo_write_spec() -> ToolSpec {
    typed_schema::<TodoWriteArgs>(
        "todo_write",
        "Replace the task list for this turn. Mark each task pending, in_progress or completed.",
    )
}

impl ToolHandler for TodoWriteHandler {
    fn spec(&self) -> ToolSpec {
        todo_write_spec()
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        match crate::controller::parse_tasks(&call.args) {
            Ok(tasks) => {
                let done = tasks
                    .iter()
                    .filter(|task| task.status == "completed")
                    .count();
                ToolResult::done(
                    format!("Tasks  {done}/{}", tasks.len()),
                    json!({ "tasks": tasks }),
                )
            }
            Err(error) => ToolResult::failed(error),
        }
    }
}

/// Progressive discovery over the registry's one schema list.
pub struct DiscoverHandler {
    specs: Vec<ToolSpec>,
}

impl DiscoverHandler {
    /// Snapshot the registry specs so discovery never needs a second catalog.
    pub fn new(specs: Vec<ToolSpec>) -> Self {
        Self { specs }
    }
}

impl ToolHandler for DiscoverHandler {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "tools.discover",
            "Load the full JSON Schema for named tools into this turn before calling them. Batch every name you need in one call; already-loaded names are skipped.",
            &[("tools", "array", true)],
        )
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let mut names: Vec<String> = Vec::new();
        match call.args.get("tools") {
            Some(Value::Array(items)) => {
                names.extend(items.iter().filter_map(Value::as_str).map(str::to_owned));
            }
            Some(Value::String(name)) => names.push(name.clone()),
            _ => {}
        }
        if let Some(name) = call.args.get("tool").and_then(Value::as_str) {
            names.push(name.to_owned());
        }
        names.sort();
        names.dedup();
        let known: Vec<String> = self.specs.iter().map(|spec| spec.name.clone()).collect();
        let mut found = Vec::new();
        let mut missing = Vec::new();
        for name in names {
            // Hosts spell the same tool several ways; advertise the canonical schema.
            let canonical = resolve_tool_name(&name, &known).unwrap_or(name);
            let Some(spec) = self.specs.iter().find(|spec| spec.name == canonical) else {
                missing.push(canonical);
                continue;
            };
            if found.iter().any(|entry: &Value| entry["name"] == spec.name) {
                continue;
            }
            found.push(json!({
                "name": spec.name,
                "description": spec.description,
                "parameters": spec.parameters,
            }));
        }
        ToolResult::done(
            format!("loaded {} tool schema(s)", found.len()),
            json!({ "tools": found, "missing": missing }),
        )
    }
}

// ---------------------------------------------------------------------------
// Typed blueprint schemas (schemars is the one source for nested items)
// ---------------------------------------------------------------------------

#[allow(dead_code)]
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BlueprintSchemaInput {
    #[serde(default)]
    id: Option<String>,
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    fields: Vec<BlueprintFieldInput>,
    #[serde(default)]
    relations: Vec<BlueprintRelationInput>,
}

#[allow(dead_code)]
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BlueprintFieldInput {
    #[serde(default)]
    id: Option<String>,
    name: String,
    #[serde(rename = "fieldType", alias = "type")]
    field_type: String,
    #[serde(default)]
    required: bool,
    #[serde(default)]
    constraints: Map<String, Value>,
}

#[allow(dead_code)]
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BlueprintRelationInput {
    #[serde(default)]
    id: Option<String>,
    kind: String,
    target_schema_id: String,
    /// Local foreign-key field binding such as `guestId`.
    #[serde(default)]
    source_field: Option<String>,
    /// Deprecated alias of `sourceField`; send only one of the two.
    #[serde(default)]
    field: Option<String>,
    #[serde(default)]
    label: Option<String>,
}

#[allow(dead_code)]
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UpsertSchemaArgs {
    schema: BlueprintSchemaInput,
}

#[allow(dead_code)]
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BlueprintDraftInput {
    #[serde(default)]
    id: Option<String>,
    name: String,
    /// Freeform role such as `function`, `controller`, `service` or `handler`.
    kind: String,
    #[serde(default)]
    module: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    inputs: Vec<BlueprintDraftInputRow>,
    #[serde(default)]
    steps: Vec<BlueprintDraftStep>,
    #[serde(default)]
    returns: Option<String>,
    #[serde(default)]
    errors: Vec<String>,
    #[serde(default)]
    edges: Vec<BlueprintDraftEdge>,
}

#[allow(dead_code)]
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BlueprintDraftInputRow {
    #[serde(default)]
    id: Option<String>,
    name: String,
    #[serde(rename = "fieldType", alias = "type")]
    field_type: String,
    #[serde(default)]
    required: bool,
    #[serde(default)]
    default: Option<String>,
}

#[allow(dead_code)]
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BlueprintDraftStep {
    #[serde(default)]
    id: Option<String>,
    title: String,
    #[serde(default)]
    detail: Option<String>,
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    language: Option<String>,
}

#[allow(dead_code)]
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BlueprintDraftEdge {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    fn_id: Option<String>,
    #[serde(default)]
    target_kind: Option<String>,
    #[serde(default)]
    target_id: Option<String>,
    #[serde(default)]
    target_schema_id: Option<String>,
    #[serde(default)]
    target_draft_id: Option<String>,
    kind: String,
    #[serde(default)]
    label: Option<String>,
}

/// Typed arguments for `workspace.invokeFn`, including stateful method sequences.
#[allow(dead_code)]
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct InvokeFnArgs {
    fn_id: String,
    #[serde(default)]
    args: BTreeMap<String, Value>,
    #[serde(default)]
    class_name: Option<String>,
    #[serde(default)]
    receiver_args: BTreeMap<String, Value>,
    #[serde(default)]
    live: Option<bool>,
    #[serde(default)]
    calls: Vec<InvokeCallInput>,
}

#[allow(dead_code)]
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct InvokeCallInput {
    method: String,
    #[serde(default)]
    args: BTreeMap<String, Value>,
}

#[allow(dead_code)]
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UpsertDraftArgs {
    draft: BlueprintDraftInput,
}

fn inline_schema_refs(value: &mut Value, defs: &Map<String, Value>) {
    if let Some(object) = value.as_object_mut() {
        if let Some(reference) = object.get("$ref").and_then(Value::as_str) {
            if let Some(name) = reference
                .strip_prefix("#/$defs/")
                .or_else(|| reference.strip_prefix("#/definitions/"))
            {
                if let Some(target) = defs.get(name).cloned() {
                    *value = target;
                    inline_schema_refs(value, defs);
                    return;
                }
            }
        }
        for child in object.values_mut() {
            inline_schema_refs(child, defs);
        }
    } else if let Some(array) = value.as_array_mut() {
        for child in array {
            inline_schema_refs(child, defs);
        }
    }
}

pub(crate) fn typed_schema<T: schemars::JsonSchema>(name: &str, description: &str) -> ToolSpec {
    let mut schema = serde_json::to_value(schema_for!(T)).unwrap_or(Value::Null);
    let defs = schema
        .get("$defs")
        .or_else(|| schema.get("definitions"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    inline_schema_refs(&mut schema, &defs);
    if let Some(object) = schema.as_object_mut() {
        object.remove("$defs");
        object.remove("definitions");
        object.remove("$schema");
        object.remove("title");
    }
    ToolSpec {
        name: name.to_owned(),
        description: description.to_owned(),
        parameters: schema,
    }
}

/// Typed schema for `blueprint.upsertSchema`; relation items are no longer bare objects.
pub fn upsert_schema_spec() -> ToolSpec {
    typed_schema::<UpsertSchemaArgs>(
        "blueprint.upsertSchema",
        "Create or update a schema. Fields use name/fieldType/required/constraints; relations use kind/targetSchemaId/sourceField (field is a deprecated alias)/label.",
    )
}

/// Typed schema for `blueprint.upsertDraft`.
pub fn upsert_draft_spec() -> ToolSpec {
    typed_schema::<UpsertDraftArgs>(
        "blueprint.upsertDraft",
        "Create or update a function draft. Required: name and kind (function, controller, service or handler). Inputs, steps and edges are typed; edges target schemas or peer drafts.",
    )
}

/// Required skeleton for a tool's most commonly omitted object field.
///
/// The dispatcher and the handler that owns the field quote the same text, so
/// the model sees one shape instead of two slightly different guesses.
pub fn expected_shape(name: &str, args: &Value) -> Option<&'static str> {
    match name {
        "blueprint.upsertDraft" if args.get("draft").is_none() => {
            Some(r#"{"draft":{"name":"...","kind":"..."}}"#)
        }
        _ => None,
    }
}

/// Typed schema for `workspace.invokeFn`, including stateful method sequences.
pub fn invoke_fn_spec() -> ToolSpec {
    typed_schema::<InvokeFnArgs>(
        "workspace.invokeFn",
        "Invoke one function, or instantiate a class once and run a stateful method sequence; args and receiverArgs are objects keyed by parameter name.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::permission::AllowAll;

    struct Echo {
        spec: ToolSpec,
        result: ToolResult,
    }

    impl ToolHandler for Echo {
        fn spec(&self) -> ToolSpec {
            self.spec.clone()
        }

        fn execute(&self, _call: &ToolCall) -> ToolResult {
            self.result.clone()
        }
    }

    fn registry_with(spec: ToolSpec, handler: impl ToolHandler + 'static) -> ToolRegistry {
        let mut registry = ToolRegistry::new();
        registry.register_spec(spec.clone());
        registry.register_handler(spec, Box::new(handler));
        if let Some(name) = registry.specs().last().map(|spec| spec.name.clone()) {
            registry.advertise(&name);
        }
        registry
    }

    #[test]
    fn dispatcher_validates_nested_relations_before_execution() {
        let spec = upsert_schema_spec();
        let registry = registry_with(
            spec,
            Echo {
                spec: upsert_schema_spec(),
                result: ToolResult::done("created", json!({})),
            },
        );
        let mut gate = AllowAll;
        let mut observer = NoopObserver;
        let call = ToolCall {
            id: "call-1".to_owned(),
            name: "blueprint.upsertSchema".to_owned(),
            args: json!({
                "schema": {
                    "name": "Reservation",
                    "relations": [{ "kind": "belongsTo" }]
                }
            }),
        };
        let observation = ToolDispatcher::new(&registry, &mut gate, &mut observer).dispatch(&call);
        assert!(!observation.ok);
        assert_eq!(observation.error.as_ref().unwrap().kind, "validation");
        assert!(observation.summary.contains("targetSchemaId"));
    }

    #[test]
    fn observations_are_bounded_before_the_model_sees_them() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let scope = format!("tool-test-{}-{stamp}", std::process::id());
        let call = ToolCall {
            id: "call-big".to_owned(),
            name: "workspace.read_file".to_owned(),
            args: json!({}),
        };
        let big = format!("{}END", "x".repeat(MAX_OBSERVATION_CHARS + 100));
        let observation = ToolObservation::from_result_in_scope(
            &call,
            ToolResult::done("read", json!({ "text": big })),
            Duration::from_millis(1),
            ToolOrigin::Backend,
            &scope,
        );
        assert!(observation.metadata["truncated"].as_bool().unwrap_or(false));
        assert_eq!(observation.data["truncated"], true);
        assert!(observation.data["fullChars"].as_u64().unwrap_or(0) > MAX_OBSERVATION_CHARS as u64);
        assert_eq!(observation.data["totalLines"], 1);
        let spill_path = observation.data["spillPath"].as_str().expect("spill path");
        let spilled = std::fs::read_to_string(spill_path).expect("spill file");
        assert!(spilled.contains("END"));
        assert!(spilled.chars().count() > MAX_OBSERVATION_CHARS);
        assert_eq!(
            observation.data["headPreview"]
                .as_str()
                .unwrap_or_default()
                .chars()
                .count(),
            spill::HEAD_PREVIEW_CHARS
        );
        assert_eq!(
            observation.data["tailPreview"]
                .as_str()
                .unwrap_or_default()
                .chars()
                .count(),
            spill::TAIL_PREVIEW_CHARS
        );
        assert!(spill::HEAD_PREVIEW_CHARS + spill::TAIL_PREVIEW_CHARS < MAX_OBSERVATION_CHARS);
        assert!(observation.data["hint"]
            .as_str()
            .unwrap_or_default()
            .contains("workspace.read_file"));
        assert!(observation.data["hint"]
            .as_str()
            .unwrap_or_default()
            .contains("spillPath"));
        assert_eq!(
            observation.metadata["spillPath"]
                .as_str()
                .unwrap_or_default(),
            spill_path
        );
        let _ = spill::remove_scope_dir(&scope);
    }

    #[test]
    fn oversized_text_content_is_spilled_complete_with_metadata() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let scope = format!("tool-text-{}-{stamp}", std::process::id());
        let call = ToolCall {
            id: "call-text".to_owned(),
            name: "echo".to_owned(),
            args: json!({}),
        };
        let text = format!("HEAD\n{}\nTAIL", "y".repeat(MAX_OBSERVATION_CHARS + 50));
        let result =
            ToolResult::done("echo", json!({})).with_content(vec![ToolContent::Text(text.clone())]);
        let observation = ToolObservation::from_result_in_scope(
            &call,
            result,
            Duration::from_millis(1),
            ToolOrigin::Backend,
            &scope,
        );
        let spill_path = observation.metadata["spillPath"]
            .as_str()
            .expect("text spill path");
        assert_eq!(std::fs::read_to_string(spill_path).expect("spill"), text);
        match &observation.content[0] {
            ToolContent::Text(meta) => {
                let value: Value = serde_json::from_str(meta).expect("metadata json");
                assert_eq!(value["truncated"], true);
                assert_eq!(value["spillPath"].as_str(), Some(spill_path));
                assert_eq!(value["totalLines"], 3);
            }
            other => panic!("expected metadata text content, got {other:?}"),
        }
        let _ = spill::remove_scope_dir(&scope);
    }

    #[test]
    fn dispatcher_emits_one_observation_and_runs_a_valid_call() {
        let registry = registry_with(
            ToolSpec::object("echo", "Echo", &[("text", "string", true)]),
            Echo {
                spec: ToolSpec::object("echo", "Echo", &[("text", "string", true)]),
                result: ToolResult::done("echoed", json!({ "text": "hi" })),
            },
        );
        let mut gate = AllowAll;
        let mut observer = NoopObserver;
        let call = ToolCall {
            id: "call-2".to_owned(),
            name: "echo".to_owned(),
            args: json!({ "text": "hi" }),
        };
        let observation = ToolDispatcher::new(&registry, &mut gate, &mut observer).dispatch(&call);
        assert!(observation.ok);
        assert_eq!(observation.call_id, "call-2");
        assert_eq!(observation.source, ToolOrigin::Backend);
        assert_eq!(observation.data["text"], "hi");
        assert!(observation.metadata.get("truncated").is_none());
        assert!(observation.metadata.get("spillPath").is_none());
    }

    #[test]
    fn dispatcher_denial_is_a_structured_observation() {
        struct Deny;
        impl PermissionGate for Deny {
            fn check(&self, _call: &ToolCall) -> Effect {
                Effect::Deny
            }
            fn ask(&mut self, _call: &ToolCall) -> PermissionReply {
                PermissionReply::Reject(None)
            }
            fn remember(&mut self, _call: &ToolCall) {}
        }
        let registry = registry_with(
            ToolSpec::object("echo", "Echo", &[]),
            Echo {
                spec: ToolSpec::object("echo", "Echo", &[]),
                result: ToolResult::done("should not run", json!({})),
            },
        );
        let mut gate = Deny;
        let mut observer = NoopObserver;
        let call = ToolCall {
            id: "call-3".to_owned(),
            name: "echo".to_owned(),
            args: json!({}),
        };
        let observation = ToolDispatcher::new(&registry, &mut gate, &mut observer).dispatch(&call);
        assert!(!observation.ok);
        assert_eq!(observation.error.unwrap().kind, "permission");
    }

    #[test]
    fn typed_invoke_schema_accepts_stateful_sequences_and_rejects_malformed_rows() {
        let spec = invoke_fn_spec();
        assert_eq!(
            spec.parameters["properties"]["args"]["type"],
            json!("object")
        );
        assert_eq!(
            spec.parameters["properties"]["receiverArgs"]["type"],
            json!("object")
        );
        assert_eq!(
            spec.parameters["properties"]["calls"]["items"]["properties"]["method"]["type"],
            json!("string")
        );
        assert!(validate_arguments(
            &spec,
            &json!({
                "fnId": "Svc.checkIn",
                "className": "Svc",
                "receiverArgs": { "guestId": "g1" },
                "calls": [
                    { "method": "checkIn", "args": { "room": "101" } },
                    { "method": "total" }
                ],
                "live": true
            })
        )
        .is_ok());
        assert!(validate_arguments(&spec, &json!({ "className": "Svc" }))
            .unwrap_err()
            .contains("fnId"));
        assert!(validate_arguments(&spec, &json!({ "fnId": "x", "args": "not-object" })).is_err());
        assert!(validate_arguments(
            &spec,
            &json!({ "fnId": "x", "calls": [{ "args": { "x": 1 } }] })
        )
        .unwrap_err()
        .contains("method"));
    }

    #[test]
    fn typed_blueprint_schema_requires_relation_targets() {
        let spec = upsert_schema_spec();
        assert_eq!(
            spec.parameters["properties"]["schema"]["properties"]["relations"]["items"]["required"]
                [1],
            "targetSchemaId"
        );
        assert!(validate_arguments(
            &spec,
            &json!({ "schema": { "name": "X", "relations": [{ "kind": "hasOne" }] } })
        )
        .unwrap_err()
        .contains("targetSchemaId"));
    }

    fn observe(name: &str, args: Value, result: ToolResult) -> ToolObservation {
        ToolObservation::from_result(
            &ToolCall {
                id: format!("call-{name}"),
                name: name.to_owned(),
                args,
            },
            result,
            Duration::from_millis(1),
            ToolOrigin::Backend,
        )
    }

    fn text_content(observation: &ToolObservation) -> Vec<&str> {
        observation
            .content
            .iter()
            .filter_map(|part| match part {
                ToolContent::Text(text) => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn persisted_hint_is_attached_once_to_a_successful_mutation() {
        let observation = observe(
            "blueprint.upsertSchema",
            json!({ "schema": { "name": "Room" } }),
            ToolResult::done("saved schema Room", json!({ "schemaId": "sch_room" })),
        );
        let texts = text_content(&observation);
        assert_eq!(texts.len(), 1);
        assert_eq!(
            texts[0],
            "Persisted (saved schema Room [sch_room]). Do not call get*/list*/read_file to re-verify unless recovering from an error."
        );
        // The UI row stays the tool summary; only the model channel grows.
        assert_eq!(observation.summary, "saved schema Room");
    }

    #[test]
    fn persisted_hint_is_absent_for_read_only_failed_and_simulated_calls() {
        let read = observe(
            "workspace.read_file",
            json!({ "path": "src/app.ts" }),
            ToolResult::done("read src/app.ts", json!({ "path": "src/app.ts" })),
        );
        assert!(text_content(&read).is_empty());
        let failed = observe(
            "blueprint.upsertSchema",
            json!({}),
            ToolResult::failed("invalid schema"),
        );
        assert!(text_content(&failed).is_empty());
        let simulated = observe(
            "blueprint.upsertSchema",
            json!({}),
            ToolResult::simulated("would save", json!({})),
        );
        assert!(text_content(&simulated).is_empty());
    }

    #[test]
    fn persisted_hint_is_absent_for_a_generate_code_dry_run() {
        let dry = observe(
            "workspace.generateCode",
            json!({ "dryRun": true }),
            ToolResult::done("would write 2 files", json!({})),
        );
        assert!(text_content(&dry).is_empty());
        let write = observe(
            "workspace.generateCode",
            json!({ "dryRun": false }),
            ToolResult::done("wrote 2 files", json!({})),
        );
        assert_eq!(text_content(&write).len(), 1);
    }

    #[test]
    fn a_schema_upsert_transcript_ends_with_the_persisted_line() {
        let observation = observe(
            "blueprint.upsertSchema",
            json!({ "schema": { "name": "Room" } }),
            ToolResult::done("saved schema Room", json!({ "schemaId": "sch_room" })),
        );
        let texts = text_content(&observation);
        let text = texts[0];
        assert!(
            observation
                .transcript()
                .ends_with(&format!("| text={text}")),
            "{}",
            observation.transcript()
        );
    }

    #[test]
    fn an_idempotent_edge_wire_is_reported_as_no_change() {
        let observation = observe(
            "blueprint.wireEdge",
            json!({ "fnId": "fn_a", "kind": "calls", "targetDraftId": "fn_b" }),
            ToolResult::done("the edge already exists", json!({ "edgeId": "edge_1" })),
        );
        assert_eq!(
            text_content(&observation),
            vec!["Persisted (no change: the edge already exists [edge_1]). Do not call get*/list*/read_file to re-verify unless recovering from an error."]
        );
        assert!(observation.ok);
    }

    #[test]
    fn mcp_content_channel_carries_the_persisted_text() {
        // `mcp_bridge::observation_json` maps every `ToolContent::Text` into
        // `content[]` and embeds the transcript in its text block.
        let observation = observe(
            "workspace.write_file",
            json!({ "path": "src/app.ts", "content": "x" }),
            ToolResult::done("wrote src/app.ts", json!({ "path": "src/app.ts" })),
        );
        let texts = text_content(&observation);
        assert_eq!(texts.len(), 1);
        assert!(texts[0].starts_with("Persisted (wrote src/app.ts)"));
        assert!(observation.transcript().contains(texts[0]));
    }

    #[test]
    fn an_upsert_draft_without_draft_names_the_expected_shape() {
        let spec = upsert_draft_spec();
        let registry = registry_with(
            spec.clone(),
            Echo {
                spec,
                result: ToolResult::done("unused", json!({})),
            },
        );
        let mut gate = AllowAll;
        let mut observer = NoopObserver;
        let observation =
            ToolDispatcher::new(&registry, &mut gate, &mut observer).dispatch(&ToolCall {
                id: "call-draft".to_owned(),
                name: "blueprint.upsertDraft".to_owned(),
                args: json!({}),
            });
        assert!(!observation.ok);
        assert_eq!(observation.error.as_ref().unwrap().kind, "validation");
        assert_eq!(
            observation.summary,
            r#"blueprint.upsertDraft: missing required field `draft`; expected {"draft":{"name":"...","kind":"..."}}"#
        );
        assert!(!observation.summary.contains('\n'));
    }

    #[test]
    fn the_relation_field_alias_is_marked_deprecated() {
        let spec = upsert_schema_spec();
        let field = &spec.parameters["properties"]["schema"]["properties"]["relations"]["items"]
            ["properties"]["field"];
        let description = field["description"].as_str().unwrap_or("");
        assert!(description.contains("Deprecated alias"), "{description}");
    }

    #[derive(Default)]
    struct TraceObserver {
        events: Vec<String>,
    }

    impl DispatchObserver for TraceObserver {
        fn permission_asked(&mut self, call: &ToolCall) {
            self.events.push(format!("asked:{}", call.name));
        }
        fn permission_replied(&mut self, call: &ToolCall, reply: &str, _feedback: Option<&str>) {
            self.events.push(format!("replied:{}:{reply}", call.name));
        }
        fn action_started(&mut self, call: &ToolCall) {
            self.events.push(format!("started:{}", call.name));
        }
    }

    struct Canned {
        spec: ToolSpec,
        summary: &'static str,
        data: Value,
    }

    impl ToolHandler for Canned {
        fn spec(&self) -> ToolSpec {
            self.spec.clone()
        }
        fn execute(&self, _call: &ToolCall) -> ToolResult {
            ToolResult::done(self.summary, self.data.clone())
        }
    }

    #[test]
    fn wave1_golden_execution_traces_for_the_six_tools() {
        let mut registry = ToolRegistry::new();
        for (spec, summary, data) in [
            (
                ToolSpec::object("app.navigate", "Navigate", &[("view", "string", true)]),
                "app.navigate acknowledged",
                json!({ "snapshot": { "view": "node" } }),
            ),
            (
                upsert_schema_spec(),
                "Saved schema room",
                json!({ "schemaId": "sch_room" }),
            ),
            (
                ToolSpec::object("terminal.run", "Run", &[("command", "string", true)]),
                "terminal finished",
                json!({ "exitCode": 0 }),
            ),
        ] {
            registry.register_spec(spec.clone());
            registry.register_handler(
                spec,
                Box::new(Canned {
                    spec: ToolSpec::object("unused", "unused", &[]),
                    summary,
                    data,
                }),
            );
        }
        registry.register_spec(upsert_schema_spec());
        registry.register_spec(ToolSpec::object(
            "ui.selectBlock",
            "Select",
            &[("id", "string", true)],
        ));
        registry.register_spec(ToolSpec::object(
            "workspace.applyFix",
            "Fix",
            &[("findingId", "string", true)],
        ));
        let todo_spec = todo_write_spec();
        registry.register_handler(todo_spec.clone(), Box::new(TodoWriteHandler));

        let mut gate = AllowAll;
        let mut observer = TraceObserver::default();
        let mut dispatch = |name: &str, args: Value| {
            ToolDispatcher::new(&registry, &mut gate, &mut observer).dispatch(&ToolCall {
                id: format!("call-{name}"),
                name: name.to_owned(),
                args,
            })
        };

        let navigate = dispatch("app.navigate", json!({ "view": "node" }));
        assert!(navigate.ok);
        assert_eq!(navigate.source, ToolOrigin::Frontend);
        assert_eq!(navigate.summary, "app.navigate acknowledged");

        let select = dispatch("ui.selectBlock", json!({ "id": "draft:fn_a" }));
        assert!(!select.ok);
        assert_eq!(select.error.unwrap().kind, "not_executable");

        let upsert = dispatch(
            "blueprint.upsertSchema",
            json!({ "schema": { "name": "Room", "relations": [{ "kind": "hasOne" }] } }),
        );
        assert!(!upsert.ok);
        assert_eq!(upsert.error.unwrap().kind, "validation");

        let apply = dispatch("workspace.applyFix", json!({ "findingId": "finding-1" }));
        assert!(!apply.ok);
        assert_eq!(apply.error.unwrap().kind, "not_executable");

        let terminal = dispatch("terminal.run", json!({ "command": "echo wave1" }));
        assert!(terminal.ok);
        assert_eq!(terminal.source, ToolOrigin::Backend);

        let todo = dispatch(
            "todo_write",
            json!({ "tasks": [{ "id": "t1", "title": "One", "status": "pending" }] }),
        );
        assert!(todo.ok);
        assert_eq!(todo.data["tasks"][0]["id"], "t1");
        assert!(observer
            .events
            .iter()
            .any(|event| event == "started:todo_write"));
    }

    #[test]
    fn discovery_resolves_tool_name_aliases_without_duplicating_schemas() {
        let handler = DiscoverHandler::new(vec![
            ToolSpec::object("blueprint.upsertSchema", "schema", &[]),
            ToolSpec::object("blueprint.upsertDraft", "draft", &[]),
        ]);
        let call = ToolCall {
            id: "call-1".to_owned(),
            name: "tools.discover".to_owned(),
            args: json!({ "tools": [
                "blueprint.upsertSchema",
                "fnscope_blueprint_upsertSchema",
                "fnscope_upsertDraft",
                "no.such.tool"
            ] }),
        };
        let result = handler.execute(&call);
        assert!(result.ok);
        let names: Vec<&str> = result.data["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|tool| tool["name"].as_str())
            .collect();
        assert_eq!(
            names,
            vec!["blueprint.upsertSchema", "blueprint.upsertDraft"]
        );
        assert_eq!(result.data["missing"], json!(["no.such.tool"]));
    }
}

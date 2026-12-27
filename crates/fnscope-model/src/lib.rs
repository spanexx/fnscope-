//! Shared JSON schema for fnscope manifests, enrichment caches and invoke messages.
//!
//! Every spelling in this crate is part of the locked contract in
//! `docs/contract/rust-api.md`; other crates depend on the exact serde names.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};

/// Tool tag written into every manifest so readers can reject foreign documents.
const TOOL_NAME: &str = "fnscope";

/// Schema revision written into every manifest so readers can reject old shapes.
const SCHEMA_VERSION: &str = "1.0.0";

/// Supplies the documented revision when an older manifest leaves `version` out.
fn default_version() -> String {
    SCHEMA_VERSION.to_owned()
}

/// Reports whether a value is exactly `sha256:` followed by 64 hexadecimal digits.
fn is_valid_ast_hash(value: &str) -> bool {
    match value.strip_prefix("sha256:") {
        Some(digest) => digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit()),
        None => false,
    }
}

/// Whether a function only computes from its inputs or also touches outside state.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Purity {
    /// Safe to replay during simulation because nothing outside the result changes.
    #[default]
    Pure,
    /// Needs a live environment (I/O, globals, clock) to produce a faithful result.
    SideEffect,
}

/// The role a body step plays, used to build readable traces.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum StepKind {
    /// Reaches another discovered function.
    #[default]
    Call,
    /// Chooses between alternative paths.
    Branch,
    /// Computes a value without leaving the function.
    Transform,
    /// Produces the function's returned value.
    Return,
}

/// Root document of `.fnscope/manifest.json`, holding every discovered function.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FnGraph {
    /// Identifies fnscope as the producer so consumers can detect wrong files.
    pub tool: String,
    /// Pins the JSON shape so readers can reject incompatible revisions.
    #[serde(rename = "schemaVersion")]
    pub schema_version: String,
    /// RFC3339 UTC instant of the scan, kept for deterministic cache invalidation.
    #[serde(rename = "generatedAt")]
    pub generated_at: String,
    /// Directory the scan started from, so ids and paths can be resolved later.
    #[serde(rename = "rootDir")]
    pub root_dir: String,
    /// Discovered functions; an empty root legitimately produces an empty list.
    #[serde(default)]
    pub functions: Vec<FnRecord>,
}

impl Default for FnGraph {
    fn default() -> Self {
        Self {
            tool: TOOL_NAME.to_owned(),
            schema_version: SCHEMA_VERSION.to_owned(),
            generated_at: String::new(),
            root_dir: String::new(),
            functions: Vec::new(),
        }
    }
}

impl FnGraph {
    /// Checks the invariants every consumer relies on and aggregates all faults.
    pub fn validate(&self) -> Result<(), String> {
        let mut problems: Vec<String> = Vec::new();

        if self.tool != TOOL_NAME {
            problems.push(format!(
                "tool must be \"{TOOL_NAME}\" (got {:?})",
                self.tool
            ));
        }
        if self.schema_version != SCHEMA_VERSION {
            problems.push(format!(
                "schemaVersion must be \"{SCHEMA_VERSION}\" (got {:?})",
                self.schema_version
            ));
        }

        let mut seen_function_ids: HashSet<String> = HashSet::new();
        for (index, function) in self.functions.iter().enumerate() {
            if function.id.is_empty() {
                problems.push(format!("functions[{index}].id must not be empty"));
            } else if !seen_function_ids.insert(function.id.clone()) {
                problems.push(format!(
                    "functions[{index}].id is duplicated: {:?}",
                    function.id
                ));
            }

            if !is_valid_ast_hash(&function.ast_hash) {
                problems.push(format!(
                    "functions[{index}].astHash must be \"sha256:\" plus 64 hex chars (got {:?})",
                    function.ast_hash
                ));
            }
            if function.line == 0 {
                problems.push(format!(
                    "functions[{index}].line must be >= 1 (got {})",
                    function.line
                ));
            }
            if function.module.is_empty() {
                problems.push(format!("functions[{index}].module must not be empty"));
            }
            if function.file_path.is_empty() {
                problems.push(format!("functions[{index}].filePath must not be empty"));
            }

            let mut seen_step_ids: HashSet<String> = HashSet::new();
            for (step_index, step) in function.steps.iter().enumerate() {
                if step.id.is_empty() {
                    problems.push(format!(
                        "functions[{index}].steps[{step_index}].id must not be empty"
                    ));
                } else if !seen_step_ids.insert(step.id.clone()) {
                    problems.push(format!(
                        "functions[{index}].steps[{step_index}].id is duplicated within the function: {:?}",
                        step.id
                    ));
                }
            }
        }

        if problems.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "FnGraph validation failed with {} problem(s):\n  - {}",
                problems.len(),
                problems.join("\n  - ")
            ))
        }
    }
}

/// One cross-scope pointer to a symbol: an export hop, an external call site,
/// an indirect registration or a test/boundary reference.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SymbolBreadcrumb {
    /// Project root that owns the definition.
    pub root: String,
    /// Registry scope id that owns the definition.
    pub scope_id: String,
    /// Bare symbol name.
    pub symbol: String,
    /// Definition file relative to the root.
    pub def_file: String,
    /// 1-based definition line.
    pub def_line: usize,
    /// `private`, `internal` or `exported`.
    pub visibility: String,
    /// `export`, `caller`, `indirect` or `test`.
    pub kind: String,
    /// Caller/registration file relative to its root.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caller_file: Option<String>,
    /// Registry scope id that owns the caller.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caller_scope_id: Option<String>,
    /// Absolute root that owns the caller.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caller_root: Option<String>,
    /// 1-based caller line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caller_line: Option<usize>,
    /// Enclosing function or registration name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caller_name: Option<String>,
    /// Enclosing function id when the caller is in the scanned graph.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caller_id: Option<String>,
    /// One-line source preview.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    /// Re-export chain, registration kind or boundary explanation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// True when an external trace reaches this symbol from an untrusted input.
    pub untrusted_boundary: bool,
    /// `http`, `mcp`, `cli` or `parser` when `untrusted_boundary`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub boundary_kind: Option<String>,
}

/// One aggregated `workspace.traceSymbol` answer.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SymbolTrace {
    /// Symbol that was traced.
    pub symbol: String,
    /// Definition rows with scope, file, line and visibility.
    pub definitions: Vec<SymbolBreadcrumb>,
    /// Export/re-export rows, ordered by chain depth.
    pub exports: Vec<SymbolBreadcrumb>,
    /// Out-of-scope or indirect call sites.
    pub callers: Vec<SymbolBreadcrumb>,
    /// Direct external call-site count.
    pub external: usize,
    /// Indirect/test reference count.
    pub indirect: usize,
    /// True when any caller carries an untrusted boundary.
    pub untrusted: bool,
}

impl SymbolTrace {
    /// Builds the aggregate from raw breadcrumb rows.
    pub fn from_rows(symbol: &str, rows: Vec<SymbolBreadcrumb>) -> Self {
        let mut definitions = Vec::new();
        let mut exports = Vec::new();
        let mut callers = Vec::new();
        for row in rows {
            match row.kind.as_str() {
                "export" => exports.push(row),
                "caller" | "indirect" | "test" => callers.push(row),
                _ => definitions.push(row),
            }
        }
        let external = callers.iter().filter(|row| row.kind == "caller").count();
        let indirect = callers
            .iter()
            .filter(|row| row.kind == "indirect" || row.kind == "test")
            .count();
        let untrusted = callers.iter().any(|row| row.untrusted_boundary);
        Self {
            symbol: symbol.to_owned(),
            definitions,
            exports,
            callers,
            external,
            indirect,
            untrusted,
        }
    }
}

/// One root plus its scanned graph, fed to the workspace-wide linker.
#[derive(Clone, Debug)]
pub struct BreadcrumbInput {
    /// Registry scope id.
    pub scope_id: String,
    /// Absolute project root.
    pub root: String,
    /// Graph produced by the scanner for this root.
    pub graph: FnGraph,
}

/// One discovered function with its call edges, body steps and source slice.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FnRecord {
    /// Stable file-and-name slug used as the graph-wide primary key.
    pub id: String,
    /// Bare exported name, used for name-to-id resolution during scanning.
    pub name: String,
    /// Owning module or source scope, shown in the UI and checked by validation.
    pub module: String,
    /// Owning class for a method, when the parser recorded one.
    #[serde(rename = "className", default, skip_serializing_if = "Option::is_none")]
    pub class_name: Option<String>,
    /// Source file path relative to the scan root.
    #[serde(rename = "filePath")]
    pub file_path: String,
    /// 1-based line of the declaration, so editors can jump to the function.
    pub line: usize,
    /// Digest of comment- and whitespace-normalized source for cache lookup.
    #[serde(rename = "astHash")]
    pub ast_hash: String,
    /// Function revision, defaulting to `1.0.0` for older manifests.
    #[serde(default = "default_version")]
    pub version: String,
    /// Runtime label such as `node20`, `edge` or `universal`.
    pub runtime: String,
    /// Whether simulation can safely replay this function.
    pub purity: Purity,
    /// Execution budget in milliseconds, surfaced as a warning when exceeded.
    #[serde(rename = "timeoutMs")]
    pub timeout_ms: u64,
    /// Capability names the function may need when invoked for real.
    #[serde(default)]
    pub permissions: Vec<String>,
    /// Human-readable purpose, enriched from JSDoc or a language model.
    pub description: String,
    /// Free-form JSDoc tags used for filtering in the UI.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Reverse call edges; external entrypoints carry a null `fnId`.
    #[serde(rename = "calledBy", default)]
    pub called_by: Vec<CallerRef>,
    /// Declared parameters in source order.
    #[serde(default)]
    pub parameters: Vec<Parameter>,
    /// Ordered body steps used to build invocation traces.
    #[serde(default)]
    pub steps: Vec<Step>,
    /// Shape of the value returned to callers.
    pub returns: ReturnShape,
    /// Documented or statically detected failure modes.
    #[serde(default)]
    pub errors: Vec<ErrorSpec>,
    /// Exact source slice from the first to the last byte of the function node.
    #[serde(rename = "sourceCode")]
    pub source_code: String,
}

impl Default for FnRecord {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            module: String::new(),
            class_name: None,
            file_path: String::new(),
            line: 1,
            ast_hash: String::new(),
            version: SCHEMA_VERSION.to_owned(),
            runtime: "universal".to_owned(),
            purity: Purity::Pure,
            timeout_ms: 0,
            permissions: Vec::new(),
            description: String::new(),
            tags: Vec::new(),
            called_by: Vec::new(),
            parameters: Vec::new(),
            steps: Vec::new(),
            returns: ReturnShape::default(),
            errors: Vec::new(),
            source_code: String::new(),
        }
    }
}

impl FnRecord {
    /// Global trace id for one of this function's steps; the manifest keeps the
    /// short per-function step id, while traces and the node view need a unique key.
    pub fn global_step_id(&self, step_id: &str) -> String {
        format!("{}:{}", self.id, step_id)
    }
}

/// An incoming call edge, pointing to a graph id or to an external entrypoint.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CallerRef {
    /// Graph id of the caller, or null when the caller lives outside the scan.
    #[serde(rename = "fnId")]
    pub fn_id: Option<String>,
    /// Caller name, kept readable even when no id could be resolved.
    pub name: String,
    /// Module containing the call site.
    pub module: String,
    /// `file:line` style location of the call, used by the UI.
    #[serde(rename = "callSite")]
    pub call_site: String,
}

/// A declared function parameter, including its optional enriched default.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Parameter {
    /// Parameter name as written in source.
    pub name: String,
    /// Stable input id, unique within the function; empty on older manifests.
    #[serde(rename = "inputId", default)]
    pub input_id: String,
    /// Type annotation text, or an inferred type from the parser.
    #[serde(rename = "type")]
    pub type_: String,
    /// Whether the caller must supply this parameter.
    pub required: bool,
    /// Known default expression cached from earlier scans.
    #[serde(rename = "defaultValue")]
    pub default_value: Option<serde_json::Value>,
    /// Purpose of the parameter, shown beside it in the UI.
    pub description: String,
}

/// One ordered body step, the unit used for traces and enrichment.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    /// Stable per-function key such as `step-1`, checked by validation.
    pub id: String,
    /// What the step does, driving trace status and UI icons.
    pub kind: StepKind,
    /// Resolved callee id for `Call` steps when the callee was discovered.
    #[serde(rename = "callsFnId")]
    pub calls_fn_id: Option<String>,
    /// Short human-readable summary of the step.
    pub title: String,
    /// Source expression that produced the step.
    pub code: String,
    /// Names of values read by the step.
    #[serde(default)]
    pub inputs: Vec<String>,
    /// Declared input ids read by the step, in input order.
    #[serde(rename = "inputIds", default)]
    pub input_ids: Vec<String>,
    /// Name or description of the value produced by the step.
    pub output: String,
    /// Longer explanation added by enrichment or deterministic fallbacks.
    pub detail: String,
    /// Optional 1-based source line where this step begins (populated where an adapter knows it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    /// Optional 1-based source line where this step ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_line: Option<u32>,
    /// Optional content hash of the step's source snippet for safe targeted patches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_hash: Option<String>,
}

/// Shape of the value a function returns, including object fields when known.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReturnShape {
    /// Type annotation text, defaulting to `void` when nothing is returned.
    #[serde(rename = "type")]
    pub type_: String,
    /// Named members of an object return type.
    #[serde(default)]
    pub fields: Vec<ReturnField>,
}

impl Default for ReturnShape {
    fn default() -> Self {
        Self {
            type_: "void".to_owned(),
            fields: Vec::new(),
        }
    }
}

/// A single named member of an object return type.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReturnField {
    /// Property name on the returned object.
    pub name: String,
    /// Type annotation text of the property.
    #[serde(rename = "type")]
    pub type_: String,
}

/// A documented or statically detected failure mode of a function.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ErrorSpec {
    /// Stable error code used by callers to branch on failures.
    pub code: String,
    /// HTTP-like status hint when the error crosses an API boundary.
    pub status: Option<u16>,
    /// Condition that triggers the error.
    pub when: String,
}

/// Enrichment results cached on disk across scans, keyed by function hash.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EnrichCache {
    /// Cache format revision, used to discard entries written by older tools.
    pub version: u32,
    /// Entries indexed by `FnRecord::ast_hash`.
    #[serde(default)]
    pub entries: BTreeMap<String, EnrichEntry>,
}

impl Default for EnrichCache {
    fn default() -> Self {
        Self {
            version: 1,
            entries: BTreeMap::new(),
        }
    }
}

/// Enriched text for a single cached function, reused when its hash is unchanged.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EnrichEntry {
    /// Cached purpose text that replaces the deterministic fallback.
    pub description: Option<String>,
    /// Cached step titles aligned with the graph's step order.
    #[serde(rename = "stepTitles", default)]
    pub step_titles: Vec<String>,
    /// Cached step details aligned with the graph's step order.
    #[serde(rename = "stepDetails", default)]
    pub step_details: Vec<String>,
    /// Cached parameter defaults indexed by parameter name.
    #[serde(default)]
    pub defaults: BTreeMap<String, serde_json::Value>,
    /// Cached tags that replace the parsed JSDoc tags.
    #[serde(default)]
    pub tags: Vec<String>,
}

/// One method in a stateful instance sequence.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InvokeCall {
    /// Method name on the class, e.g. `createUser`.
    pub method: String,
    /// Named arguments for this method.
    #[serde(default)]
    pub args: serde_json::Value,
}

/// Request body of `POST /api/invoke`, naming the function and its arguments.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InvokeRequest {
    /// Id of the function to invoke.
    #[serde(rename = "fnId")]
    pub fn_id: String,
    /// JSON object of named arguments passed to the function.
    pub args: serde_json::Value,
    /// Optional class name for a bare method target; disambiguates shared names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class_name: Option<String>,
    /// Optional constructor arguments for an instance method receiver.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receiver_args: Option<serde_json::Value>,
    /// Optional per-run override: false forces simulation, true asks for a live runner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live: Option<bool>,
    /// Optional stateful sequence; the class is constructed once and reused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calls: Option<Vec<InvokeCall>>,
}

/// Response body of `POST /api/invoke`, carrying data, trace and timing.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InvokeResponse {
    /// Whether invocation completed without an error.
    pub ok: bool,
    /// Function this response belongs to, used to correlate trace ids.
    #[serde(rename = "fnId", default, skip_serializing_if = "Option::is_none")]
    pub fn_id: Option<String>,
    /// Returned value on success.
    pub data: Option<serde_json::Value>,
    /// Human-readable failure description when `ok` is false.
    pub error: Option<String>,
    /// Per-step trace indexed by step id.
    #[serde(default)]
    pub trace: BTreeMap<String, TraceEntry>,
    /// Wall-clock duration of the invocation in milliseconds.
    #[serde(rename = "durationMs")]
    pub duration_ms: f64,
}

/// One step's observed status and output inside an invocation trace.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TraceEntry {
    /// Step outcome, such as `simulated` or `ok`.
    pub status: String,
    /// Value or explanation produced by the step.
    pub output: String,
    /// Function that owns this trace entry.
    #[serde(rename = "fnId", default, skip_serializing_if = "Option::is_none")]
    pub fn_id: Option<String>,
    /// Global step id, `fnId:stepId`, when the entry names a manifest step.
    #[serde(rename = "stepId", default, skip_serializing_if = "Option::is_none")]
    pub step_id: Option<String>,
    /// Declared input ids read by the step.
    #[serde(rename = "inputIds", default)]
    pub input_ids: Vec<String>,
}

/// Intended stack saved before any code exists.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectBlueprint {
    /// Human-readable project name shown in the scope list.
    pub name: String,
    /// Intended implementation language, freeform and never validated against a list.
    pub language: String,
    /// Optional framework choice, omitted when the user left it blank.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub framework: Option<String>,
    /// Optional database choice, omitted when the user left it blank.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    /// Optional freeform notes, omitted when the user left them blank.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

/// Trims an optional string and drops it once it becomes empty.
fn trimmed_optional(value: &Option<String>) -> Option<String> {
    value
        .as_ref()
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
}

impl ProjectBlueprint {
    /// Trims every field and turns an empty optional into `None`, so blanks never reach storage.
    pub fn normalized(&self) -> Self {
        Self {
            name: self.name.trim().to_owned(),
            language: self.language.trim().to_owned(),
            framework: trimmed_optional(&self.framework),
            database: trimmed_optional(&self.database),
            notes: trimmed_optional(&self.notes),
        }
    }

    /// Requires a non-empty, single-component name and a non-empty language.
    /// The name is never checked against a fixed list, only against path rules.
    pub fn validate(&self) -> Result<(), String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("name must not be empty".to_owned());
        }
        if name == "." || name == ".." {
            return Err("name must be a single path component".to_owned());
        }
        if name.contains('/') || name.contains('\\') || name.contains('\0') {
            return Err("name must be a single path component".to_owned());
        }
        if self.language.trim().is_empty() {
            return Err("language must not be empty".to_owned());
        }
        Ok(())
    }
}

/// One language-neutral schema an author designed before code exists.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SchemaRecord {
    /// Stable schema id; optional on input and generated once when absent.
    #[serde(default)]
    pub id: String,
    /// Human-readable name shown on a Schema Block.
    pub name: String,
    /// Optional explanation of what the schema represents.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Ordered fields owned by this schema.
    #[serde(default)]
    pub fields: Vec<SchemaField>,
    /// Ordered relations owned by this schema.
    #[serde(default)]
    pub relations: Vec<SchemaRelation>,
    /// Who owns this schema: `authored` (default), `scanned` or `synced`.
    #[serde(default = "default_schema_origin")]
    pub origin: String,
    /// Source path a scanner extracted this schema from; absent for authored schemas.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "sourceFile"
    )]
    pub source_file: Option<String>,
}

/// Default origin keeps every pre-origin payload authored.
pub fn default_schema_origin() -> String {
    "authored".to_owned()
}

/// One inferred touchpoint between a scanned function and a schema.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FunctionSchemaLink {
    /// Scanned function id.
    #[serde(rename = "fnId")]
    pub fn_id: String,
    /// Schema id the function touches.
    #[serde(rename = "schemaId")]
    pub schema_id: String,
    /// Strongest verb inferred for the pair: reads, writes, creates or deletes.
    pub kind: String,
}

/// Counts returned by a non-destructive scanned-schema merge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScannedMerge {
    /// New schemas inserted from the scan.
    pub created: usize,
    /// Scanned/synced schemas updated in place.
    pub updated: usize,
    /// Authored schemas matched and left byte-identical.
    pub protected: usize,
    /// Function-schema links stored from the scan.
    pub links: usize,
}

/// One field inside a schema; the type is freeform so no language is implied.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SchemaField {
    /// Stable field id; optional on input and generated once when absent.
    #[serde(default)]
    pub id: String,
    /// Field name unique within its schema, compared case-insensitively.
    pub name: String,
    /// Neutral type text such as `string`, `integer`, `datetime` or a custom domain type.
    #[serde(rename = "fieldType", alias = "type")]
    pub field_type: String,
    /// Whether a value must be present.
    #[serde(default)]
    pub required: bool,
    /// Freeform rules such as `unique`, `min`, `max`, `default` or custom tags.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub constraints: BTreeMap<String, serde_json::Value>,
}

/// One named link from a schema to another schema in the same project.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SchemaRelation {
    /// Stable relation id; optional on input and generated once when absent.
    #[serde(default)]
    pub id: String,
    /// Freeform kind such as `hasOne`, `hasMany` or `belongsTo`.
    pub kind: String,
    /// Id of the schema this relation points at; self-relations are allowed.
    #[serde(rename = "targetSchemaId")]
    pub target_schema_id: String,
    /// Optional local foreign-key field binding such as `guestId`.
    #[serde(
        rename = "sourceField",
        alias = "field",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub source_field: Option<String>,
    /// Optional display label for the relation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// Longest accepted schema/field/relation id, matching the URL segment budget.
const SCHEMA_ID_MAX_LEN: usize = 128;

/// Reports whether an id is trimmed, bounded and safe inside a URL path segment.
fn is_valid_schema_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= SCHEMA_ID_MAX_LEN
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b':' | b'-'))
}

/// Generates a URL-safe id once; the caller keeps it for the lifetime of the record.
fn generated_schema_id(prefix: &str) -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);
    let count = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}_{nanos:x}{count:04x}")
}

impl SchemaRecord {
    /// Trims every string so storage never keeps leading or trailing whitespace.
    pub fn normalized(&self) -> Self {
        Self {
            id: self.id.trim().to_owned(),
            name: self.name.trim().to_owned(),
            description: trimmed_optional(&self.description),
            fields: self
                .fields
                .iter()
                .map(|field| SchemaField {
                    id: field.id.trim().to_owned(),
                    name: field.name.trim().to_owned(),
                    field_type: field.field_type.trim().to_owned(),
                    required: field.required,
                    constraints: field.constraints.clone(),
                })
                .collect(),
            relations: self
                .relations
                .iter()
                .map(|relation| SchemaRelation {
                    id: relation.id.trim().to_owned(),
                    kind: relation.kind.trim().to_owned(),
                    target_schema_id: relation.target_schema_id.trim().to_owned(),
                    source_field: trimmed_optional(&relation.source_field),
                    label: trimmed_optional(&relation.label),
                })
                .collect(),
            origin: {
                let origin = self.origin.trim().to_ascii_lowercase();
                if origin.is_empty() {
                    default_schema_origin()
                } else {
                    origin
                }
            },
            source_file: self
                .source_file
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned),
        }
    }

    /// Fills every missing id once; calling it again never changes a generated id.
    pub fn ensure_ids(&mut self) {
        if self.id.is_empty() {
            self.id = generated_schema_id("sch");
        }
        for field in &mut self.fields {
            if field.id.is_empty() {
                field.id = generated_schema_id("fld");
            }
        }
        for relation in &mut self.relations {
            if relation.id.is_empty() {
                relation.id = generated_schema_id("rel");
            }
        }
    }

    /// Checks shape only: names, ids, field-name uniqueness and blank values.
    /// Relation targets are checked by the store, which can see every schema.
    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("schema name must not be empty".to_owned());
        }
        if !is_valid_schema_id(&self.id) {
            return Err(format!(
                "schema id {:?} must use letters, digits, '.', '_', ':' or '-' (max {SCHEMA_ID_MAX_LEN})",
                self.id
            ));
        }

        let mut field_names = HashSet::new();
        let mut field_ids = HashSet::new();
        for field in &self.fields {
            if field.name.trim().is_empty() {
                return Err("field name must not be empty".to_owned());
            }
            if !field_names.insert(field.name.trim().to_lowercase()) {
                return Err(format!(
                    "field name {:?} is duplicated in schema {:?}",
                    field.name, self.name
                ));
            }
            if field.field_type.trim().is_empty() {
                return Err(format!("field {:?} needs a fieldType", field.name));
            }
            if !is_valid_schema_id(&field.id) {
                return Err(format!("field id {:?} is not URL-safe", field.id));
            }
            if !field_ids.insert(field.id.as_str()) {
                return Err(format!("field id {:?} is duplicated", field.id));
            }
        }

        let mut relation_ids = HashSet::new();
        for relation in &self.relations {
            if relation.kind.trim().is_empty() {
                return Err("relation kind must not be empty".to_owned());
            }
            if !is_valid_schema_id(&relation.target_schema_id) {
                return Err(format!(
                    "relation target {:?} is not a valid schema id",
                    relation.target_schema_id
                ));
            }
            if !is_valid_schema_id(&relation.id) {
                return Err(format!("relation id {:?} is not URL-safe", relation.id));
            }
            if !relation_ids.insert(relation.id.as_str()) {
                return Err(format!("relation id {:?} is duplicated", relation.id));
            }
        }
        Ok(())
    }
}

/// Longest accepted draft/input/step/edge id, matching the URL segment budget.
const DRAFT_ID_MAX_LEN: usize = 128;

/// Reports whether an id is trimmed, bounded and safe inside a URL path segment.
///
/// Draft ids are stricter than schema ids: only `A-Za-z0-9_-` are allowed so a
/// generated id is always safe to paste into an edge or a code reference later.
fn is_valid_draft_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= DRAFT_ID_MAX_LEN
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

/// One behaviour outline authored before any code exists.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DraftFnRecord {
    /// Stable draft id (`fnId`); optional on input and generated once when absent.
    #[serde(default)]
    pub id: String,
    /// Freeform role such as `controller`, `service`, `function` or `handler`.
    pub kind: String,
    /// Human-readable name shown on a Draft Block and in the inspector.
    pub name: String,
    /// Optional module name used to group Draft Blocks on the canvas.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module: Option<String>,
    /// Optional explanation of what the draft is meant to do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Ordered typed inputs accepted by the draft.
    #[serde(default)]
    pub inputs: Vec<DraftFnInput>,
    /// Ordered implementation steps, freeform text.
    #[serde(default)]
    pub steps: Vec<DraftFnStep>,
    /// Neutral return type text; empty when nothing is returned.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub returns: String,
    /// Error branches, one freeform line each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<String>,
    /// Links from this draft to the schemas it reads or mutates.
    #[serde(default)]
    pub edges: Vec<FnSchemaEdge>,
}

/// One typed input accepted by a draft function.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DraftFnInput {
    /// Stable input id (`inputId`); optional on input and generated once when absent.
    #[serde(default)]
    pub id: String,
    /// Input name unique within its draft, compared case-insensitively.
    pub name: String,
    /// Neutral type text such as `string`, `money` or a custom domain type.
    #[serde(rename = "fieldType", alias = "type")]
    pub field_type: String,
    /// Whether a caller must supply a value.
    #[serde(default)]
    pub required: bool,
    /// Optional default value text, kept freeform.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
}

/// One ordered implementation step, authored as freeform text.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DraftFnStep {
    /// Stable step id (`stepId`); optional on input and generated once when absent.
    #[serde(default)]
    pub id: String,
    /// Short title shown in the ordered step list.
    pub title: String,
    /// Optional longer explanation of the step.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
    /// Optional executable body emitted by codegen instead of a placeholder.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub code: String,
    /// Optional language hint for the step body.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub language: String,
}

/// Default target kind for draft edges written before peer-draft targets existed.
fn default_edge_target_kind() -> String {
    "schema".to_owned()
}

/// One link from a draft function to a schema or another draft.
#[derive(Clone, Debug, PartialEq)]
pub struct FnSchemaEdge {
    /// Stable edge id (`edgeId`); optional on input and generated once when absent.
    pub id: String,
    /// Draft that owns the edge; stamped from the record id by `ensure_ids`.
    pub fn_id: String,
    /// `"schema"` or `"draft"`; old payloads without a discriminator default to schema.
    pub target_kind: String,
    /// Target schema id or draft id, depending on `target_kind`.
    pub target_id: String,
    /// Freeform relation kind such as `reads`, `mutates`, `calls` or `deletes`.
    pub kind: String,
    /// Optional display label, including a custom relation name.
    pub label: Option<String>,
}

impl FnSchemaEdge {
    /// True when this edge points at another draft instead of a schema.
    pub fn targets_draft(&self) -> bool {
        self.target_kind.eq_ignore_ascii_case("draft")
    }

    /// True when this edge points at a schema.
    pub fn targets_schema(&self) -> bool {
        self.target_kind.eq_ignore_ascii_case("schema")
    }
}

impl Serialize for FnSchemaEdge {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Out<'a> {
            id: &'a str,
            #[serde(rename = "fnId", skip_serializing_if = "str::is_empty")]
            fn_id: &'a str,
            target_kind: &'a str,
            target_id: &'a str,
            #[serde(skip_serializing_if = "Option::is_none")]
            target_schema_id: Option<&'a str>,
            #[serde(skip_serializing_if = "Option::is_none")]
            target_draft_id: Option<&'a str>,
            kind: &'a str,
            #[serde(skip_serializing_if = "Option::is_none")]
            label: Option<&'a str>,
        }
        let draft = self.targets_draft();
        Out {
            id: &self.id,
            fn_id: &self.fn_id,
            target_kind: &self.target_kind,
            target_id: &self.target_id,
            target_schema_id: (!draft).then_some(self.target_id.as_str()),
            target_draft_id: draft.then_some(self.target_id.as_str()),
            kind: &self.kind,
            label: self.label.as_deref(),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for FnSchemaEdge {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct In {
            #[serde(default)]
            id: String,
            #[serde(default)]
            fn_id: String,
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
        let raw = In::deserialize(deserializer)?;
        let explicit = raw
            .target_kind
            .as_deref()
            .map(str::trim)
            .unwrap_or("")
            .to_ascii_lowercase();
        let schema_alias = raw
            .target_schema_id
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty());
        let draft_alias = raw
            .target_draft_id
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty());
        let target_kind = match explicit.as_str() {
            "" => {
                if draft_alias && !schema_alias {
                    "draft".to_owned()
                } else {
                    default_edge_target_kind()
                }
            }
            "schema" => "schema".to_owned(),
            "draft" => "draft".to_owned(),
            other => {
                return Err(serde::de::Error::custom(format!(
                    "edge targetKind must be schema or draft, got {other:?}"
                )))
            }
        };
        let target_id = raw
            .target_id
            .or(raw.target_draft_id)
            .or(raw.target_schema_id)
            .unwrap_or_default();
        Ok(Self {
            id: raw.id,
            fn_id: raw.fn_id,
            target_kind,
            target_id,
            kind: raw.kind,
            label: raw.label,
        })
    }
}

impl DraftFnRecord {
    /// Trims every authored string so storage never keeps surrounding whitespace.
    pub fn normalized(&self) -> Self {
        Self {
            id: self.id.trim().to_owned(),
            kind: self.kind.trim().to_owned(),
            name: self.name.trim().to_owned(),
            module: trimmed_optional(&self.module),
            description: trimmed_optional(&self.description),
            inputs: self
                .inputs
                .iter()
                .map(|input| DraftFnInput {
                    id: input.id.trim().to_owned(),
                    name: input.name.trim().to_owned(),
                    field_type: input.field_type.trim().to_owned(),
                    required: input.required,
                    default: trimmed_optional(&input.default),
                })
                .collect(),
            steps: self
                .steps
                .iter()
                .map(|step| DraftFnStep {
                    id: step.id.trim().to_owned(),
                    title: step.title.trim().to_owned(),
                    detail: step.detail.trim().to_owned(),
                    code: step.code.trim().to_owned(),
                    language: step.language.trim().to_owned(),
                })
                .collect(),
            returns: self.returns.trim().to_owned(),
            errors: self
                .errors
                .iter()
                .map(|error| error.trim().to_owned())
                .filter(|error| !error.is_empty())
                .collect(),
            edges: self
                .edges
                .iter()
                .map(|edge| FnSchemaEdge {
                    id: edge.id.trim().to_owned(),
                    fn_id: edge.fn_id.trim().to_owned(),
                    target_kind: {
                        let kind = edge.target_kind.trim().to_ascii_lowercase();
                        if kind.is_empty() {
                            default_edge_target_kind()
                        } else {
                            kind
                        }
                    },
                    target_id: edge.target_id.trim().to_owned(),
                    kind: edge.kind.trim().to_owned(),
                    label: trimmed_optional(&edge.label),
                })
                .collect(),
        }
    }

    /// Fills every missing id once and stamps each edge with the draft id.
    pub fn ensure_ids(&mut self) {
        if self.id.is_empty() {
            self.id = generated_schema_id("dfn");
        }
        for input in &mut self.inputs {
            if input.id.is_empty() {
                input.id = generated_schema_id("inp");
            }
        }
        for step in &mut self.steps {
            if step.id.is_empty() {
                step.id = generated_schema_id("stp");
            }
        }
        for edge in &mut self.edges {
            if edge.id.is_empty() {
                edge.id = generated_schema_id("fse");
            }
            edge.fn_id = self.id.clone();
        }
    }

    /// Checks shape only: names, kinds, ids, duplicate child ids and edge ownership.
    /// Edge targets are checked by the store, which can see every schema.
    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("draft name must not be empty".to_owned());
        }
        if self.kind.trim().is_empty() {
            return Err("draft kind must not be empty".to_owned());
        }
        if !is_valid_draft_id(&self.id) {
            return Err(format!(
                "draft id {:?} must use letters, digits, '_' or '-' (max {DRAFT_ID_MAX_LEN})",
                self.id
            ));
        }

        let mut input_names = HashSet::new();
        let mut input_ids = HashSet::new();
        for input in &self.inputs {
            if input.name.trim().is_empty() {
                return Err("input name must not be empty".to_owned());
            }
            if !input_names.insert(input.name.trim().to_lowercase()) {
                return Err(format!(
                    "input name {:?} is duplicated in draft {:?}",
                    input.name, self.name
                ));
            }
            if input.field_type.trim().is_empty() {
                return Err(format!("input {:?} needs a fieldType", input.name));
            }
            if !is_valid_draft_id(&input.id) {
                return Err(format!("input id {:?} is not URL-safe", input.id));
            }
            if !input_ids.insert(input.id.as_str()) {
                return Err(format!("input id {:?} is duplicated", input.id));
            }
        }

        let mut step_ids = HashSet::new();
        for step in &self.steps {
            if step.title.trim().is_empty() {
                return Err("step title must not be empty".to_owned());
            }
            if !is_valid_draft_id(&step.id) {
                return Err(format!("step id {:?} is not URL-safe", step.id));
            }
            if !step_ids.insert(step.id.as_str()) {
                return Err(format!("step id {:?} is duplicated", step.id));
            }
        }

        let mut edge_ids = HashSet::new();
        for edge in &self.edges {
            if edge.kind.trim().is_empty() {
                return Err("edge kind must not be empty".to_owned());
            }
            if !matches!(edge.target_kind.as_str(), "schema" | "draft") {
                return Err(format!(
                    "edge targetKind {:?} must be schema or draft",
                    edge.target_kind
                ));
            }
            if edge.target_id.trim().is_empty() {
                return Err("edge targetId must not be empty".to_owned());
            }
            if edge.fn_id != self.id {
                return Err(format!(
                    "edge {:?} is owned by {:?} instead of {:?}",
                    edge.id, edge.fn_id, self.id
                ));
            }
            if !is_valid_draft_id(&edge.id) {
                return Err(format!("edge id {:?} is not URL-safe", edge.id));
            }
            if !edge_ids.insert(edge.id.as_str()) {
                return Err(format!("edge id {:?} is duplicated", edge.id));
            }
        }
        Ok(())
    }
}

/// Everything the gap-checker reads for one project, assembled by the store.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintSnapshot {
    /// Intended stack; omitted when the project has no blueprint row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blueprint: Option<ProjectBlueprint>,
    /// Every schema in creation order.
    #[serde(default)]
    pub schemas: Vec<SchemaRecord>,
    /// Every draft in creation order, with inputs, steps and edges.
    #[serde(default)]
    pub drafts: Vec<DraftFnRecord>,
}

/// One deterministic gap found in a snapshot, with an optional fix.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintFinding {
    /// Stable id (`fnd_<rule>_<target>`) so a repeated check returns the same finding.
    pub id: String,
    /// `error`, `warning` or `info`.
    pub severity: String,
    /// Snake_case rule id such as `money_as_float`.
    pub rule: String,
    /// Id the finding points at: a schema, field, draft or step.
    #[serde(rename = "targetId")]
    pub target_id: String,
    /// Kind of target: `schema`, `field`, `draft`, `step` or `blueprint`.
    #[serde(rename = "targetKind")]
    pub target_kind: String,
    /// Human-readable explanation shown in the CLI and the inspector.
    pub message: String,
    /// Complete PUT body that clears the finding; omitted when no safe fix exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patch: Option<BlueprintPatch>,
}

/// A complete replacement body for the existing schema or draft `PUT` route.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintPatch {
    /// Resource the patch updates: `schema` or `draft`.
    pub resource: String,
    /// Schema id or draft fnId that the PUT path uses.
    pub id: String,
    /// Full record JSON; a partial body would erase untouched fields.
    pub body: serde_json::Value,
}

/// Findings plus the counts of what the checker inspected.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintCheck {
    /// Deterministic findings, ordered by severity then target.
    pub findings: Vec<BlueprintFinding>,
    /// Size of the snapshot the findings came from.
    pub checked: BlueprintCheckCounts,
}

/// How much the checker looked at, so callers can show coverage.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintCheckCounts {
    /// Number of schemas inspected.
    pub schemas: usize,
    /// Number of drafts inspected.
    pub drafts: usize,
    /// Total draft-to-schema edges inspected.
    pub edges: usize,
    /// Number of rules the checker ran.
    pub rules: usize,
}

/// One triage issue produced by the internal Blueprint inspection model.
///
/// Additive to the read-only gap-check: issues use the five deterministic
/// watcher check families, carry a stable key as their id and only include a
/// patch when a reversible repair follows directly from the dangling reference.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintIssue {
    /// Stable check key (`schema-empty:<id>`, `draft-edge-dangling:<draft>:<edge>`, ...).
    pub id: String,
    /// Check family: `schema-empty`, `schema-relation-dangling`, `draft-edge-dangling`,
    /// `graph-unreviewed` or `annotations-active`.
    pub rule: String,
    /// `error`, `warning` or `info`.
    pub severity: String,
    /// Short human title shown as the issue heading.
    pub title: String,
    /// One-sentence explanation with the concrete dangling/relation detail.
    pub detail: String,
    /// Kind of target the issue belongs to (`schema`, `draft`, `field`, `project`).
    pub target_kind: String,
    /// Stable target id; project-level issues use the project scope id.
    pub target_id: String,
    /// Optional display name for the target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_name: Option<String>,
    /// Optional sub-anchor so an annotation lands on the exact relation/edge/stage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<AnnotationAnchor>,
    /// True only when `patch` is present and deterministic.
    pub auto_fixable: bool,
    /// Complete PUT body that clears the issue when a safe repair exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patch: Option<BlueprintPatch>,
}

/// Result of one internal Blueprint inspection pass.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintInspection {
    /// Issues ordered by severity, then target id, then rule.
    pub issues: Vec<BlueprintIssue>,
    /// Coverage counts; `rules` is always the five deterministic check families.
    pub checked: BlueprintCheckCounts,
    /// Number of unreviewed graph-change rows seen by the `graph-unreviewed` check.
    pub unreviewed_changes: usize,
    /// Number of active annotations seen by the `annotations-active` check.
    pub active_annotations: usize,
}

/// Caller options for a planned or applied code generation run.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GenerateOptions {
    /// Build the plan only; never write and never scan.
    #[serde(default)]
    pub dry_run: bool,
    /// Allow replacing an existing target that lacks the generated marker.
    #[serde(default)]
    pub overwrite: bool,
}

/// One file the planner would write, with its ownership check and a capped preview.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedFile {
    /// Project-relative path with forward slashes; assembled only from slugs.
    pub path: String,
    /// `created`, `updated`, `unchanged` or `blocked`.
    pub action: String,
    /// Number of bytes in the rendered file.
    pub bytes: usize,
    /// Capped preview of the lines that would change.
    pub diff: String,
    /// Whether the target on disk already carries the fnscope generated marker.
    pub generated: bool,
}

/// Stable mapping from a draft to the function symbol written for it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedLink {
    /// Draft `fnId` whose behaviour the function represents.
    pub fn_id: String,
    /// Generated file that owns the symbol.
    pub file: String,
    /// Deterministic function name used inside that file.
    pub symbol: String,
}

/// Complete generation plan shared by the dry-run response and the apply step.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GeneratePlan {
    /// One entry per schema file and per draft file.
    pub files: Vec<GeneratedFile>,
    /// Draft continuity links, one per rendered draft.
    pub links: Vec<GeneratedLink>,
    /// Intended language from the blueprint.
    pub language: String,
    /// Optional framework from the blueprint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub framework: Option<String>,
    /// Optional database from the blueprint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    /// Number of files that do not exist yet.
    pub created: usize,
    /// Number of files that would replace a marker-owned target.
    pub updated: usize,
    /// Number of marker-owned files that are already identical.
    pub unchanged: usize,
    /// Number of unowned existing targets that must not be written.
    pub blocked: usize,
    /// Whether [`apply_generation`] already wrote this plan.
    pub applied: bool,
}

/// Built-in skill that guides goal-driven planning when the user has not swapped skills.
pub const DEFAULT_SKILL_ID: &str = "builtin-default";

/// Project-relative path where the active approved goal is materialized for agents.
pub const GOAL_FILE_PATH: &str = ".agents/goals/GOAL.md";

/// Lowercase ASCII folder-safe slug; empty input falls back to `skill`.
fn slugify(value: &str) -> String {
    let mut slug = String::new();
    let mut pending_dash = false;
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() {
            if pending_dash && !slug.is_empty() {
                slug.push('-');
            }
            pending_dash = false;
            slug.push(ch.to_ascii_lowercase());
        } else {
            pending_dash = true;
        }
    }
    let slug = slug.trim_matches('-').to_owned();
    if slug.is_empty() {
        "skill".to_owned()
    } else {
        slug
    }
}

/// Filesystem-safe slug derived from a stable identifier (legacy/fallback path).
pub fn skill_slug(skill_id: &str) -> String {
    slugify(skill_id)
}

/// Folder/frontmatter name for a skill: the default keeps `builtin-default`,
/// the mode cookbooks keep their slug, custom skills use their user-visible name.
pub fn skill_folder_slug(skill: &SkillRecord) -> String {
    if skill.id == DEFAULT_SKILL_ID {
        return DEFAULT_SKILL_ID.to_owned();
    }
    if is_builtin_skill_id(&skill.id) {
        return skill.id.clone();
    }
    let slug = slugify(&skill.name);
    if slug == "skill" && skill.name.trim().is_empty() {
        skill_slug(&skill.id)
    } else {
        slug
    }
}

/// The original fnscope planning skill, always present and never stored per project.
///
/// It walks planning schema-by-schema, then function-by-function, then draft-by-draft,
/// before gradual code generation so any engine following it produces reviewable plans.
pub fn default_skill() -> SkillRecord {
    SkillRecord {
        id: DEFAULT_SKILL_ID.to_owned(),
        name: "fnscope default planning skill".to_owned(),
        description: "Goal-driven planning from data model to gradual code generation.".to_owned(),
        instructions: "Plan from the user's goal, one patch at a time.\n\
Workflow:\n\
1. Schema-by-schema: name the persistent entities, fields, relations and constraints needed by \
each goal patch. Create real schemas before drafting behaviour.\n\
2. Function-by-function: for each goal patch list the draft functions (kind, name, inputs, \
outputs, errors and which schemas they read or mutate). Wire each draft to those schemas.\n\
3. Draft-by-draft: detail ordered steps, validation, branch cases and error paths inside each \
draft so the behaviour is complete before code exists.\n\
4. Save the ordered patches with plan.upsert, linking the real schemaIds and draftIds and \
listing dependsOn patch ids.\n\
5. Gradual code generation: order patches so foundational schemas and drafts land first; only \
then generate code for one coherent patch at a time, verify it, and move to the next.\n\
Base every patch on the current approved goal; propose goal edits for approval instead of \
changing the goal yourself."
            .to_owned(),
        builtin: true,
        created_at: String::new(),
        updated_at: String::new(),
    }
}

/// Built-in CLI workflow cookbook, promoted in CLI and Both tool modes.
pub const CLI_SKILL_ID: &str = "fnscope-cli";

/// Built-in MCP workflow cookbook, promoted in MCP and Both tool modes.
pub const MCP_SKILL_ID: &str = "fnscope-mcp";

/// Built-in Code Mode cookbook, promoted only in Code tool mode.
pub const CODE_SKILL_ID: &str = "fnscope-code";

/// Cookbook bodies compiled into the binary; checked in as Markdown so they are
/// reviewable like docs and served from memory on every platform.
const CLI_SKILL_MARKDOWN: &str = include_str!("skills/fnscope-cli.md");
const MCP_SKILL_MARKDOWN: &str = include_str!("skills/fnscope-mcp.md");
const CODE_SKILL_MARKDOWN: &str = include_str!("skills/fnscope-code.md");

/// The tool-interface cookbooks, always present and never stored per project.
///
/// They are ordinary [`SkillRecord`]s with `builtin: true`, so `skill.list` and
/// `skill.get` serve them with the same shape as the default planning skill.
pub fn tool_mode_skills() -> Vec<SkillRecord> {
    vec![
        SkillRecord {
            id: CLI_SKILL_ID.to_owned(),
            name: "fnscope CLI Workflow Cookbook".to_owned(),
            description:
                "Canonical fnscope tool loop, safe JSON input and core payloads for CLI mode."
                    .to_owned(),
            instructions: CLI_SKILL_MARKDOWN.to_owned(),
            builtin: true,
            created_at: String::new(),
            updated_at: String::new(),
        },
        SkillRecord {
            id: MCP_SKILL_ID.to_owned(),
            name: "fnscope MCP Workflow Cookbook".to_owned(),
            description: "Multi-step blueprint, annotation and paging workflow for MCP mode."
                .to_owned(),
            instructions: MCP_SKILL_MARKDOWN.to_owned(),
            builtin: true,
            created_at: String::new(),
            updated_at: String::new(),
        },
        SkillRecord {
            id: CODE_SKILL_ID.to_owned(),
            name: "fnscope Code Mode QuickJS Cookbook".to_owned(),
            description:
                "QuickJS limits, exact return shapes, gotchas and one-script recipe for Code Mode."
                    .to_owned(),
            instructions: CODE_SKILL_MARKDOWN.to_owned(),
            builtin: true,
            created_at: String::new(),
            updated_at: String::new(),
        },
    ]
}

/// Every code-owned skill in list order: the default planner, then the cookbooks.
pub fn builtin_skills() -> Vec<SkillRecord> {
    let mut skills = vec![default_skill()];
    skills.extend(tool_mode_skills());
    skills
}

/// Resolves a code-owned skill by id/slug; empty means the default planner.
pub fn builtin_skill(id: &str) -> Option<SkillRecord> {
    let id = id.trim();
    if id.is_empty() || id == DEFAULT_SKILL_ID {
        return Some(default_skill());
    }
    tool_mode_skills().into_iter().find(|skill| skill.id == id)
}

/// True when `id` names a code-owned, read-only skill.
pub fn is_builtin_skill_id(id: &str) -> bool {
    id == DEFAULT_SKILL_ID || tool_mode_skills().iter().any(|skill| skill.id == id.trim())
}

/// True when the built-in cookbook belongs to one tool mode (`mcp`, `cli`, `both` or `code`).
///
/// The default planner has no mode and is always surfaced.
pub fn builtin_skill_in_mode(id: &str, tool_mode: &str) -> bool {
    // Unknown saved values behave like the MCP default.
    let mode = match tool_mode.trim().to_ascii_lowercase().as_str() {
        "cli" => "cli",
        "both" => "both",
        "code" => "code",
        _ => "mcp",
    };
    match id.trim() {
        CLI_SKILL_ID => mode == "cli" || mode == "both",
        MCP_SKILL_ID => mode == "mcp" || mode == "both",
        CODE_SKILL_ID => mode == "code",
        _ => true,
    }
}

/// One project-owned type or model definition, separate from Blueprint schemas.
///
/// Types and schemas cross-link by normalized name (`type_name_key`) without
/// sharing storage, so a domain type can exist before or without a schema block.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TypeDefinition {
    /// Stable id (`type_<hex>`); optional on create.
    #[serde(default)]
    pub id: String,
    /// Human display name; unique case-insensitively within one project.
    #[serde(default)]
    pub name: String,
    /// `model`, `type`, `interface` or `enum`; defaults to `model`.
    #[serde(default)]
    pub kind: String,
    /// Short purpose note.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Typed fields; freeform type text like SchemaField.
    #[serde(default)]
    pub fields: Vec<SchemaField>,
    /// Optional raw definition text/code when the type is not a field list.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub definition: String,
    /// Optional project-relative source path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_file: Option<String>,
    /// `authored` by default.
    #[serde(default)]
    pub origin: String,
    /// Creation instant.
    #[serde(default)]
    pub created_at: String,
    /// Last update instant.
    #[serde(default)]
    pub updated_at: String,
}

/// Normalizes a schema or type name for cross-link matching (`Guest Profile` -> `guestprofile`).
pub fn type_name_key(name: &str) -> String {
    name.chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .map(|ch| ch.to_ascii_lowercase())
        .collect()
}

/// FNV-1a content hash used for step source spans (`fnv1a:...`).
pub fn step_code_hash(code: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in code.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("fnv1a:{hash:016x}")
}

/// One anchored sub-target inside a schema, draft or project annotation.
///
/// Every field is optional: an annotation may point at a whole target or pin
/// the exact step/field/source span that the note is about.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AnnotationAnchor {
    /// Draft step id after which the note applies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_step: Option<String>,
    /// Schema field id or relation source field the note applies to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// One-based source line span the note applies to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_range: Option<AnnotationLineRange>,
}

impl AnnotationAnchor {
    /// True when no sub-target is pinned; callers then store no anchor at all.
    pub fn is_empty(&self) -> bool {
        self.after_step.is_none() && self.field.is_none() && self.line_range.is_none()
    }
}

/// Inclusive one-based source line span for an anchored annotation.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AnnotationLineRange {
    /// First line of the span (1-based).
    pub start: usize,
    /// Last line of the span (1-based, `>= start`).
    pub end: usize,
}

/// One annotation attached to a schema, draft, function, type or project.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Annotation {
    /// Stable id (`annotation_<hex>`).
    #[serde(default)]
    pub id: String,
    /// `schema`, `draft`, `function`, `type` or `project`.
    #[serde(default)]
    pub target_kind: String,
    /// Stable id of the annotated object.
    #[serde(default)]
    pub target_id: String,
    /// Optional display name snapshot of the annotated object.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_name: Option<String>,
    /// Short summary shown in folded lists and `@annotation` context.
    #[serde(default)]
    pub title: String,
    /// Full markdown/plain detail written by the user.
    #[serde(default)]
    pub body: String,
    /// `open`, `stale`, `in_progress`, `resolved` or `dismissed`.
    #[serde(default)]
    pub status: String,
    /// Author label kept for compatibility (`user` or `agent`).
    #[serde(default)]
    pub author: String,
    /// Explicit author kind (`user` or `agent`); mirrors `author` for new rows.
    #[serde(default)]
    pub author_kind: String,
    /// Optional sub-target anchor (`afterStep`, `field`, `lineRange`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<AnnotationAnchor>,
    /// Optional Change Blueprint linked to this annotation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change_id: Option<String>,
    /// `apply` (verified Change Blueprint) or `user` (explicit click); never `agent`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_by: Option<String>,
    /// Creation instant.
    #[serde(default)]
    pub created_at: String,
    /// Last update instant.
    #[serde(default)]
    pub updated_at: String,
}

impl Annotation {
    /// True while the annotation is actionable (`open`, `stale` or assistant working).
    pub fn is_active(&self) -> bool {
        matches!(self.status.as_str(), "open" | "stale" | "in_progress")
    }
}

/// One reply or planned proposal attached to an annotation.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AnnotationReply {
    /// Stable id (`reply_<hex>`).
    #[serde(default)]
    pub id: String,
    /// Owning annotation id.
    #[serde(default)]
    pub annotation_id: String,
    /// `user` or `agent`.
    #[serde(default)]
    pub author: String,
    /// Reply body or proposed change description.
    #[serde(default)]
    pub body: String,
    /// `planned` for agent proposals, `note` for plain replies.
    #[serde(default)]
    pub status: String,
    /// Optional linked Change Blueprint id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change_id: Option<String>,
    /// Creation instant.
    #[serde(default)]
    pub created_at: String,
}

/// Status counts for one project's annotations.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AnnotationCounts {
    /// Open annotations.
    #[serde(default)]
    pub open: usize,
    /// Stale annotations (still actionable).
    #[serde(default)]
    pub stale: usize,
    /// Annotations sent to the assistant and currently being worked on.
    #[serde(default)]
    pub in_progress: usize,
    /// Resolved annotations (history).
    #[serde(default)]
    pub resolved: usize,
    /// Dismissed annotations (history).
    #[serde(default)]
    pub dismissed: usize,
    /// Open plus stale plus in-progress annotations.
    #[serde(default)]
    pub active: usize,
}

/// One annotation with its replies, returned by detail routes/tools.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AnnotationDetail {
    /// The annotation row.
    pub annotation: Annotation,
    /// Replies in creation order.
    #[serde(default)]
    pub replies: Vec<AnnotationReply>,
}

/// One targeted span/hunk replacement inside one project file.
///
/// `old_text` is the exact existing fragment and `replacement` is what replaces
/// it; `base_hash` guards against concurrent file edits. Unknown fields are
/// rejected so a full-file `content` rewrite payload cannot be smuggled in.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChangePatch {
    /// Stable patch id (`patch_<hex>` or positional fallback).
    #[serde(default)]
    pub id: String,
    /// Project-relative file path.
    #[serde(default)]
    pub file_path: String,
    /// Content hash of the file when the preview was created.
    #[serde(default)]
    pub base_hash: String,
    /// Optional 1-based start line of the targeted hunk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_line: Option<u32>,
    /// Optional 1-based end line of the targeted hunk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_line: Option<u32>,
    /// Exact old fragment to find; must not equal the entire file.
    #[serde(default)]
    pub old_text: String,
    /// Replacement text for the old fragment (may be empty for deletion).
    #[serde(default)]
    pub replacement: String,
    /// `preview`, `applied`, `stale` or `rejected`.
    #[serde(default)]
    pub status: String,
    /// Apply instant when applied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applied_at: Option<String>,
}

/// One Change Blueprint: preview, guarded apply and promotion record.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChangeBlueprint {
    /// Stable id (`change_<hex>`).
    #[serde(default)]
    pub id: String,
    /// Short preview title.
    #[serde(default)]
    pub title: String,
    /// Optional summary of the proposed edit.
    #[serde(default)]
    pub summary: String,
    /// Linked annotation ids resolved by verified apply.
    #[serde(default)]
    pub annotation_ids: Vec<String>,
    /// `preview`, `applied`, `promoted`, `rejected` or `stale`.
    #[serde(default)]
    pub status: String,
    /// Ordered targeted patches.
    #[serde(default)]
    pub patches: Vec<ChangePatch>,
    /// `user` for browser/API previews (agents never apply or promote).
    #[serde(default)]
    pub created_by: String,
    /// Apply instant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applied_at: Option<String>,
    /// Promotion instant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub promoted_at: Option<String>,
    /// Creation instant.
    #[serde(default)]
    pub created_at: String,
    /// Last update instant.
    #[serde(default)]
    pub updated_at: String,
}

/// Status counts for one project's Change Blueprints.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ChangeCounts {
    /// Preview blueprints not yet applied.
    #[serde(default)]
    pub preview: usize,
    /// Verified applied blueprints.
    #[serde(default)]
    pub applied: usize,
    /// Promoted blueprints.
    #[serde(default)]
    pub promoted: usize,
    /// Rejected previews.
    #[serde(default)]
    pub rejected: usize,
    /// Previews invalidated by a base hash/hunk mismatch.
    #[serde(default)]
    pub stale: usize,
}

/// One Change Blueprint with linked annotations and patch rows.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChangeDetail {
    /// The blueprint row with patches.
    pub blueprint: ChangeBlueprint,
}

/// One explicit context target attached to an assistant turn.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ContextRef {
    /// Target kind: `project`, `view`, `schema`, `draft`, `function`, `file`, `goal` or `skill`.
    #[serde(default)]
    pub kind: String,
    /// Stable target id for the kind (view id, schema id, draft id, function id, path or goal/skill id).
    #[serde(default)]
    pub id: String,
}

/// Persistent user-owned project goal; `revision` points at the current approved revision.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GoalRecord {
    /// Stable `goal_<hex>` id.
    #[serde(default)]
    pub id: String,
    /// Short goal title.
    #[serde(default)]
    pub title: String,
    /// Full intent describing the outcome the user wants.
    #[serde(default)]
    pub intent: String,
    /// User constraints and non-goals kept with the goal.
    #[serde(default)]
    pub constraints: Vec<String>,
    /// Current approved revision number.
    #[serde(default)]
    pub revision: i64,
    /// Creation instant.
    #[serde(default)]
    pub created_at: String,
    /// Last update instant.
    #[serde(default)]
    pub updated_at: String,
}

/// One immutable goal revision; proposals stay `proposed` until the user decides.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GoalRevision {
    /// Stable `rev_<hex>` id.
    #[serde(default)]
    pub id: String,
    /// Owning goal id.
    #[serde(default)]
    pub goal_id: String,
    /// Monotonic revision number within one goal.
    #[serde(default)]
    pub revision: i64,
    /// Proposed or approved title.
    #[serde(default)]
    pub title: String,
    /// Proposed or approved intent.
    #[serde(default)]
    pub intent: String,
    /// Proposed or approved constraints.
    #[serde(default)]
    pub constraints: Vec<String>,
    /// `approved`, `proposed` or `rejected`.
    #[serde(default)]
    pub status: String,
    /// `user` or `agent`.
    #[serde(default)]
    pub author: String,
    /// Optional edit note.
    #[serde(default)]
    pub note: String,
    /// Creation instant.
    #[serde(default)]
    pub created_at: String,
}

/// Detachable planning skill; `builtin-default` is provided by code, others are per project.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SkillRecord {
    /// Stable id; `builtin-default` for the shipped skill.
    #[serde(default)]
    pub id: String,
    /// Display name.
    #[serde(default)]
    pub name: String,
    /// Short description of the planning method.
    #[serde(default)]
    pub description: String,
    /// Full instructions injected into every agent turn when this skill is active.
    #[serde(default)]
    pub instructions: String,
    /// True only for the code-owned default skill.
    #[serde(default)]
    pub builtin: bool,
    /// Creation instant; empty for the builtin skill.
    #[serde(default)]
    pub created_at: String,
    /// Last update instant; empty for the builtin skill.
    #[serde(default)]
    pub updated_at: String,
}

/// Project-level active goal and skill pointers.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GoalState {
    /// Currently active goal id, when the project has one.
    #[serde(default)]
    pub active_goal_id: Option<String>,
    /// Currently active skill id.
    #[serde(default = "default_skill_id")]
    pub active_skill_id: String,
}

impl Default for GoalState {
    fn default() -> Self {
        Self {
            active_goal_id: None,
            active_skill_id: default_skill_id(),
        }
    }
}

/// Supplies the builtin skill id when older payloads omit it.
fn default_skill_id() -> String {
    DEFAULT_SKILL_ID.to_owned()
}

/// One ordered planning patch inside a plan; references real blueprint records.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlanPatch {
    /// Stable `patch_<hex>` id; generated when omitted.
    #[serde(default)]
    pub id: String,
    /// One-line patch title.
    #[serde(default)]
    pub title: String,
    /// What this patch changes and why it follows from the goal.
    #[serde(default)]
    pub summary: String,
    /// `planned`, `in_progress` or `done`.
    #[serde(default = "default_patch_status")]
    pub status: String,
    /// Schemas this patch creates or changes.
    #[serde(default)]
    pub schema_ids: Vec<String>,
    /// Draft functions this patch creates or changes.
    #[serde(default)]
    pub draft_ids: Vec<String>,
    /// Patch ids that must land before this one.
    #[serde(default)]
    pub depends_on: Vec<String>,
}

/// Default patch status for inputs that omit it.
fn default_patch_status() -> String {
    "planned".to_owned()
}

/// A goal-driven plan made of ordered patches; stored per goal and skill.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlanRecord {
    /// Stable `plan_<hex>` id; generated when omitted.
    #[serde(default)]
    pub id: String,
    /// Goal this plan was built from.
    #[serde(default)]
    pub goal_id: String,
    /// Goal revision the plan targets.
    #[serde(default)]
    pub goal_revision: i64,
    /// Skill used to produce the plan.
    #[serde(default)]
    pub skill_id: String,
    /// Plan title.
    #[serde(default)]
    pub title: String,
    /// Short summary of the route through the patches.
    #[serde(default)]
    pub summary: String,
    /// Ordered plan patches.
    #[serde(default)]
    pub patches: Vec<PlanPatch>,
    /// Creation instant.
    #[serde(default)]
    pub created_at: String,
    /// Last update instant.
    #[serde(default)]
    pub updated_at: String,
}

/// Everything the store knows about the active goal, skill and latest plan.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GoalContext {
    /// Active goal/skill pointers.
    #[serde(default)]
    pub state: GoalState,
    /// Active approved goal, when any.
    #[serde(default)]
    pub goal: Option<GoalRecord>,
    /// Active skill record (falls back to the builtin default).
    #[serde(default)]
    pub skill: SkillRecord,
    /// Latest plan for the active goal, when any.
    #[serde(default)]
    pub plan: Option<PlanRecord>,
    /// Pending agent edit proposals for the active goal.
    #[serde(default)]
    pub proposals: Vec<GoalRevision>,
    /// Every goal in the project.
    #[serde(default)]
    pub goals: Vec<GoalRecord>,
    /// Builtin plus custom skills.
    #[serde(default)]
    pub skills: Vec<SkillRecord>,
}

/// Parses goal import text: JSON goal (`title`, `intent`, `constraints`) or plain text
/// where the first non-empty line is the title and the remaining lines are the intent.
pub fn parse_goal_text(text: &str) -> (String, String, Vec<String>) {
    let trimmed = text.trim();
    if trimmed.starts_with('{') {
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(trimmed) {
            let title = value
                .get("title")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .trim()
                .to_owned();
            let intent = value
                .get("intent")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .trim()
                .to_owned();
            let constraints = value
                .get("constraints")
                .and_then(serde_json::Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(serde_json::Value::as_str)
                        .map(|item| item.trim().to_owned())
                        .filter(|item| !item.is_empty())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            if !title.is_empty() || !intent.is_empty() {
                let title = if title.is_empty() {
                    intent.lines().next().unwrap_or("Goal").trim().to_owned()
                } else {
                    title
                };
                let intent = if intent.is_empty() {
                    title.clone()
                } else {
                    intent
                };
                return (title, intent, constraints);
            }
        }
    }
    let mut lines = trimmed
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty());
    let title = lines
        .next()
        .unwrap_or("")
        .trim_start_matches('#')
        .trim()
        .to_owned();
    let rest = lines.collect::<Vec<_>>().join("\n");
    let intent = if rest.trim().is_empty() {
        title.clone()
    } else {
        rest.trim().to_owned()
    };
    (title, intent, Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    /// Builds a fully populated graph so serialization covers every renamed field.
    fn sample_record() -> FnRecord {
        FnRecord {
            id: "src-grades-evaluateGrammarRole".to_owned(),
            name: "evaluateGrammarRole".to_owned(),
            module: "src/grades.ts".to_owned(),
            class_name: Some("GrammarRole".to_owned()),
            file_path: "src/grades.ts".to_owned(),
            line: 42,
            ast_hash: format!("sha256:{}", "a".repeat(64)),
            version: "1.0.0".to_owned(),
            runtime: "node20 / edge".to_owned(),
            purity: Purity::Pure,
            timeout_ms: 1500,
            permissions: vec!["fs:read".to_owned()],
            description: "Decides which grammar role applies.".to_owned(),
            tags: vec!["grammar".to_owned()],
            called_by: vec![CallerRef {
                fn_id: Some("src-main-run".to_owned()),
                name: "run".to_owned(),
                module: "src/main.ts".to_owned(),
                call_site: "src/main.ts:10".to_owned(),
            }],
            parameters: vec![Parameter {
                input_id: String::new(),
                name: "input".to_owned(),
                type_: "string".to_owned(),
                required: true,
                default_value: Some(json!({ "kind": "text", "limit": 10 })),
                description: "Raw input text.".to_owned(),
            }],
            steps: vec![
                Step {
                    input_ids: Vec::new(),
                    id: "step-1".to_owned(),
                    kind: StepKind::Call,
                    calls_fn_id: Some("src-parse-tokenize".to_owned()),
                    title: "Tokenize input".to_owned(),
                    code: "tokenize(input)".to_owned(),
                    inputs: vec!["input".to_owned()],
                    output: "tokens".to_owned(),
                    detail: "Splits text into tokens.".to_owned(),
                    line: None,
                    end_line: None,
                    code_hash: None,
                },
                Step {
                    input_ids: Vec::new(),
                    id: "step-2".to_owned(),
                    kind: StepKind::Return,
                    calls_fn_id: None,
                    title: "Return verdict".to_owned(),
                    code: "return verdict".to_owned(),
                    inputs: vec!["tokens".to_owned()],
                    output: "verdict".to_owned(),
                    detail: "Returns the selected role.".to_owned(),
                    line: None,
                    end_line: None,
                    code_hash: None,
                },
            ],
            returns: ReturnShape {
                type_: "object".to_owned(),
                fields: vec![ReturnField {
                    name: "role".to_owned(),
                    type_: "string".to_owned(),
                }],
            },
            errors: vec![ErrorSpec {
                code: "E_PARSE".to_owned(),
                status: Some(400),
                when: "input cannot be tokenized".to_owned(),
            }],
            source_code: "export function evaluateGrammarRole(input) { /* ... */ }".to_owned(),
        }
    }

    /// Wraps the sample record in a graph with all root-level fields populated.
    fn sample_graph() -> FnGraph {
        FnGraph {
            tool: "fnscope".to_owned(),
            schema_version: "1.0.0".to_owned(),
            generated_at: "2026-11-25T12:00:00Z".to_owned(),
            root_dir: "project".to_owned(),
            functions: vec![sample_record()],
        }
    }

    /// Recursively asserts that no Rust snake_case field name leaked into JSON.
    fn assert_no_snake_case_keys(value: &Value) {
        match value {
            Value::Object(map) => {
                for (key, child) in map {
                    assert!(!key.contains('_'), "snake_case key leaked into JSON: {key}");
                    assert_no_snake_case_keys(child);
                }
            }
            Value::Array(items) => {
                for item in items {
                    assert_no_snake_case_keys(item);
                }
            }
            _ => {}
        }
    }

    #[test]
    fn serialize_uses_exact_camel_case_keys() {
        let graph_json = serde_json::to_value(sample_graph()).expect("graph must serialize");
        let record_json = serde_json::to_value(sample_record()).expect("record must serialize");

        assert_eq!(graph_json["schemaVersion"], "1.0.0");
        assert_eq!(graph_json["generatedAt"], "2026-11-25T12:00:00Z");
        assert_eq!(graph_json["rootDir"], "project");
        assert_eq!(record_json["filePath"], "src/grades.ts");
        assert_eq!(record_json["astHash"], format!("sha256:{}", "a".repeat(64)));
        assert_eq!(record_json["timeoutMs"], 1500);
        assert_eq!(record_json["calledBy"][0]["fnId"], "src-main-run");
        assert_eq!(record_json["calledBy"][0]["callSite"], "src/main.ts:10");
        assert_eq!(record_json["parameters"][0]["type"], "string");
        assert_eq!(record_json["parameters"][0]["defaultValue"]["limit"], 10);
        assert_eq!(record_json["steps"][0]["callsFnId"], "src-parse-tokenize");
        assert_eq!(record_json["returns"]["fields"][0]["type"], "string");
        assert!(record_json["sourceCode"].is_string());

        assert_no_snake_case_keys(&graph_json);
        assert_no_snake_case_keys(&record_json);
    }

    #[test]
    fn enums_serialize_with_contract_spellings() {
        assert_eq!(serde_json::to_value(Purity::Pure).unwrap(), json!("pure"));
        assert_eq!(
            serde_json::to_value(Purity::SideEffect).unwrap(),
            json!("side-effect")
        );
        assert_eq!(serde_json::to_value(StepKind::Call).unwrap(), json!("call"));
        assert_eq!(
            serde_json::to_value(StepKind::Branch).unwrap(),
            json!("branch")
        );
        assert_eq!(
            serde_json::to_value(StepKind::Transform).unwrap(),
            json!("transform")
        );
        assert_eq!(
            serde_json::to_value(StepKind::Return).unwrap(),
            json!("return")
        );

        assert_eq!(
            serde_json::from_value::<Purity>(json!("side-effect")).unwrap(),
            Purity::SideEffect
        );
        assert_eq!(
            serde_json::from_value::<StepKind>(json!("transform")).unwrap(),
            StepKind::Transform
        );
    }

    #[test]
    fn graph_round_trips_through_json() {
        let graph = sample_graph();
        let json_text = serde_json::to_string(&graph).expect("graph must serialize");
        let decoded: FnGraph = serde_json::from_str(&json_text).expect("graph must deserialize");
        assert_eq!(decoded, graph);
    }

    #[test]
    fn missing_vector_fields_default_to_empty() {
        let graph: FnGraph = serde_json::from_value(json!({
            "tool": "fnscope",
            "schemaVersion": "1.0.0",
            "generatedAt": "",
            "rootDir": "project"
        }))
        .expect("older manifests may omit functions");
        assert!(graph.functions.is_empty());

        let ast_hash = format!("sha256:{}", "a".repeat(64));
        let record: FnRecord = serde_json::from_value(json!({
            "id": "f",
            "name": "f",
            "module": "m",
            "filePath": "f.ts",
            "line": 1,
            "astHash": ast_hash,
            "runtime": "universal",
            "purity": "pure",
            "timeoutMs": 0,
            "description": "",
            "sourceCode": "",
            "returns": { "type": "void" }
        }))
        .expect("older records may omit every vector field");
        assert_eq!(record.version, "1.0.0");
        assert!(record.permissions.is_empty());
        assert!(record.tags.is_empty());
        assert!(record.called_by.is_empty());
        assert!(record.parameters.is_empty());
        assert!(record.steps.is_empty());
        assert!(record.errors.is_empty());
        assert!(record.returns.fields.is_empty());
    }

    #[test]
    fn validate_accepts_a_well_formed_graph() {
        assert!(sample_graph().validate().is_ok());

        let mut empty = sample_graph();
        empty.functions.clear();
        assert!(empty.validate().is_ok(), "empty function lists are allowed");
    }

    #[test]
    fn validate_aggregates_every_problem() {
        let mut graph = sample_graph();
        graph.tool = "other-tool".to_owned();
        graph.schema_version = "2.0.0".to_owned();

        let duplicate_id = graph.functions[0].id.clone();
        let first_steps = graph.functions[0].steps.clone();
        let mut duplicate = sample_record();
        duplicate.id = duplicate_id;
        duplicate.ast_hash = "not-a-hash".to_owned();
        duplicate.line = 0;
        duplicate.module.clear();
        duplicate.file_path.clear();
        duplicate.steps = vec![
            Step {
                input_ids: Vec::new(),
                id: "step-1".to_owned(),
                ..first_steps[0].clone()
            },
            Step {
                input_ids: Vec::new(),
                id: "step-1".to_owned(),
                ..first_steps[1].clone()
            },
            Step {
                input_ids: Vec::new(),
                id: String::new(),
                ..first_steps[1].clone()
            },
        ];
        graph.functions.push(duplicate);

        let error = graph.validate().expect_err("faulty graph must be rejected");
        // Only faulted step indices appear: step-1 at index 0 is valid, so just
        // the duplicate at index 1 and the empty id at index 2 are reported.
        for fragment in [
            "tool",
            "fnscope",
            "schemaVersion",
            "1.0.0",
            "duplicated",
            "sha256",
            "64 hex",
            "line",
            "module",
            "filePath",
            "steps[1].id",
            "steps[2].id",
            "must not be empty",
        ] {
            assert!(
                error.contains(fragment),
                "aggregated error must mention {fragment:?}:\n{error}"
            );
        }
    }

    #[test]
    fn validate_rejects_malformed_hashes() {
        let bad_hashes = [
            String::new(),
            "sha256:".to_owned(),
            format!("sha256:{}", "z".repeat(64)),
            format!("sha256:{}", "a".repeat(63)),
            format!("md5:{}", "a".repeat(64)),
        ];
        for bad_hash in bad_hashes {
            let mut graph = sample_graph();
            graph.functions[0].ast_hash = bad_hash.clone();
            assert!(
                graph.validate().is_err(),
                "bad astHash must be rejected: {bad_hash:?}"
            );
        }

        let mut graph = sample_graph();
        graph.functions[0].ast_hash = format!("sha256:{}", "Ab09".repeat(16));
        assert!(graph.validate().is_ok(), "uppercase hex digits are valid");
    }

    #[test]
    fn enrichment_cache_round_trips() {
        let mut entries = BTreeMap::new();
        entries.insert(
            format!("sha256:{}", "b".repeat(64)),
            EnrichEntry {
                description: Some("Cached purpose.".to_owned()),
                step_titles: vec!["Tokenize".to_owned(), "Return".to_owned()],
                step_details: vec!["Split input.".to_owned(), "Produce result.".to_owned()],
                defaults: BTreeMap::from([("limit".to_owned(), json!(10))]),
                tags: vec!["cached".to_owned()],
            },
        );
        let cache = EnrichCache {
            version: 1,
            entries,
        };

        let cache_json = serde_json::to_value(&cache).expect("cache must serialize");
        assert!(cache_json.to_string().contains("stepTitles"));
        assert!(cache_json.to_string().contains("stepDetails"));
        assert_no_snake_case_keys(&cache_json);

        let decoded: EnrichCache =
            serde_json::from_value(cache_json).expect("cache must deserialize");
        assert_eq!(decoded, cache);
    }

    #[test]
    fn invoke_messages_use_fn_id_and_duration_ms() {
        let request = InvokeRequest {
            fn_id: "src-grades-evaluateGrammarRole".to_owned(),
            args: json!({ "input": "hello" }),
            class_name: Some("Grader".to_owned()),
            receiver_args: Some(json!({ "factor": 2 })),
            live: None,
            calls: None,
        };
        let request_json = serde_json::to_value(&request).expect("request must serialize");
        assert_eq!(request_json["fnId"], "src-grades-evaluateGrammarRole");
        assert!(request_json.get("fn_id").is_none());
        assert_eq!(request_json["className"], "Grader");
        assert_eq!(request_json["receiverArgs"]["factor"], 2);
        let decoded_request: InvokeRequest =
            serde_json::from_value(request_json).expect("request must deserialize");
        assert_eq!(decoded_request, request);

        let response = InvokeResponse {
            ok: true,
            fn_id: Some("src-grades-evaluateGrammarRole".to_owned()),
            data: Some(json!({ "role": "noun" })),
            error: None,
            trace: BTreeMap::from([(
                "step-1".to_owned(),
                TraceEntry {
                    status: "simulated".to_owned(),
                    output: "tokens".to_owned(),
                    fn_id: Some("src-grades-evaluateGrammarRole".to_owned()),
                    step_id: Some("src-grades-evaluateGrammarRole:step-1".to_owned()),
                    input_ids: vec!["src-grades-evaluateGrammarRole:input:input".to_owned()],
                },
            )]),
            duration_ms: 12.5,
        };
        let response_json = serde_json::to_value(&response).expect("response must serialize");
        assert_eq!(response_json["durationMs"], 12.5);
        assert_eq!(response_json["fnId"], "src-grades-evaluateGrammarRole");
        assert_eq!(
            response_json["trace"]["step-1"]["stepId"],
            "src-grades-evaluateGrammarRole:step-1"
        );
        assert_eq!(
            response_json["trace"]["step-1"]["inputIds"][0],
            "src-grades-evaluateGrammarRole:input:input"
        );
        assert!(response_json.get("duration_ms").is_none());
        let decoded_response: InvokeResponse =
            serde_json::from_value(response_json).expect("response must deserialize");
        assert_eq!(decoded_response, response);
    }

    #[test]
    fn return_shape_default_is_void() {
        let shape = ReturnShape::default();
        assert_eq!(shape.type_, "void");
        assert!(shape.fields.is_empty());
    }

    #[test]
    fn blueprint_round_trips_through_camel_case() {
        let blueprint = ProjectBlueprint {
            name: "orders".to_owned(),
            language: "TypeScript".to_owned(),
            framework: Some("NestJS".to_owned()),
            database: Some("PostgreSQL".to_owned()),
            notes: Some("orders API".to_owned()),
        };
        let json = serde_json::to_value(&blueprint).expect("blueprint must serialize");
        assert_eq!(json["name"], "orders");
        assert_eq!(json["language"], "TypeScript");
        assert_eq!(json["framework"], "NestJS");
        assert_eq!(json["database"], "PostgreSQL");
        assert_eq!(json["notes"], "orders API");
        assert_no_snake_case_keys(&json);
        let decoded: ProjectBlueprint = serde_json::from_value(json).expect("must deserialize");
        assert_eq!(decoded, blueprint);
    }

    #[test]
    fn blueprint_omits_empty_options() {
        let blueprint = ProjectBlueprint {
            name: "demo".to_owned(),
            language: "Rust".to_owned(),
            framework: None,
            database: None,
            notes: None,
        };
        let json = serde_json::to_value(&blueprint).expect("blueprint must serialize");
        assert!(json.get("framework").is_none());
        assert!(json.get("database").is_none());
        assert!(json.get("notes").is_none());
    }

    #[test]
    fn blueprint_normalizes_whitespace_and_empties() {
        let blueprint = ProjectBlueprint {
            name: "  demo  ".to_owned(),
            language: " Rust ".to_owned(),
            framework: Some("  Axum  ".to_owned()),
            database: Some("   ".to_owned()),
            notes: None,
        };
        let normalized = blueprint.normalized();
        assert_eq!(normalized.name, "demo");
        assert_eq!(normalized.language, "Rust");
        assert_eq!(normalized.framework.as_deref(), Some("Axum"));
        assert_eq!(
            normalized.database, None,
            "whitespace-only optional must become None"
        );
        assert_eq!(normalized.notes, None);
    }

    #[test]
    fn blueprint_rejects_blank_name_or_language() {
        let blank_name = ProjectBlueprint {
            name: "  ".to_owned(),
            language: "Go".to_owned(),
            framework: None,
            database: None,
            notes: None,
        };
        assert!(blank_name.validate().is_err());

        let blank_language = ProjectBlueprint {
            name: "demo".to_owned(),
            language: String::new(),
            framework: None,
            database: None,
            notes: None,
        };
        assert!(blank_language.validate().is_err());

        let freeform = ProjectBlueprint {
            name: "demo".to_owned(),
            language: "Elixir".to_owned(),
            framework: Some("Phoenix".to_owned()),
            database: Some("SurrealDB".to_owned()),
            notes: None,
        };
        assert!(
            freeform.validate().is_ok(),
            "freeform values must never be rejected against a fixed list"
        );
    }

    #[test]
    fn blueprint_rejects_a_name_that_is_not_one_component() {
        for name in ["..", ".", "../escape", "a/b", "a\\b"] {
            let blueprint = ProjectBlueprint {
                name: name.to_owned(),
                language: "Rust".to_owned(),
                framework: None,
                database: None,
                notes: None,
            };
            assert!(
                blueprint.validate().is_err(),
                "{name:?} must not be accepted as a project name"
            );
        }
    }

    /// Builds a schema with one relation so serialization covers every renamed key.
    fn sample_schema() -> SchemaRecord {
        let mut constraints = BTreeMap::new();
        constraints.insert("unique".to_owned(), json!(true));
        constraints.insert("min".to_owned(), json!(0));
        SchemaRecord {
            id: "sch_demo".to_owned(),
            name: "Wallet".to_owned(),
            description: Some("Money held by one user.".to_owned()),
            fields: vec![SchemaField {
                id: "fld_balance".to_owned(),
                name: "balance".to_owned(),
                field_type: "money".to_owned(),
                required: true,
                constraints,
            }],
            relations: vec![SchemaRelation {
                id: "rel_owner".to_owned(),
                kind: "belongsTo".to_owned(),
                target_schema_id: "sch_user".to_owned(),
                source_field: None,
                label: Some("owner".to_owned()),
            }],
            origin: "scanned".to_owned(),
            source_file: Some("prisma/schema.prisma".to_owned()),
        }
    }

    #[test]
    fn schema_round_trips_with_exact_camel_case_keys() {
        let schema = sample_schema();
        let encoded = serde_json::to_value(&schema).expect("schema must serialize");
        assert_eq!(encoded["fields"][0]["fieldType"], "money");
        assert_eq!(encoded["relations"][0]["targetSchemaId"], "sch_user");
        assert_eq!(encoded["fields"][0]["constraints"]["unique"], true);
        assert_eq!(encoded["origin"], "scanned");
        assert_eq!(encoded["sourceFile"], "prisma/schema.prisma");
        assert_no_snake_case_keys(&encoded);

        let decoded: SchemaRecord =
            serde_json::from_value(encoded).expect("schema must deserialize");
        assert_eq!(decoded, schema);
    }

    #[test]
    fn schema_json_without_origin_reads_as_authored() {
        let decoded: SchemaRecord = serde_json::from_value(json!({
            "id": "sch_user",
            "name": "User",
            "fields": [{ "id": "fld_email", "name": "email", "fieldType": "string" }],
            "relations": []
        }))
        .expect("old schema JSON must still deserialize");
        assert_eq!(decoded.origin, "authored");
        assert_eq!(decoded.source_file, None);
    }

    #[test]
    fn function_schema_link_serializes_camel_case_ids() {
        let link = FunctionSchemaLink {
            fn_id: "fn-scan".to_owned(),
            schema_id: "sch_user".to_owned(),
            kind: "reads".to_owned(),
        };
        let encoded = serde_json::to_value(&link).expect("link must serialize");
        assert_eq!(encoded["fnId"], "fn-scan");
        assert_eq!(encoded["schemaId"], "sch_user");
        assert_eq!(encoded["kind"], "reads");
        assert_no_snake_case_keys(&encoded);
    }

    #[test]
    fn schema_defaults_allow_a_minimal_body_and_generate_ids_once() {
        let mut schema: SchemaRecord = serde_json::from_value(json!({
            "name": "User",
            "fields": [{ "name": "email", "fieldType": "string" }],
            "relations": [{ "kind": "hasMany", "targetSchemaId": "sch_wallet" }]
        }))
        .expect("id, required and constraints are optional");
        assert!(schema.id.is_empty());
        assert!(schema.validate().is_err(), "an empty schema id is invalid");

        schema.ensure_ids();
        assert!(schema.id.starts_with("sch_"));
        assert!(schema.fields[0].id.starts_with("fld_"));
        assert!(schema.relations[0].id.starts_with("rel_"));
        let generated = schema.clone();
        schema.ensure_ids();
        assert_eq!(schema, generated, "ensure_ids must never regenerate an id");
        assert!(schema.validate().is_ok());
    }

    #[test]
    fn schema_accepts_freeform_types_kinds_and_constraints() {
        let mut schema = sample_schema();
        schema.fields[0].field_type = "postal-code".to_owned();
        schema.relations[0].kind = "manyToMany".to_owned();
        schema.relations[0].target_schema_id = schema.id.clone();
        schema.fields[0]
            .constraints
            .insert("tags".to_owned(), json!(["pii"]));
        assert!(
            schema.validate().is_ok(),
            "freeform values and self-relations must be accepted"
        );
    }

    #[test]
    fn schema_rejects_blank_and_duplicate_fields() {
        let mut blank_name = sample_schema();
        blank_name.name = "  ".to_owned();
        assert!(blank_name.validate().is_err());

        let mut blank_type = sample_schema();
        blank_type.fields[0].field_type = " ".to_owned();
        assert!(blank_type.validate().is_err());

        let mut duplicate_name = sample_schema();
        duplicate_name.fields.push(SchemaField {
            id: "fld_other".to_owned(),
            name: " BALANCE ".to_owned(),
            field_type: "integer".to_owned(),
            required: false,
            constraints: BTreeMap::new(),
        });
        assert!(duplicate_name.validate().is_err());

        let mut duplicate_id = sample_schema();
        duplicate_id.fields.push(SchemaField {
            id: "fld_balance".to_owned(),
            name: "other".to_owned(),
            field_type: "string".to_owned(),
            required: false,
            constraints: BTreeMap::new(),
        });
        assert!(duplicate_id.validate().is_err());
    }

    #[test]
    fn schema_rejects_unsafe_ids_and_blank_relation_kinds() {
        let mut unsafe_id = sample_schema();
        unsafe_id.id = "../escape".to_owned();
        assert!(unsafe_id.validate().is_err());

        let mut unsafe_target = sample_schema();
        unsafe_target.relations[0].target_schema_id = "a b".to_owned();
        assert!(unsafe_target.validate().is_err());

        let mut blank_kind = sample_schema();
        blank_kind.relations[0].kind = "".to_owned();
        assert!(blank_kind.validate().is_err());
    }

    /// Builds a draft with one input, one step and one schema edge.
    fn sample_draft() -> DraftFnRecord {
        DraftFnRecord {
            id: "dfn_checkout".to_owned(),
            kind: "controller".to_owned(),
            name: "POST /checkout".to_owned(),
            module: Some("orders".to_owned()),
            description: Some("Places an order.".to_owned()),
            inputs: vec![DraftFnInput {
                id: "inp_amount".to_owned(),
                name: "amount".to_owned(),
                field_type: "money".to_owned(),
                required: true,
                default: Some("0".to_owned()),
            }],
            steps: vec![DraftFnStep {
                id: "stp_charge".to_owned(),
                title: "Charge the card".to_owned(),
                detail: "Calls the payment provider.".to_owned(),
                ..Default::default()
            }],
            returns: "Order".to_owned(),
            errors: vec!["card declined".to_owned()],
            edges: vec![FnSchemaEdge {
                id: "fse_order".to_owned(),
                fn_id: "dfn_checkout".to_owned(),
                target_kind: "schema".to_owned(),
                target_id: "sch_order".to_owned(),
                kind: "mutates".to_owned(),
                label: Some("writes".to_owned()),
            }],
        }
    }

    #[test]
    fn draft_round_trips_with_exact_camel_case_keys() {
        let draft = sample_draft();
        let encoded = serde_json::to_value(&draft).expect("draft must serialize");
        assert_eq!(encoded["id"], "dfn_checkout");
        assert_eq!(encoded["inputs"][0]["fieldType"], "money");
        assert_eq!(encoded["inputs"][0]["default"], "0");
        assert_eq!(encoded["edges"][0]["fnId"], "dfn_checkout");
        assert_eq!(encoded["edges"][0]["targetKind"], "schema");
        assert_eq!(encoded["edges"][0]["targetId"], "sch_order");
        assert_eq!(encoded["edges"][0]["targetSchemaId"], "sch_order");
        assert_eq!(encoded["returns"], "Order");
        assert_eq!(encoded["errors"][0], "card declined");
        assert_no_snake_case_keys(&encoded);

        let decoded: DraftFnRecord =
            serde_json::from_value(encoded).expect("draft must deserialize");
        assert_eq!(decoded, draft);
    }

    #[test]
    fn draft_defaults_allow_a_minimal_body_and_generate_ids_once() {
        let mut draft: DraftFnRecord = serde_json::from_value(json!({
            "kind": "service",
            "name": "CheckoutService",
            "inputs": [{"name": "amount", "fieldType": "money"}],
            "steps": [{"title": "Validate cart"}],
            "edges": [{"targetSchemaId": "sch_order", "kind": "reads"}]
        }))
        .expect("id, required, detail, default, returns and errors are optional");
        assert!(draft.id.is_empty());
        assert!(draft.module.is_none());
        assert!(draft.validate().is_err(), "an empty draft id is invalid");

        draft.ensure_ids();
        assert!(draft.id.starts_with("dfn_"));
        assert!(draft.inputs[0].id.starts_with("inp_"));
        assert!(draft.steps[0].id.starts_with("stp_"));
        assert!(draft.edges[0].id.starts_with("fse_"));
        assert_eq!(
            draft.edges[0].fn_id, draft.id,
            "ensure_ids must stamp the edge owner"
        );
        let generated = draft.clone();
        draft.ensure_ids();
        assert_eq!(draft, generated, "ensure_ids must never regenerate an id");
        assert!(draft.validate().is_ok());
    }

    #[test]
    fn draft_accepts_freeform_kinds_labels_and_custom_types() {
        let mut draft = sample_draft();
        draft.kind = "workflow".to_owned();
        draft.inputs[0].field_type = "postal-code".to_owned();
        draft.edges[0].kind = "archives".to_owned();
        draft.edges[0].label = Some("nightly sweep".to_owned());
        assert!(
            draft.validate().is_ok(),
            "freeform kinds, labels and types must be accepted"
        );
    }

    #[test]
    fn draft_rejects_blank_names_kinds_types_and_titles() {
        let cases: [fn(&mut DraftFnRecord); 8] = [
            |draft: &mut DraftFnRecord| draft.name = "  ".to_owned(),
            |draft: &mut DraftFnRecord| draft.kind = String::new(),
            |draft: &mut DraftFnRecord| draft.inputs[0].name = " ".to_owned(),
            |draft: &mut DraftFnRecord| draft.inputs[0].field_type = " ".to_owned(),
            |draft: &mut DraftFnRecord| draft.steps[0].title = " ".to_owned(),
            |draft: &mut DraftFnRecord| draft.edges[0].kind = String::new(),
            |draft: &mut DraftFnRecord| draft.edges[0].target_id = " ".to_owned(),
            |draft: &mut DraftFnRecord| draft.edges[0].fn_id = "dfn_other".to_owned(),
        ];
        for break_it in cases {
            let mut draft = sample_draft();
            break_it(&mut draft);
            assert!(
                draft.validate().is_err(),
                "blank text and foreign edge ownership must be rejected"
            );
        }
    }

    #[test]
    fn draft_edges_accept_legacy_and_peer_draft_targets_and_round_trip() {
        let draft: DraftFnRecord = serde_json::from_value(json!({
            "id": "dfn_create",
            "kind": "service",
            "name": "createReservation",
            "edges": [
                { "targetSchemaId": "sch_order", "kind": "reads" },
                { "targetDraftId": "dfn_validate", "kind": "calls" },
                { "targetKind": "draft", "targetId": "dfn_total", "kind": "calls" }
            ]
        }))
        .expect("legacy and typed edge targets deserialize");
        assert_eq!(draft.edges[0].target_kind, "schema");
        assert_eq!(draft.edges[0].target_id, "sch_order");
        assert_eq!(draft.edges[1].target_kind, "draft");
        assert_eq!(draft.edges[1].target_id, "dfn_validate");
        assert_eq!(draft.edges[2].target_kind, "draft");
        assert_eq!(draft.edges[2].target_id, "dfn_total");

        let encoded = serde_json::to_value(&draft).expect("serialize draft");
        assert_eq!(encoded["edges"][0]["targetKind"], "schema");
        assert_eq!(encoded["edges"][0]["targetId"], "sch_order");
        assert_eq!(encoded["edges"][0]["targetSchemaId"], "sch_order");
        assert_eq!(encoded["edges"][1]["targetKind"], "draft");
        assert_eq!(encoded["edges"][1]["targetId"], "dfn_validate");
        assert_eq!(encoded["edges"][1]["targetDraftId"], "dfn_validate");
        assert!(encoded["edges"][1].get("targetSchemaId").is_none());
        assert_eq!(
            serde_json::from_value::<DraftFnRecord>(encoded).expect("round trip"),
            draft
        );
    }

    #[test]
    fn schema_relation_preserves_source_field_and_field_alias() {
        let relation: SchemaRelation = serde_json::from_value(json!({
            "kind": "belongsTo",
            "targetSchemaId": "sch_guest",
            "field": "guestId",
            "label": "guest"
        }))
        .expect("field alias");
        assert_eq!(relation.source_field.as_deref(), Some("guestId"));
        let encoded = serde_json::to_value(&relation).expect("serialize");
        assert_eq!(encoded["sourceField"], "guestId");
        assert!(encoded.get("field").is_none());
        let canonical: SchemaRelation = serde_json::from_value(json!({
            "kind": "hasMany",
            "targetSchemaId": "sch_booking",
            "sourceField": "reservationId"
        }))
        .expect("sourceField");
        assert_eq!(canonical.source_field.as_deref(), Some("reservationId"));
        let mut record = sample_schema();
        record.relations = vec![canonical];
        assert_eq!(
            record.normalized().relations[0].source_field.as_deref(),
            Some("reservationId")
        );
    }

    #[test]
    fn draft_rejects_duplicates_unsafe_ids_and_normalizes_whitespace() {
        let mut duplicate_name = sample_draft();
        duplicate_name.inputs.push(DraftFnInput {
            id: "inp_other".to_owned(),
            name: " AMOUNT ".to_owned(),
            field_type: "money".to_owned(),
            required: false,
            default: None,
        });
        assert!(duplicate_name.validate().is_err());

        let mut duplicate_input_id = sample_draft();
        duplicate_input_id.inputs.push(DraftFnInput {
            id: "inp_amount".to_owned(),
            name: "other".to_owned(),
            field_type: "money".to_owned(),
            required: false,
            default: None,
        });
        assert!(duplicate_input_id.validate().is_err());

        let mut unsafe_id = sample_draft();
        unsafe_id.id = "../escape".to_owned();
        unsafe_id.edges[0].fn_id = unsafe_id.id.clone();
        assert!(unsafe_id.validate().is_err());

        let mut padded = sample_draft();
        padded.name = "  POST /checkout ".to_owned();
        padded.module = Some("  orders  ".to_owned());
        padded.inputs[0].default = Some("   ".to_owned());
        padded.errors = vec!["  card declined  ".to_owned(), "   ".to_owned()];
        let normalized = padded.normalized();
        assert_eq!(normalized.name, "POST /checkout");
        assert_eq!(normalized.module.as_deref(), Some("orders"));
        assert_eq!(normalized.inputs[0].default, None);
        assert_eq!(normalized.errors, vec!["card declined".to_owned()]);
        assert!(normalized.validate().is_ok());
    }

    #[test]
    fn blueprint_snapshot_round_trips_with_exact_camel_case_keys() {
        let snapshot = BlueprintSnapshot {
            blueprint: Some(ProjectBlueprint {
                name: "orders".to_owned(),
                language: "Rust".to_owned(),
                framework: Some("Axum".to_owned()),
                database: None,
                notes: None,
            }),
            schemas: vec![sample_schema()],
            drafts: vec![sample_draft()],
        };
        let encoded = serde_json::to_value(&snapshot).expect("snapshot must serialize");
        assert_eq!(encoded["schemas"][0]["fields"][0]["fieldType"], "money");
        assert_eq!(encoded["drafts"][0]["edges"][0]["fnId"], "dfn_checkout");
        assert!(
            encoded.get("findings").is_none(),
            "a snapshot has no findings"
        );
        assert_no_snake_case_keys(&encoded);

        let decoded: BlueprintSnapshot =
            serde_json::from_value(encoded).expect("snapshot must deserialize");
        assert_eq!(decoded, snapshot);
    }

    #[test]
    fn blueprint_finding_round_trips_with_and_without_a_patch() {
        let finding = BlueprintFinding {
            id: "fnd_money_as_float_fld_balance".to_owned(),
            severity: "warning".to_owned(),
            rule: "money_as_float".to_owned(),
            target_id: "fld_balance".to_owned(),
            target_kind: "field".to_owned(),
            message: "balance uses a float type".to_owned(),
            patch: Some(BlueprintPatch {
                resource: "schema".to_owned(),
                id: "sch_wallet".to_owned(),
                body: serde_json::json!({ "id": "sch_wallet", "name": "Wallet" }),
            }),
        };
        let encoded = serde_json::to_value(&finding).expect("finding must serialize");
        assert_eq!(encoded["targetId"], "fld_balance");
        assert_eq!(encoded["targetKind"], "field");
        assert_eq!(encoded["patch"]["id"], "sch_wallet");
        assert_no_snake_case_keys(&encoded);
        let decoded: BlueprintFinding =
            serde_json::from_value(encoded).expect("finding must deserialize");
        assert_eq!(decoded, finding);

        let bare = serde_json::json!({
            "id": "fnd_draft_not_wired_dfn_x",
            "severity": "info",
            "rule": "draft_not_wired",
            "targetId": "dfn_x",
            "targetKind": "draft",
            "message": "draft has no edges"
        });
        let decoded: BlueprintFinding = serde_json::from_value(bare).expect("patch is optional");
        assert_eq!(decoded.patch, None);
    }

    #[test]
    fn tool_mode_cookbooks_stay_within_their_inline_budgets() {
        let cli = builtin_skill(CLI_SKILL_ID).expect("cli cookbook");
        let mcp = builtin_skill(MCP_SKILL_ID).expect("mcp cookbook");
        let code = builtin_skill(CODE_SKILL_ID).expect("code cookbook");
        assert!(cli.builtin && mcp.builtin && code.builtin);
        assert!(
            cli.instructions.len() <= 4_500,
            "fnscope-cli is {} chars",
            cli.instructions.len()
        );
        assert!(
            mcp.instructions.len() <= 3_200,
            "fnscope-mcp is {} chars",
            mcp.instructions.len()
        );
        assert!(
            code.instructions.len() <= 4_500,
            "fnscope-code is {} chars",
            code.instructions.len()
        );
        // The CLI cookbook never teaches an MCP entry point.
        for forbidden in ["fnscope_", "tools.discover", "fnscope MCP server"] {
            assert!(!cli.instructions.contains(forbidden), "leaked {forbidden}");
        }
        // The Code cookbook teaches only the SDK, never another transport's commands.
        for forbidden in [
            "fnscope_",
            "tools.discover",
            "fnscope tool call",
            "fnscope tool batch",
            "fnscope skill get",
            "MCP",
            "CLI",
        ] {
            assert!(
                !code.instructions.contains(forbidden),
                "fnscope-code leaked {forbidden}"
            );
        }
        // Verified limits, shapes and gotchas that cost live benchmark steps.
        for needle in [
            "JavaScript only",
            "TypeScript is rejected",
            "100,000-character source",
            "120 s timeout",
            "120\n  nested calls",
            "256 MB memory including ArrayBuffers",
            "1 MB JS stack",
            "4 MB result/output",
            "process",
            "fetch",
            "import('node:*')",
            "permission_unavailable",
            "do not\n  retry mutating calls in plan mode",
            "Without a live UI",
            "ui.*",
            "app.*",
            "workspace.read_file",
            "{ path, lines, offset, limit, truncated, text, root }",
            ".content",
            "workspace.list_dir",
            "Array.isArray",
            "fnscope.list()",
            "blueprint.upsertSchema",
            "targetSchemaId",
            "sch_...",
            "duplicate field sourceField",
            "both `field` and `sourceField`",
            "blueprint.upsertDraft",
            "command",
            "query",
            "handler",
            "helper",
            "edgeCount: 0",
            "blueprint.wireEdge",
            "one target form only",
            "targetDraftId",
            "targetKind`+`targetId",
            "workspace.generateCode",
            "skeleton `.txt`",
            "workspace.write_file",
            "./models.ts",
            "import type",
            "end-of-script rescan",
            "Trust successful mutations",
            "unless an error says state changed",
            "const s = await fnscope.blueprint.upsertSchema",
            "fnscope.plan.upsert",
            "catch (err)",
            "err.summary",
            "fnscope.describe",
            "fnscope.log",
            "trigger 0 filesystem",
            "GraphChanged",
            "1-3 `code.run`",
        ] {
            assert!(
                code.instructions.contains(needle),
                "fnscope-code lacks {needle}"
            );
        }
    }

    #[test]
    fn builtin_skills_resolve_by_slug_and_surface_per_mode() {
        for id in [DEFAULT_SKILL_ID, CLI_SKILL_ID, MCP_SKILL_ID, CODE_SKILL_ID] {
            assert!(is_builtin_skill_id(id), "{id}");
            assert_eq!(builtin_skill(id).expect("builtin").id, id);
        }
        assert_eq!(builtin_skill("  ").expect("default").id, DEFAULT_SKILL_ID);
        assert!(builtin_skill("fnscope-nope").is_none());
        assert!(!is_builtin_skill_id("skill_abc"));
        assert_eq!(builtin_skills().len(), 4);

        assert!(builtin_skill_in_mode(CLI_SKILL_ID, "cli"));
        assert!(!builtin_skill_in_mode(CLI_SKILL_ID, "mcp"));
        assert!(!builtin_skill_in_mode(CLI_SKILL_ID, "code"));
        assert!(builtin_skill_in_mode(MCP_SKILL_ID, "mcp"));
        assert!(!builtin_skill_in_mode(MCP_SKILL_ID, "cli"));
        assert!(!builtin_skill_in_mode(MCP_SKILL_ID, "code"));
        assert!(builtin_skill_in_mode(CLI_SKILL_ID, "both"));
        assert!(builtin_skill_in_mode(MCP_SKILL_ID, "both"));
        assert!(!builtin_skill_in_mode(CODE_SKILL_ID, "both"));
        assert!(builtin_skill_in_mode(CODE_SKILL_ID, "code"));
        assert!(!builtin_skill_in_mode(CODE_SKILL_ID, "mcp"));
        assert!(!builtin_skill_in_mode(CODE_SKILL_ID, "cli"));
        assert!(builtin_skill_in_mode(DEFAULT_SKILL_ID, "cli"));
        // An unknown saved value behaves like the MCP default.
        assert!(!builtin_skill_in_mode(CLI_SKILL_ID, "shell"));
        assert!(builtin_skill_in_mode(MCP_SKILL_ID, "shell"));
        assert!(!builtin_skill_in_mode(CODE_SKILL_ID, "shell"));
    }

    #[test]
    fn builtin_skill_folders_keep_their_own_slugs() {
        let cli = builtin_skill(CLI_SKILL_ID).expect("cli");
        let mcp = builtin_skill(MCP_SKILL_ID).expect("mcp");
        let code = builtin_skill(CODE_SKILL_ID).expect("code");
        assert_eq!(skill_folder_slug(&default_skill()), DEFAULT_SKILL_ID);
        assert_eq!(skill_folder_slug(&cli), CLI_SKILL_ID);
        assert_eq!(skill_folder_slug(&mcp), MCP_SKILL_ID);
        assert_eq!(skill_folder_slug(&code), CODE_SKILL_ID);
    }
}

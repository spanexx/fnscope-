# fnscope â€” locked Rust integration contract

Every agent MUST code exactly against this contract. Do not rename types, fields, or functions.
Serde uses `rename_all = "camelCase"` where noted; `type` fields are renamed explicitly.
All public structs derive `Clone, Debug, Serialize, Deserialize, PartialEq` unless stated otherwise.

## 1. `fnscope-model` â€” JSON schema (crate owns its own Cargo.toml + lib.rs)

```rust
pub enum Purity { Pure, SideEffect }          // serde: "pure" | "side-effect"
pub enum StepKind { Call, Branch, Transform, Return } // serde lowercase

pub struct FnGraph {
    pub tool: String,             // always "fnscope"
    pub schema_version: String,   // serde "schemaVersion", always "1.0.0"
    pub generated_at: String,     // serde "generatedAt", RFC3339 UTC
    pub root_dir: String,         // serde "rootDir"
    pub functions: Vec<FnRecord>,
}

pub struct FnRecord {
    pub id: String,               // fnId, graph-wide primary key
    pub name: String, pub module: String,
    pub class_name: Option<String>, // serde "className", omitted when unknown
    pub file_path: String,        // serde "filePath"
    pub line: usize,
    pub ast_hash: String,         // serde "astHash", "sha256:<64 hex>"
    pub version: String,          // default "1.0.0"
    pub runtime: String,          // e.g. "node20 / edge", "universal"
    pub purity: Purity,
    pub timeout_ms: u64,          // serde "timeoutMs"
    pub permissions: Vec<String>,
    pub description: String,
    pub tags: Vec<String>,
    pub called_by: Vec<CallerRef>,// serde "calledBy"
    pub parameters: Vec<Parameter>,
    pub steps: Vec<Step>,
    pub returns: ReturnShape,
    pub errors: Vec<ErrorSpec>,
    pub source_code: String,      // serde "sourceCode"
}

pub struct CallerRef {
    pub fn_id: Option<String>,    // serde "fnId", null for external entrypoint
    pub name: String, pub module: String, pub call_site: String, // serde "callSite"
}
pub struct Parameter {
    pub name: String,
    pub input_id: String,         // serde "inputId", stable within the fn; default ""
    #[serde(rename = "type")] pub type_: String,
    pub required: bool,
    pub default_value: Option<serde_json::Value>, // serde "defaultValue"
    pub description: String,
}
pub struct Step {
    pub id: String,               // stepId, "step-1", "step-2", ...
    pub kind: StepKind,
    pub calls_fn_id: Option<String>, // serde "callsFnId"
    pub title: String, pub code: String,
    pub inputs: Vec<String>, pub output: String, pub detail: String,
    pub input_ids: Vec<String>,   // serde "inputIds", default []
}
pub struct ReturnShape {
    #[serde(rename = "type")] pub type_: String,
    pub fields: Vec<ReturnField>,
}
pub struct ReturnField {
    pub name: String,
    #[serde(rename = "type")] pub type_: String,
}
pub struct ErrorSpec { pub code: String, pub status: Option<u16>, pub when: String }

// Enrichment cache (separate file .fnscope/enrich-cache.json)
pub struct EnrichCache { pub version: u32, pub entries: std::collections::BTreeMap<String, EnrichEntry> }
pub struct EnrichEntry {
    pub description: Option<String>,
    pub step_titles: Vec<String>, pub step_details: Vec<String>,
    pub defaults: std::collections::BTreeMap<String, serde_json::Value>,
    pub tags: Vec<String>,
}

// Invoke API
pub struct InvokeRequest {
    pub fn_id: String,                          // serde "fnId"
    pub args: serde_json::Value,
    pub class_name: Option<String>,             // serde "className", optional
    pub receiver_args: Option<serde_json::Value>, // serde "receiverArgs", optional
}
pub struct InvokeResponse {
    pub ok: bool,
    pub fn_id: Option<String>,    // serde "fnId", optional
    pub data: Option<serde_json::Value>,
    pub error: Option<String>,
    pub trace: std::collections::BTreeMap<String, TraceEntry>,
    pub duration_ms: f64,         // serde "durationMs"
}
pub struct TraceEntry {
    pub status: String,
    pub output: String,
    pub fn_id: Option<String>,    // serde "fnId", optional
    pub step_id: Option<String>,  // serde "stepId", global "fnId:stepId"
    pub input_ids: Vec<String>,   // serde "inputIds", default []
}

impl FnGraph {
    pub fn validate(&self) -> Result<(), String>; // tool, schemaVersion, unique ids, step ids, "sha256:" prefix
}
```

Identity: `FnRecord.id` is the fnId. `Step.id` is the stepId scoped to its function; the global
identity is `(fnId, stepId)` and traces serialize it as `stepId: "fnId:stepId"`. `Parameter.inputId`
is the stable input id, and `Step.inputIds` links a step to the declared inputs it reads. All three
additions are optional/defaulted so older manifests and cached graphs still load.

## 2. `fnscope-parser` â€” shared types (orchestrator owns `src/types.rs` and `src/lib.rs`)

```rust
pub enum Lang { TypeScript, Tsx, JavaScript, Jsx }
pub enum FnKind { Declaration, Arrow, Method }

pub struct DiscoveredFn {
    pub name: String,             // bare name: "evaluateGrammarRole"
    pub qualified_name: String,   // "ClassName.method" or bare name
    pub kind: FnKind,
    pub line: usize,              // 1-based
    pub end_line: usize,
    pub source_code: String,      // exact source slice from first to last byte of node
    pub parameters: Vec<Parameter>,
    pub returns: ReturnShape,
    pub doc_description: Option<String>, // JSDoc or leading // comment text
    pub tags: Vec<String>,        // @tags from JSDoc
    pub is_async: bool,
    pub class_name: Option<String>,
}

pub struct BodyAnalysis {
    pub steps: Vec<Step>,
    pub errors: Vec<ErrorSpec>,
    pub purity: Purity,
    pub permissions: Vec<String>,
    pub callee_names: Vec<String>, // raw callee identifiers, in step order
    pub timeout_ms: u64,
    pub runtime: String,
}

// J02 owns src/discover.rs; J03 owns src/body.rs
pub fn discover::discover(lang: Lang, source: &str, relative_path: &str) -> Vec<DiscoveredFn>;
pub fn body::analyze(found: &DiscoveredFn, lang: Lang, source: &str, known_names: &[String]) -> BodyAnalysis;
```

`known_names` is the list of bare/qualified function names discovered in the whole file set; if a callee name matches one, that step's `callsFnId` must be the **name** (core later maps name -> id).

## 3. `fnscope-core` â€” scanner (J04 owns whole crate)

```rust
pub struct ScanOptions {
    pub target_dir: std::path::PathBuf,
    pub includes: Vec<String>,    // default ["**/*.ts","**/*.tsx","**/*.js","**/*.jsx"]
    pub excludes: Vec<String>,    // default ["**/node_modules/**","**/dist/**","**/*.test.ts","**/*.spec.ts", ...]
}
impl Default for ScanOptions { /* also target_dir = "." */ }

pub struct ScanReport {
    pub manifest_path: std::path::PathBuf,
    pub function_count: usize,
    pub file_count: usize,
    pub warnings: Vec<String>,
}

pub fn scan(options: &ScanOptions, out_dir: &std::path::Path, generated_at: String) -> anyhow::Result<(FnGraph, ScanReport)>;
pub fn write_manifest(graph: &FnGraph, out_dir: &std::path::Path) -> anyhow::Result<std::path::PathBuf>;
pub fn read_manifest(path: &std::path::Path) -> anyhow::Result<FnGraph>;
pub fn normalize_source(source: &str) -> String; // strip comments + all whitespace outside string/template literals
pub fn ast_hash(source: &str) -> String;         // "sha256:" + hex(sha256(normalize_source(source)))
pub fn make_id(relative_path: &str, qualified_name: &str) -> String; // kebab-case slug, stable, unique per file+fn
```

`scan` must: discover files (globset), parse, analyze bodies, build ids, resolve `callsFnId` via a name->id map, populate reverse `called_by` edges (external callers get `fn_id: None`), assign `ast_hash`, and return an un-enriched graph (deterministic fallbacks allowed for description/title/detail/defaultValue).

## 4. `fnscope-enrich` (J05 owns whole crate)

```rust
pub struct EnrichReport { pub cache_hits: usize, pub cache_misses: usize, pub api_calls: usize }
pub trait Enricher { fn enrich(&self, graph: &mut FnGraph) -> anyhow::Result<EnrichReport>; }
pub struct NoopEnricher;                     // deterministic fallbacks only, zero API calls
pub trait LlmBackend { fn complete(&self, prompt: &str) -> anyhow::Result<serde_json::Value>; }
pub struct MockBackend { pub replies: std::sync::Mutex<Vec<serde_json::Value>>, pub calls: std::sync::atomic::AtomicUsize }
impl LlmBackend for MockBackend { ... }
pub struct CachedEnricher { /* config, cache path, backend */ }
impl CachedEnricher {
    pub fn new(cache_path: std::path::PathBuf, backend: Box<dyn LlmBackend>, model: String) -> Self;
    pub fn from_env(cache_path: std::path::PathBuf) -> anyhow::Result<Self>; // ureq backend, env keys
}
impl Enricher for CachedEnricher { ... }     // cache hit => 0 api_calls; miss => 1 api_calls
pub fn load_cache(path: &std::path::Path) -> anyhow::Result<EnrichCache>;
pub fn write_cache(path: &std::path::Path, cache: &EnrichCache) -> anyhow::Result<()>;
```

Cache key = `fn.ast_hash`. A cache hit must overwrite description, step titles/details and parameter defaults from the entry.

## 5. `fnscope-server` (J06 owns whole crate)

```rust
pub enum InvokeMode { Simulate, Node, Python, Go, Rust }
pub struct ServerConfig { pub manifest_path: std::path::PathBuf, pub bind: std::net::SocketAddr, pub invoke_mode: InvokeMode }
pub fn router(config: ServerConfig) -> axum::Router;  // testable without binding
pub async fn serve(config: ServerConfig) -> anyhow::Result<()>;
pub const INDEX_HTML: &str = include_str!("../../../ui/dist/index.html");
pub const APP_JS: &str = include_str!("../../../ui/dist/app.js");
pub const APP_CSS: &str = include_str!("../../../ui/dist/app.css");
```

Routes:
- `GET /` -> `INDEX_HTML` (`text/html`)
- `GET /app.js` -> `APP_JS` (`text/javascript`)
- `GET /app.css` -> `APP_CSS` (`text/css`)
- `GET /api/fn-graph.json` -> manifest JSON (404 if missing, never panic)
- `POST /api/invoke` -> JSON `InvokeRequest` -> `InvokeResponse`
- `POST /api/invoke/stream` -> NDJSON progress stages, then the `InvokeResponse`
- `GET /api/health` -> `{"ok":true,"tool":"fnscope","version":String,"ui_hash":String}`

`Simulate` mode builds one `TraceEntry` per step with `status: "simulated"` and `output: step.output`, plus `data: { simulated: true, function, inputs, expectedReturnType }`.
`Node` and `Python` modes run the target in a bounded child process through the shared `Runner` contract in section 10. A runner emits exactly one JSON object `{ok,data,error,trace}` on stdout; on preflight or execution failure the handler returns the Simulate payload plus an `error` field naming the exact reason. `Go` and `Rust` use their own bounded harnesses with the same fallback shape.

## 6. `fnscope-cli` (J07 owns whole crate)

Binary name `fnscope`. Clap derive (the derived top-level struct is named `FnScopeCli`):
```
fnscope scan <TARGET_DIR> [--out DIR] [--enrich] [--model NAME] [--include GLOB]... [--exclude GLOB]...
fnscope [TARGET_DIR] | fnscope open [TARGET_DIR] [--port 4310] [--host 127.0.0.1] [--no-watch] [--invoke simulate|node|python|go|rust]
```
Default out `.fnscope`, default port 4310. `open` scans first, then serves; watcher polls a directory fingerprint every 750ms and rescans on change. Print concise progress lines. Exit non-zero with a readable error on failure.

## 7. Directories owned by orchestrator (do not edit)

- `Cargo.toml` (workspace), `docs/contract/rust-api.md`, `ui/dist/index.html`, `ui/dist/app.js`, `ui/dist/app.css` (placeholders), `crates/fnscope-parser/src/types.rs`, `crates/fnscope-parser/src/lib.rs`.

## 8. Workspace scopes (additive, 2026-11-26)

This section is additive. Sections 1-7 and every existing route/type remain unchanged.

```rust
pub const DEFAULT_SCOPE: &str = "default";

#[serde(rename_all = "camelCase")]
pub struct ScopeConfig {
    pub id: String,
    pub label: String,                 // serde default
    pub note: String,                  // serde default
    pub scan_root: std::path::PathBuf, // serde default
    pub display_root: String,          // serde default; relative
    pub manifest_path: std::path::PathBuf,
    pub default_function_id: Option<String>, // serde default
    pub invoke_mode: Option<InvokeMode>,     // serde default
}
impl ScopeConfig {
    pub fn new(id: impl Into<String>, scan_root: impl Into<PathBuf>,
               manifest_path: impl Into<PathBuf>) -> Self;
}

#[serde(rename_all = "camelCase")]
pub struct WorkspaceConfig {
    pub scopes: Vec<ScopeConfig>,      // serde default
    pub default_scope: String,
    pub bind: std::net::SocketAddr,
    pub invoke_mode: InvokeMode,
}
impl WorkspaceConfig {
    pub fn single(manifest_path: PathBuf, bind: SocketAddr,
                  invoke_mode: InvokeMode) -> Self;
}

#[serde(rename_all = "camelCase")]
pub struct ScopeDescriptor {
    pub id: String,
    pub label: String,
    pub note: String,
    pub root_dir: String,              // relative; never an absolute path
    pub generated_at: Option<String>,  // JSON null when unavailable
    pub function_count: usize,
    pub file_count: usize,
    pub languages: Vec<LanguageCount>,
    pub available: bool,
    pub error: Option<String>,
    pub default_function_id: Option<String>,
    pub invoke_mode: InvokeMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blueprint: Option<ProjectBlueprint>, // section 17; store-backed scopes only
}

#[serde(rename_all = "camelCase")]
pub struct LanguageCount { pub name: String, pub count: usize }

#[serde(rename_all = "camelCase")]
pub struct ScopeList { pub scopes: Vec<ScopeDescriptor>, pub default_scope: String }

pub fn is_valid_scope_id(id: &str) -> bool; // [a-z0-9][a-z0-9-]*, max 64 bytes
pub fn validate_workspace_config(config: &WorkspaceConfig) -> Result<(), String>;
pub fn workspace_router(config: WorkspaceConfig) -> axum::Router;
pub async fn serve_workspace(config: WorkspaceConfig) -> anyhow::Result<()>;
```

`InvokeMode` keeps its variants and gains `Serialize`/`Deserialize` with lowercase wire
values. Since 2026-12-06 it also carries `"python"`, `"go"` and `"rust"`; all three
execute through their bounded harnesses and fall back to simulate with an exact
reason when the target is outside the supported subset.

Routes:

- `GET /api/scopes` -> `ScopeList`. A missing/corrupt scope is `available:false` with an
  `error`, and does not fail the other scopes. `rootDir` is the configured relative display
  root.
- `GET /api/scopes/{id}/fn-graph.json` -> the existing `FnGraph` schema. Unknown scope 404;
  missing/corrupt manifest 500.
- `POST /api/scopes/{id}/invoke` -> the existing `InvokeRequest` -> `InvokeResponse` schema.
- `POST /api/scopes/{id}/invoke/stream` -> `application/x-ndjson`: one
  `{"stage":"loading"|"preparing"|"running"}` object per line, then
  `{"stage":"done","response":<InvokeResponse>}`. An unknown scope is a 404 before
  any stage is written.
  Unknown scope 404; unknown `fnId` inside a valid scope returns HTTP 200 with
  `{ok:false,error:"..."}` and never searches another scope.
- `GET /api/fn-graph.json` and `POST /api/invoke` remain and resolve the workspace
  `defaultScope`. With no workspace configuration they serve the single `default` scope.

Behavioral invariants:

- `FnGraph`, `FnRecord`, `InvokeRequest`, `InvokeResponse`, `TraceEntry` and `schemaVersion`
  are unchanged.
- The scope id is a registry key, never joined into a filesystem path; Node module paths are
  canonicalized and contained by the scope root.
- The server binds loopback by default, adds no CORS, rejects foreign Host/Origin, sets a CSP
  for embedded assets, and bounds manifest/request size and Node concurrency.
- The compatibility routes let an old UI keep working; the new UI falls back to
  `/api/fn-graph.json` when `/api/scopes` is absent.

## 9. System store (0.2.0, additive)

fnscope keeps scanned projects in one local SQLite database. The HTTP and `FnGraph` schemas are
unchanged; the store is the default source behind the same routes.

Database paths:

- Windows `%LOCALAPPDATA%\fnscope\fnscope.db`
- macOS `~/Library/Application Support/fnscope/fnscope.db`
- Linux `$XDG_DATA_HOME/fnscope/fnscope.db`, falling back to
  `~/.local/share/fnscope/fnscope.db`
- `--db <FILE>` and `FNSCOPE_DB` override the path.

Schema v4 (normalized; child rows carry `project_id`). A v3 database gains the
`blueprints` table in place on the next open; no data is rewritten.

```text
meta(key, value)
projects(id, root UNIQUE, display_root, label, note, tool, schema_version,
         generated_at, function_count, file_count, revision, updated_at)
blueprints(project_id PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
           name, language, framework, database, notes, updated_at)
functions(project_id, id, position, name, module, class_name, file_path, line, ast_hash,
          version, runtime, purity, timeout_ms, description, source_code,
          returns_type, permissions_json, tags_json, PRIMARY KEY(project_id, id))
parameters(project_id, function_id, position, name, input_id, type, required,
           default_json, description)
steps(project_id, function_id, position, id, kind, calls_fn_id, title, code,
      inputs_json, input_ids_json, output, detail)
callers(project_id, function_id, position, fn_id, name, module, call_site)
errors(project_id, function_id, position, code, status, "when")
return_fields(project_id, function_id, position, name, type)
enrich_cache(ast_hash PRIMARY KEY, description, step_titles_json,
             step_details_json, defaults_json, tags_json, updated_at)
```

`projects.root` is the canonical scan root; `projects.revision` increments on every upsert and is
the server's cache stamp. SQLite runs with foreign keys, WAL and a 5 s busy timeout.

Additive server configuration:

```rust
#[serde(default, skip_serializing_if = "Option::is_none")]
pub project_root: Option<String>; // on ScopeConfig
#[serde(default, skip_serializing_if = "Option::is_none")]
pub db_path: Option<PathBuf>;     // on WorkspaceConfig
pub fn WorkspaceConfig::single_store(
    db_path: PathBuf,
    project_root: String,
    scan_root: PathBuf,
    bind: SocketAddr,
    invoke_mode: InvokeMode,
) -> Self;
```

A scope with `projectRoot` is loaded from the store; a scope with `manifestPath` keeps the file
path. Existing file configs deserialize unchanged. `scan --out` still writes `fn-graph.json` and
`enrich-cache.json` for portable artifacts.

## 10. Bounded assistant (0.3.0, additive)

The assistant explains the selected function from a bounded context: its record, source, immediate
callers and callees, and at most three explicitly requested direct-neighbour sources. It never
receives the rest of the project graph.

```rust
#[serde(rename_all = "camelCase")]
pub struct AssistantMessage { pub role: String, pub content: String }

#[serde(rename_all = "camelCase")]
pub struct AssistantRequest {
    pub fn_id: String,
    pub question: String,
    #[serde(default)] pub history: Vec<AssistantMessage>,
    #[serde(default)] pub include: Vec<String>,
}

#[serde(rename_all = "camelCase")]
pub struct AssistantContextSummary {
    pub fn_id: String,
    pub name: String,
    pub source_included: bool,
    pub source_truncated: bool,
    pub callers: usize,
    pub callees: usize,
    pub steps: usize,
    pub included: usize,
}

#[serde(rename_all = "camelCase")]
pub struct AssistantResponse {
    pub ok: bool,
    pub answer: Option<String>,
    pub error: Option<String>,
    pub context: Option<AssistantContextSummary>,
}

pub trait AssistantBackend: Send + Sync {
    fn answer(&self, system: &str, history: &[AssistantMessage], prompt: &str)
        -> Result<String, String>;
}
pub struct OpenAiAssistant; // reads FNSCOPE_LLM_BASE_URL/MODEL and the key env vars
```

Routes:

- `POST /api/scopes/{id}/assistant` -> `AssistantRequest` -> `AssistantResponse`. Unknown scope 404.
- `POST /api/assistant` -> same request/response for the workspace default scope.
- Empty question or unknown `fnId` -> HTTP 400 `{ok:false,error}` and no model call.
- No configured backend -> HTTP 503 `{ok:false,error}` naming the setup variables.
- Backend failure -> HTTP 502 `{ok:false,error}`.

`GET /api/health` remains `{"ok":true,"tool":"fnscope"}` and gains
`"assistant":{"configured":bool}`, `"version": env!("CARGO_PKG_VERSION")` and `"ui_hash"` (the
`fnscope-build` stamp read from the embedded `index.html`). Embedded assets are served with
`Cache-Control: no-store, no-cache, must-revalidate` and `Pragma: no-cache`. The CLI only reuses an
active server whose `version` and `ui_hash` match its own. Existing fields and routes are unchanged.

Backend settings: `FNSCOPE_LLM_BASE_URL` (default `https://api.openai.com/v1`),
`FNSCOPE_LLM_MODEL` (default `gpt-4o-mini`), and the first non-empty
`FNSCOPE_ASSISTANT_API_KEY`, `FNSCOPE_LLM_API_KEY`, `OPENAI_API_KEY`. A loopback base URL may omit
the key and sends `local`.

Limits: 12,000 selected-source chars, 12 callers, 12 callees, 40 steps, 3 included neighbours,
6,000 chars per included source, 12 history turns, 2,000 question chars.

## 11. Browser AI setup (0.4.0, additive)

One local provider config serves the assistant and scan enrichment. It is stored as `ai.json`
beside the SQLite database, or at `FNSCOPE_AI_CONFIG` when set. Saved values take precedence over
environment variables; defaults apply when neither exists. The key is never returned to the
browser.

```rust
#[serde(rename_all = "camelCase")]
pub struct AiSettingsUpdate {
    pub base_url: String,
    pub model: String,
    #[serde(default)] pub api_key: Option<String>,
    #[serde(default)] pub clear_api_key: bool,
    #[serde(default)] pub enrich_scans: bool,
}

#[serde(rename_all = "camelCase")]
pub struct AiSettingsView {
    pub configured: bool,
    pub base_url: String,
    pub model: String,
    pub api_key_set: bool,
    pub api_key_hint: Option<String>,
    pub enrich_scans: bool,
    pub source: AiSource, // "saved" | "environment" | "defaults"
    pub error: Option<String>, // omitted when the saved file is readable
}
```

Routes:

- `GET /api/ai/settings` -> `AiSettingsView`.
- `PUT /api/ai/settings` -> validates and saves; returns `AiSettingsView`. A blank `apiKey`
  preserves a saved key; `clearApiKey:true` removes it. Bad URL/model -> HTTP 400.
- `DELETE /api/ai/settings` -> removes the saved file and returns the view.
- `POST /api/ai/test` -> one tiny model request with no project source. Success 200
  `{ok:true,message,latencyMs}`; unconfigured 503; provider failure 502.
- `GET /api/health` continues to report `assistant.configured` from the current backend.

`enrichScans:true` makes the next `fnscope scan`/`open` enrich automatically when the provider is
configured and `--enrich` is absent. `--model` still overrides the saved model.

## 12. Open the stored workspace (0.5.0, additive)

`fnscope` and `fnscope open` with no target serve the projects already in SQLite instead of
scanning the current directory. A target still scans and serves that directory. No API route
changes; stored projects use the existing store-backed scope path.

```rust
pub async fn serve_workspace_with(
    config: WorkspaceConfig,
    on_ready: impl FnOnce(&SocketAddr),
) -> anyhow::Result<()>;
```

`serve_workspace` keeps its old signature and calls `serve_workspace_with(config, |_| {})`.
The callback runs once, after the listener binds and before the server awaits requests. The CLI
uses it to open the default browser; non-interactive runs and `FNSCOPE_NO_OPEN=1` print the URL
instead.

Stored scopes: `project-1`, `project-2`, ... in most-recent-scan order, with the first as the
default scope. Each has a canonical `project_root`, the stored display root/label/note and an
empty manifest path. Stored mode serves a snapshot and does not watch; `scan` refreshes it.
Live Node invoke still needs the root to exist.

## 13. GitHub sources (0.6.0, additive)

`scan` and `open` accept a public GitHub repository or folder URL as the target. No flag is
required. The checkout is shallow (`--depth 1`), sparse for a folder, and kept under
`<data dir>/repos` or `FNSCOPE_CACHE`.

```text
https://github.com/<owner>/<repo>
https://github.com/<owner>/<repo>/tree/<ref>[/<folder>]
```

- `blob` file URLs, other hosts, traversal and unsafe segments are rejected.
- Store display root/label: `owner/repo[/folder]`; note: the URL; project root: the cache path.
- Existing caches are fetched and detached at `FETCH_HEAD`; rerunning refreshes.
- System `git`, no shell, `GIT_TERMINAL_PROMPT=0`, 180-second bound.
- Remote mode is a snapshot and does not start the watcher.
- Private repositories need pre-existing Git credentials. No token is stored.

Additive server constructor for a named single stored scope:

```rust
pub fn WorkspaceConfig::single_store_labeled(
    db_path: PathBuf,
    project_root: String,
    scan_root: PathBuf,
    bind: SocketAddr,
    invoke_mode: InvokeMode,
    label: String,
    display_root: String,
    note: String,
) -> Self;
```

`single_store` keeps its signature and delegates with `Default`/`.`/empty note.

## 14. Remove a stored scope (0.7.0, additive)

`ScopeDescriptor` gains `removable: bool`; it is true only for store-backed scopes.
`GET /api/scopes` hides store-backed scopes whose project row no longer exists.

```text
DELETE /api/scopes/{id}
```

- Valid scope id and store-backed scope required.
- `200 {"ok":true,"removed":"<id>"}` after `Store::forget` removes the project row and its children.
- Unknown/non-store scope: `400` or `404`; missing store: `503`; store error: `500`.
- Source files and the GitHub cache checkout are never deleted.

## 15. Unified language runners (2026-12-06, additive to 0.8.0)

`InvokeMode` is `Simulate | Node | Python | Go | Rust`; serde uses lowercase wire
values. Go executes exported free functions with primitive parameters. Rust
executes public, synchronous, non-generic functions with simple primitive,
`String` or `&str` parameters. Both fall back with an exact reason when the
target is outside their supported subset.

`InvokeRequest` gains two optional fields, serialized as `className` and
`receiverArgs` and omitted when absent; the existing `fnId`/`args` shape is
unchanged. A request may therefore name a bare method's class and supply the
constructor JSON for its receiver.

Every live runner obeys one contract:

```text
input:  project_root, module_path (canonical, contained), function_name,
        class_name?, receiver_args?, param_names, args (JSON), timeout,
        max_output_bytes, max_memory_bytes
output: exactly one JSON object on stdout:
        { "ok": bool, "data": any|null, "error": string|null, "trace": object }
```

Behavioral invariants:

- The handler owns the limits; a browser request cannot raise them.
- `className` selects an exact class for a bare method name. Without it, Python
  resolves a unique method on a class in the module; a shared name is an
  ambiguity error that names every candidate.
- Python and Node construct an instance receiver from `receiverArgs`: Python
  passes an object as keyword arguments; Node maps object keys to the constructor's
  declared parameter names, ignoring key order, and errors on unknown keys. When a
  constructor has no explicit parameter list, Node falls back to the object's values
  in key order. A non-object value is positional, and an absent value calls the
  no-argument constructor. Static and class methods ignore it.
- A constructor or resolution failure returns `ok:false` with the exact
  `TypeError`/exception text; it never panics or silently substitutes a value.
- Go accepts exported free functions and exported methods with JSON-decodable
  primitive parameters (`string`, `bool`, every int/uint width, `float32/64`,
  `byte`, `rune`). A method target must name its receiver type; the receiver is
  decoded from `receiverArgs` (or left as the zero value). It refuses `package
  main`, generics, variadics, complex parameter types, multiple returns and error
  returns in preflight. The generated harness is compiled with a 60s budget, then
  run under the request timeout; host Go caches are reused and `GOTOOLCHAIN=local`
  prevents a download.
- Rust accepts public, synchronous, non-generic free functions with signed and
  unsigned integers through 128 bits, `usize/isize`, `f32/f64`, `bool`, `char`,
  `String` or `&str` parameters and a serializable single return. It refuses
  methods, private/`pub(crate)` functions, async, unsafe, generics,
  `Result`/multiple returns and complex types in preflight. The generated crate is
  compiled with a 120s budget, then run under the request timeout. Stdout is
  captured through a file descriptor on Unix and through the Windows stdout handle
  on Windows.
- Each run gets a private scratch directory as its working directory; the
  directory is removed after the child tree is reaped.
- The child environment is an allow-list. `HOME`, `TMPDIR`, `TEMP` and `TMP`
  point at scratch; `FNSCOPE_*`, API keys and other host variables are dropped.
- Stdout and stderr are capped; overflow kills the process tree. A wall-clock
  deadline also kills the tree. Unix Python additionally sets address-space and
  CPU rlimits; Windows assigns the child to a Job Object with a 512 MB commit cap.
  The job is best-effort because it is assigned just after spawn.
- Python preflight parses the AST and resolves module-level imports with
  `find_spec` without importing the target. Missing dependencies name the
  top-level package: `module '<module>' imports '<package>', which is not
  installed`.
- Python captures fd 1 into a bounded pipe, writes the envelope to a saved
  descriptor and exits with `os._exit`, so user output cannot corrupt the JSON.
- A preflight or harness failure returns the simulated payload with
  `Live Python unavailable: ...` or `Live Python execution failed: ...`.
  A target exception is a real `ok:false` result, not a simulation fallback.
- Node keeps its manifest-adjacent scratch directory and translates argv paths
  with `wslpath -w` when it launches a Windows `.exe` from WSL. It captures
  `console.*` and `process.stdout.write` into `trace.stdout`.

Containment boundary: the default is process containment, not a filesystem/network
sandbox; it does not stop the target reading local files or using the network.
`FNSCOPE_SANDBOX=docker|podman|auto` wraps every live runner in a container with
`--network=none`, a read-only project mount, a bounded writable `/tmp`, a private
writable scratch mount, a non-root user, dropped capabilities and CPU/memory/PID
limits. Default `off` keeps the process lane. Docker shares the host kernel, so
this is containment rather than VM-grade isolation. Details and evidence live in
`docs/features/container-sandbox/`.

## 16. Node view identity (2026-12-07, additive to 0.10.0)

The explorer gains a fifth canvas view, `node`, after `story | map | split | raw`.
It is anchored on the selected function and renders sharp rectangular blocks with
directed SVG edges.

- Forward is the default: the anchor plus functions reachable through resolved
  `callsFnId` edges.
- A Direction toggle reverses the same edges for backward callers.
- The canvas follows at most 4 hops and 30 functions; the UI states when it is
  truncated. It never renders the whole project.
- Cards show `name`, fnId, input ids/names and step ids/titles. Edges show the
  step id that made the call.
- During the real trace replay, the active `fnId`/`stepId` highlights the block,
  the step and the outgoing edge; `TraceEntry.inputIds` highlights the inputs
  that step read.
- No step-level stream events are invented. The NDJSON stages remain `loading`,
  `preparing` and `running`; step highlighting uses the returned trace.

## 17. Project blueprint and creation (2026-12-08, additive to 0.12.0)

A project can be created before any source exists. Its intended stack is stored as
freeform metadata; no language, framework, database or runtime is required or validated
against a fixed list. Creation never installs anything.

```rust
/// Intended stack saved before any code exists.
#[serde(rename_all = "camelCase")]
pub struct ProjectBlueprint {
    pub name: String,
    pub language: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub framework: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

impl ProjectBlueprint {
    /// Trims every field and turns an empty optional into `None`.
    pub fn normalized(&self) -> Self;
    /// Requires a non-empty, single-component name and a non-empty language; never
    /// validates the stack against a fixed list.
    pub fn validate(&self) -> Result<(), String>;
}

impl Store {
    /// Creates the folder when missing and stores an empty graph plus the blueprint.
    pub fn create_project(
        &self,
        path: &std::path::Path,
        blueprint: &ProjectBlueprint,
    ) -> anyhow::Result<ProjectSummary>;

    /// Reads the blueprint for a canonical project root.
    pub fn blueprint(&self, path: &std::path::Path) -> anyhow::Result<Option<ProjectBlueprint>>;
}

/// Stable registry id for a canonical project root, shared by CLI and MCP.
pub fn scope_id_for_root(root: &str) -> String;

/// One runtime row from the read-only PATH probe.
pub struct RuntimeStatus {
    pub id: String,
    pub label: String,
    pub command: String,
    pub ready: bool,
    pub version: Option<String>,
}
pub fn probe() -> Vec<RuntimeStatus>; // in fnscope_server::env_probe
```

Store schema 4 adds the `blueprints` table shown in section 9. `FnGraph`,
`FnRecord`, `InvokeRequest`, `InvokeResponse`, `TraceEntry` and
`schemaVersion: "1.0.0"` are unchanged. A project with a blueprint but no code stores a
valid `FnGraph` with `functions: []`, `tool: "fnscope"` and `schemaVersion: "1.0.0"`.
`create_project` is atomic: a new root writes the empty graph and the blueprint in one
transaction; an already-scanned root keeps its graph and updates only the project label,
note and blueprint. `upsert_graph` never deletes or rewrites the blueprint, so a later scan
preserves it.

Routes (additive):

- `POST /api/workspace/create` — body
  `{"path","name"?,"language"?,"framework"?,"database"?,"notes"?}`. The path may be an
  existing directory or a missing leaf inside an existing parent; missing folders are created
  and empty projects start without hidden `.agents` scaffolding. `name` defaults to the folder
  name when blank and must be a single normal component (no separators, `.` or `..`);
  `language` is optional blueprint metadata (empty string when omitted). Success
  `200 {"ok":true,"scopeId","project":<ProjectBlueprint>,"folder":{"name","rootDir"}}` after
  the registry refresh. `400` for blank/unsafe name, a non-directory path or a path that
  escapes its parent; `503` when the store is unavailable. It never scans and never scaffolds
  source. `POST /api/workspace/open` accepts a file path too and returns the additive
  `"file"` relative path inside the scanned parent folder plus `"folderPath"` for the shell.
- `GET /api/env/probe` â€” `200 {"ok":true,"runtimes":[
  {"id","label","command","ready","version"}]}` for `node`, `python`, `go`, `cargo`,
  `docker`. `ready` is a `PATH`/override lookup (`FNSCOPE_NODE`, `FNSCOPE_PYTHON`,
  `FNSCOPE_GO`, `FNSCOPE_CARGO`); `version` is the first `--version` line or `null`.
  No absolute paths are returned, nothing is installed, and every child call is bounded.
- `GET /api/scopes/{id}/blueprint` â€” the `ProjectBlueprint`, `404` for an unknown or
  manifest-only scope. `ScopeDescriptor.blueprint` carries the same value when listing.
- `GET /api/workspace/blueprint?path=<path>` â€” resolves an existing directory to its
  canonical root and returns `{"ok":true,"scopeId","project":<ProjectBlueprint>}`;
  `404` when the project or blueprint is absent.
- With zero stored projects, the store-backed workspace config is valid and
  `GET /api/scopes` returns `{"scopes":[],"defaultScope":"default"}`.

Active server file (additive, 2026-12-08):

- `WorkspaceServer::start` writes a marker after the listener binds:
  `<data dir>/server.json` for the default store, or `<db file>.server.json` beside an
  explicit `--db` (for example `team.db.server.json`). The payload is
  `{"port":<u16>,"pid":<u32>,"db":"<canonical db path>"}`. It is written for Tauri and CLI
  servers alike, because both call `WorkspaceServer::start`. The `db` field is additive;
  `port` and `pid` are always present. The per-database name prevents two stores in one
  directory from overwriting each other's marker.
- `WorkspaceServer::shutdown` removes the file; `Drop` removes it only when the file still
  names this process. A crash may leave a stale file.
- `fnscope mcp` and `fnscope create` resolve it first: read the file, then require a bounded
  `GET /api/health` returning `{"ok":true,"tool":"fnscope"}`. When the `db` field is present
  and the caller named a different database, the record is not used (the write would land in
  the wrong store). If healthy and the database matches, forward the mutation to that port
  (`POST /api/workspace/create`, or the local store plus `POST /api/workspace/refresh` when
  the route is unavailable); `fnscope mcp` must not bind a second listener. If absent,
  unreadable, unhealthy or incompatible, ignore and delete the stale file and use the local
  store; `fnscope mcp` then starts its own server on `--port`.
- `ActiveServer {port,pid,db}` and `active_server_path/read_active_server/
  write_active_server/remove_active_server` live in `fnscope-store`; the health check and
  forwarding live in the CLI.

```rust
pub struct ActiveServer {
    pub port: u16,
    pub pid: u32,
    pub db: Option<std::path::PathBuf>, // canonical store owned by the server
}
pub fn active_server_path(db_path: Option<&std::path::Path>) -> std::path::PathBuf;
pub fn read_active_server(path: &std::path::Path) -> anyhow::Result<Option<ActiveServer>>;
pub fn write_active_server(path: &std::path::Path, server: &ActiveServer) -> anyhow::Result<()>;
pub fn remove_active_server(path: &std::path::Path) -> anyhow::Result<()>;
```

CLI (additive):

```text
fnscope create --path <PATH> --name <NAME> --language <LANG>
               [--framework <F>] [--database <DB>] [--notes <N>]
               [--db <FILE>] [--json]
fnscope env [--json]
fnscope mcp [--db <FILE>] [--port 4310] [--host 127.0.0.1]
```

`create` and `env` are thin wrappers over `Store::create_project` and the probe. `create`
first tries the active server from `server.json`; if none is healthy it writes the local
store. `mcp` starts the normal workspace server in stored mode (empty allowed) only when no
healthy server is active, and otherwise forwards mutations to the running one. It speaks MCP
over stdio: JSON-RPC 2.0, newline-delimited, stdout reserved for protocol frames, status on
stderr. Tools: `create_project`, `get_project_blueprint`, `list_projects`,
`probe_environment`. `initialize` reports protocol `2025-06-18`, `capabilities.tools = {}`
and `serverInfo {name:"fnscope", version}`. Notifications get no response; malformed
JSON is `-32700`, unknown method `-32601`, bad params `-32602`; tool failures return
`isError:true` with a text content block.

UI contract: a **New project** action in the top bar, the empty canvas and the zero-scope
welcome state. The dialog offers freeform language/framework/database inputs with
`datalist` presets and four preset cards, a native folder picker on desktop plus a typed
path in the browser, optional notes, and non-blocking probe badges. Stack values are labelled
as blueprint metadata: fnscope generates framework-neutral files and does not scaffold an app
or install dependencies. On success the new scope is selected and the empty-project state is
shown. An empty scope list is a welcome state, never a fallback to `/api/fn-graph.json`.

## 18. Schema model and storage (2026-12-08, additive to 0.12.0)

A project can describe its data before any code exists. Schemas are neutral: field
types, relation kinds and constraint keys are freeform strings/JSON, not a closed list.
`FnGraph` and `schemaVersion: "1.0.0"` are unchanged; store schema 5 adds three tables.

```rust
#[serde(rename_all = "camelCase")]
pub struct SchemaRecord {
    #[serde(default)]
    pub id: String, // schemaId; serialized as "id"
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub fields: Vec<SchemaField>,
    #[serde(default)]
    pub relations: Vec<SchemaRelation>,
}

#[serde(rename_all = "camelCase")]
pub struct SchemaField {
    #[serde(default)]
    pub id: String, // fieldId; serialized as "id"
    pub name: String,
    #[serde(rename = "fieldType")]
    pub field_type: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub constraints: std::collections::BTreeMap<String, serde_json::Value>,
}

#[serde(rename_all = "camelCase")]
pub struct SchemaRelation {
    #[serde(default)]
    pub id: String, // relationId; serialized as "id"
    pub kind: String,
    #[serde(rename = "targetSchemaId")]
    pub target_schema_id: String,
    /// Local foreign-key field binding; accepts legacy `field` and serializes `sourceField`.
    #[serde(rename = "sourceField", alias = "field", default,
            skip_serializing_if = "Option::is_none")]
    pub source_field: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

impl SchemaRecord {
    /// Trims names, ids, types, kinds, labels and the optional description.
    pub fn normalized(&self) -> Self;
    /// Fills a missing schema/field/relation id once with a URL-safe generated id.
    pub fn ensure_ids(&mut self);
    /// Non-empty names/types/kinds, URL-safe ids, unique field names (case-insensitive)
    /// and unique child ids. Cross-schema targets are checked by the store.
    pub fn validate(&self) -> Result<(), String>;
}

pub enum CreateSchemaOutcome { Created(SchemaRecord), Duplicate }
pub enum DeleteSchemaOutcome {
    Deleted(SchemaRecord),
    NotFound,
    Referenced(Vec<SchemaReferrer>),
}
pub struct SchemaReferrer {
    pub schema_id: String,
    pub name: String,
    pub relation_ids: Vec<String>,
}

impl Store {
    pub fn create_schema(&self, root: &Path, schema: &SchemaRecord)
        -> anyhow::Result<CreateSchemaOutcome>;
    pub fn upsert_schema(&self, root: &Path, schema: &SchemaRecord)
        -> anyhow::Result<SchemaRecord>;
    pub fn list_schemas(&self, root: &Path) -> anyhow::Result<Vec<SchemaRecord>>;
    pub fn get_schema(&self, root: &Path, schema_id: &str)
        -> anyhow::Result<Option<SchemaRecord>>;
    pub fn delete_schema(&self, root: &Path, schema_id: &str)
        -> anyhow::Result<DeleteSchemaOutcome>;
}
```

Store schema 5 adds `schemas`, `schema_fields` and `schema_relations`, each keyed by
`project_id` with `ON DELETE CASCADE`; the migration is additive and idempotent.
`upsert_graph` never touches them, so a re-scan preserves schemas. `forget` deletes
all three explicitly. `create_schema` refuses an existing id; `upsert_schema` replaces
the schema and its children in one transaction and keeps the row position; relation
targets must name an existing schema in the same project (self allowed);
`delete_schema` refuses while another schema targets it and returns the referrers.

Routes (additive):

- `GET /api/scopes/{id}/schemas` â€” `200 {"ok":true,"schemas":[<SchemaRecord>]}`.
- `POST /api/scopes/{id}/schemas` â€” body `<SchemaRecord>` (id optional); success
  `200 {"ok":true,"schema":<SchemaRecord>}`; `409` on a duplicate id; `400` validation.
- `PUT /api/scopes/{id}/schemas/{schemaId}` â€” same body; a body id, when present,
  must equal the path id; full replacement of fields/relations; `404` unknown.
- `DELETE /api/scopes/{id}/schemas/{schemaId}` â€” `200 {"ok":true,"deleted":"<id>"}`;
  `404` unknown; `409` referenced with `referrers`.
- All four: `404` for an unknown or manifest-only scope, `503` without a store; store
  work runs in `spawn_blocking` and a successful write refreshes the scope registry.
  Schema validation itself is `400`. A body that the transport cannot decode is
  rejected before the handler: `415` without a JSON content type, `422` for valid JSON
  that does not match `SchemaRecord`. This is transport-level rejection, not a schema
  validation error.

CLI (additive):

```text
fnscope schema list   --path <DIR> [--db <FILE>] [--json]
fnscope schema create --path <DIR> --schema <JSON|@FILE|-> [--db <FILE>] [--json]
fnscope schema get    --path <DIR> <SCHEMA_ID> [--db <FILE>] [--json]
fnscope schema update --path <DIR> --schema <JSON|@FILE|-> [--db <FILE>] [--json]
fnscope schema delete --path <DIR> <SCHEMA_ID> [--db <FILE>] [--json]
```

`--path` is canonicalized and its scope id derived with `scope_id_for_root`. Reads and
writes try the healthy active server first and fall back to the local store only on a
transport failure or an absent route; a live `400`/`404`/`409` is surfaced. A 404 on a
scope the live server lists means the route is absent; a 404 on a scope it does not
list is surfaced. `schema update` requires `schema.id` in the JSON body because it has
no separate id argument.

MCP tools (additive): `list_schemas`, `create_schema`, `update_schema`,
`delete_schema`. Each accepts exactly one of `scopeId` or `path`; create/update take
`schema` (the same JSON object), delete takes `schemaId`. Results carry the HTTP body
as a text content block; failures are `isError:true`.

## 19. Draft functions and schema edges (2026-12-09, additive to 0.12.0)

A project can outline behaviour before any code exists: draft functions/controllers with
typed inputs, ordered steps, returns and error branches, wired to the Schema Blocks they
read or mutate. Drafts are neutral (kinds/labels are freeform), carry stable ids, and
never touch `FnGraph` or `schemaVersion: "1.0.0"`. Store schema 6 adds four tables.

```rust
#[serde(rename_all = "camelCase")]
pub struct DraftFnRecord {
    #[serde(default)]
    pub id: String, // fnId; serialized as "id"
    pub kind: String,          // controller | service | function | handler | freeform
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub inputs: Vec<DraftFnInput>,
    #[serde(default)]
    pub steps: Vec<DraftFnStep>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub returns: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<String>,
    #[serde(default)]
    pub edges: Vec<FnSchemaEdge>,
}

#[serde(rename_all = "camelCase")]
pub struct DraftFnInput {
    #[serde(default)]
    pub id: String, // inputId; serialized as "id"
    pub name: String,
    #[serde(rename = "fieldType")]
    pub field_type: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
}

#[serde(rename_all = "camelCase")]
pub struct DraftFnStep {
    #[serde(default)]
    pub id: String, // stepId; serialized as "id"
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
}

/// Custom serde: accepts targetKind/targetId, targetSchemaId or targetDraftId;
/// missing targetKind defaults to "schema". Serialization emits targetKind/targetId
/// plus the matching legacy alias (targetSchemaId or targetDraftId).
pub struct FnSchemaEdge {
    pub id: String, // edgeId; serialized as "id"
    pub fn_id: String,
    pub target_kind: String, // "schema" | "draft"; default "schema"
    pub target_id: String,   // schema id or draft id
    pub kind: String, // reads | mutates | creates | deletes | calls | freeform
    pub label: Option<String>,
}

impl DraftFnRecord {
    /// Trims names, ids, kinds, labels, step text and the optional module/description.
    pub fn normalized(&self) -> Self;
    /// Fills missing draft/input/step/edge ids once with URL-safe generated ids
    /// (`dfn_`, `inp_`, `stp_`, `fse_`) and stamps every edge's `fnId`.
    pub fn ensure_ids(&mut self);
    /// Non-empty name/kind/input/step/edge kinds, URL-safe ids, unique child ids,
    /// unique input names (case-insensitive) and edges owned by `id`.
    pub fn validate(&self) -> Result<(), String>;
}

pub enum CreateDraftOutcome { Created(DraftFnRecord), Duplicate }
pub enum DeleteDraftOutcome { Deleted(DraftFnRecord), NotFound }
pub enum DeleteSchemaOutcome {
    Deleted(SchemaRecord),
    NotFound,
    Referenced {
        schemas: Vec<SchemaReferrer>,
        drafts: Vec<DraftSchemaReferrer>,
    },
}
pub struct DraftSchemaReferrer {
    pub fn_id: String,
    pub name: String,
    pub edge_ids: Vec<String>,
}

impl Store {
    pub fn create_draft(&self, root: &Path, draft: &DraftFnRecord)
        -> anyhow::Result<CreateDraftOutcome>;
    pub fn upsert_draft(&self, root: &Path, draft: &DraftFnRecord)
        -> anyhow::Result<DraftFnRecord>;
    pub fn list_drafts(&self, root: &Path) -> anyhow::Result<Vec<DraftFnRecord>>;
    pub fn get_draft(&self, root: &Path, fn_id: &str)
        -> anyhow::Result<Option<DraftFnRecord>>;
    pub fn delete_draft(&self, root: &Path, fn_id: &str)
        -> anyhow::Result<DeleteDraftOutcome>;
}
```

Store schema 6 adds `draft_functions`, `draft_fn_inputs`, `draft_fn_steps` and
`fn_schema_edges`, keyed by `project_id` with `ON DELETE CASCADE` and explicit removal in
`forget`. `upsert_draft` replaces the draft and all child rows in one transaction,
preserving ids supplied in the payload. Deleting a schema that a draft edge targets
returns the schema and draft referrers in the existing `409` body:

```json
{"error":"schema is still referenced","referrers":[...],
 "draftReferrers":[{"fnId":"dfn_x","name":"POST /checkout","edgeIds":["fse_y"]}]}
```

HTTP routes (additive, scoped):

```text
GET    /api/scopes/{id}/drafts
POST   /api/scopes/{id}/drafts
PUT    /api/scopes/{id}/drafts/{fnId}
DELETE /api/scopes/{id}/drafts/{fnId}
```

The GET list returns `{"drafts": [...]}` in creation order. A missing draft is `404`;
duplicate ids and a blocked schema delete are `409`; validation is `400`; an unavailable
store is `503`. Writes run in `spawn_blocking` and refresh the scope registry.

CLI (additive):

```text
fnscope draft list   --path <DIR> [--db <FILE>] [--json]
fnscope draft create --path <DIR> --draft <JSON|@FILE|-> [--db <FILE>] [--json]
fnscope draft get    --path <DIR> <FN_ID> [--db <FILE>] [--json]
fnscope draft update --path <DIR> --draft <JSON|@FILE|-> [--db <FILE>] [--json]
fnscope draft delete --path <DIR> <FN_ID> [--db <FILE>] [--json]
```

`draft update` requires `draft.id` in the JSON body. Reads and writes try the healthy
active server first and fall back to the local store on the same rules as `schema`.

MCP tools (additive): `list_drafts`, `create_draft`, `update_draft`, `delete_draft`.
Each accepts exactly one of `scopeId` or `path`; create/update take `draft` (the same
JSON object), delete takes `fnId`. Results carry the HTTP body as a text content block;
failures are `isError:true`.

## 20. Blueprint gap-check (2026-12-09, additive to 0.12.0)

A project can audit its whole blueprint (blueprint + schemas + draft functions + edges)
before code exists. The checker is deterministic: the same snapshot yields the same
findings and the same optional patches, so external agents and tests can rely on it.
`FnGraph` and `schemaVersion` stay untouched.

```rust
#[serde(rename_all = "camelCase")]
pub struct BlueprintSnapshot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blueprint: Option<ProjectBlueprint>,
    #[serde(default)]
    pub schemas: Vec<SchemaRecord>,
    #[serde(default)]
    pub drafts: Vec<DraftFnRecord>,
}

#[serde(rename_all = "camelCase")]
pub struct BlueprintFinding {
    pub id: String,       // fnd_<rule>_<target>; stable for the same target
    pub severity: String, // error | warning | info
    pub rule: String,     // snake_case rule id
    #[serde(rename = "targetId")]
    pub target_id: String,
    #[serde(rename = "targetKind")]
    pub target_kind: String, // schema | field | draft | step | blueprint
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patch: Option<BlueprintPatch>,
}

#[serde(rename_all = "camelCase")]
pub struct BlueprintPatch {
    pub resource: String, // schema | draft
    pub id: String,       // schemaId or fnId
    pub body: serde_json::Value, // a complete PUT body for the existing route
}

#[serde(rename_all = "camelCase")]
pub struct BlueprintCheck {
    pub findings: Vec<BlueprintFinding>,
    pub checked: BlueprintCheckCounts,
}

#[serde(rename_all = "camelCase")]
pub struct BlueprintCheckCounts {
    pub schemas: usize,
    pub drafts: usize,
    pub edges: usize,
    pub rules: usize,
}

impl Store {
    /// Loads the blueprint, schemas and drafts for one project in one call.
    pub fn blueprint_snapshot(&self, root: &Path)
        -> anyhow::Result<BlueprintSnapshot>;
}

/// Deterministic rules over one snapshot, ordered by severity then target.
pub fn check_blueprint(snapshot: &BlueprintSnapshot) -> BlueprintCheck;
```

Rules (v1, `BlueprintSnapshot` in, findings out):

| Rule | Severity | Trigger | Patch |
|---|---|---|---|
| `money_as_float` | warning | money-named field with a float/decimal type | change the type to `integer` |
| `missing_primary_id` | info | schema with no `id`-named and no `unique` field | none |
| `empty_schema` | warning | schema with zero fields | none |
| `draft_without_steps` | warning | draft with zero steps | none |
| `mutation_without_error_branch` | warning | draft with a mutates/creates/deletes edge or write step and no errors | add `UnexpectedError` |
| `multi_mutation_transaction` | warning | two or more write steps and no transaction wording | none |
| `draft_not_wired` | info | draft with zero edges (peer-draft calls count) | none |
| `unknown_edge_target` | error | edge target does not resolve to a schema (or draft when `targetKind:"draft"`) in the snapshot | none |
| `duplicate_edge` | warning | same draft+target kind+target+kind+label twice | none |

HTTP route (additive): `POST /api/scopes/{id}/blueprint/check` returns
`{"findings":[...], "checked":{schemas,drafts,edges,rules}}`. It is read-only and never
applies a patch; clients apply a patch through the existing schema/draft `PUT` routes.
An unavailable store is `503`; an unknown scope is `404`.

CLI (additive):

```text
fnscope check --path <DIR> [--db <FILE>] [--json]
```

Human output prints one line per finding (`severity rule target message`) and a total;
`--json` prints the HTTP shape. It joins a healthy active server first and falls back to
the local store on the same rules as the other read commands.

MCP tool (additive): `check_blueprint`, accepting exactly one of `scopeId` or `path`;
the result carries the HTTP body as a text content block and failures are `isError:true`.

## 21. Path-safe code generation (2026-12-09, additive to 0.12.0)

The blueprint can be turned into real source files and immediately scanned back. Generation
is framework-neutral (the framework string is blueprint metadata; language and database drive
templates), never scaffolds an app or installs packages, and can only write inside the project root.

```rust
#[serde(rename_all = "camelCase")]
pub struct GenerateOptions {
    pub dry_run: bool, // plan only; no write, no scan
    pub overwrite: bool, // allow replacing a file without the generated marker
}

#[serde(rename_all = "camelCase")]
pub struct GeneratedFile {
    pub path: String,  // project-relative, forward slashes
    pub action: String, // created | updated | unchanged | blocked
    pub bytes: usize,
    pub diff: String,  // capped preview of the owned lines
    pub generated: bool, // target already carries the fnscope:generated marker
}

#[serde(rename_all = "camelCase")]
pub struct GeneratedLink {
    pub fn_id: String, // the draft fnId
    pub file: String,
    pub symbol: String, // deterministic function name
}

#[serde(rename_all = "camelCase")]
pub struct GeneratePlan {
    pub files: Vec<GeneratedFile>,
    pub links: Vec<GeneratedLink>,
    pub language: String,
    pub framework: Option<String>,
    pub database: Option<String>,
    pub created: usize,
    pub updated: usize,
    pub unchanged: usize,
    pub blocked: usize,
    pub applied: bool,
}

pub struct GenerateInput<'a> {
    pub root: &'a std::path::Path,
    pub blueprint: Option<&'a ProjectBlueprint>,
    pub schemas: &'a [SchemaRecord],
    pub drafts: &'a [DraftFnRecord],
    pub overwrite: bool,
}

/// Plans every file without touching disk; the same plan feeds dry-run and apply.
pub fn plan_generation(input: &GenerateInput) -> anyhow::Result<GeneratePlan>;

/// Writes `created`/`updated` files atomically inside `input.root`; skips blocked.
pub fn apply_generation(input: &GenerateInput, plan: &GeneratePlan) -> anyhow::Result<()>;
```

Path rules (reject before any write):

- A generated path is built only from fixed directories plus slugs `[a-z0-9-]`; no caller
  path segment is ever used raw.
- Absolute paths and any `..` component are rejected.
- The deepest existing ancestor of the target is canonicalized and must start with the
  canonical project root, so a symlinked directory cannot escape.
- Writes use a temporary file in the same directory followed by a rename.

Ownership: every generated file begins with a language-appropriate marker
(`// fnscope:generated`, `# fnscope:generated`) and draft functions add `fnscope:fn=<id>`.
An existing file without the marker is `blocked` unless `overwrite: true`; `blocked` files
are never written. `unchanged` files are skipped. An empty blueprint (no schemas and no
drafts) produces zero files; a blueprint with schemas but no drafts produces only the
schema file.

Framework mapping (v1, freeform strings; unknown values fall back to the language default):

| Blueprint | Schema file | Draft file |
|---|---|---|
| TypeScript | `src/models.ts` | `src/<module>/<slug>.ts` |
| TypeScript + database containing `prisma` (case-insensitive, e.g. `PostgreSQL + Prisma`) | `prisma/schema.prisma` | `src/<module>/<slug>.ts` |
| Python | `app/models.py` | `app/<module>/<slug>.py` |
| Rust | `src/generated/models.rs` | `src/generated/<module>/<slug>.rs` |
| Go | `internal/models/models.go` | `internal/<module>/<slug>.go` |
| anything else | `models.<ext>` | `<module>/<slug>.<ext>` |

HTTP (additive): `POST /api/scopes/{id}/generate` with
`{"dryRun": true|false, "overwrite": false}`. A dry run returns the plan and writes nothing.
An apply writes, then re-scans the same project (`fnscope_core::scan` + `upsert_graph`) and
refreshes the scope registry, so new functions appear in the existing views. 400 for a bad
body, 404 for an unknown scope, 409 when every file is blocked, 503 for an unavailable store.

CLI (additive):

```text
fnscope generate --path <DIR> [--dry-run] [--overwrite] [--db <FILE>] [--json]
```

Prints `action path (bytes)` per file, the link count and the applied flag. `--json` prints
the HTTP shape. Joins a healthy active server first, else runs locally.

MCP tool (additive): `generate_code`, accepting exactly one of `scopeId` or `path`, plus
optional `dryRun` and `overwrite`; the result carries the JSON body and failures are
`isError:true`.

## 22. Scanned schemas and functionâ€“schema links (2026-12-09, additive to 0.12.0)

Existing codebases can populate the Data Model canvas without manual entry. The scanner
extracts neutral schema candidates and functionâ†’schema touchpoints; the store merges them
without ever overwriting authored schemas. `FnGraph` and `schemaVersion: "1.0.0"` are
unchanged: scan artifacts travel beside the graph.

```rust
#[serde(rename_all = "camelCase")]
pub struct SchemaRecord {
    // existing id/name/description/fields/relations unchanged
    #[serde(default = "default_schema_origin")]
    pub origin: String, // authored | scanned | synced
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "sourceFile")]
    pub source_file: Option<String>,
}

#[serde(rename_all = "camelCase")]
pub struct FunctionSchemaLink {
    #[serde(rename = "fnId")]
    pub fn_id: String,
    #[serde(rename = "schemaId")]
    pub schema_id: String,
    pub kind: String, // reads | writes | creates | deletes
}

pub struct ScannedMerge {
    pub created: usize,
    pub updated: usize,
    pub protected: usize, // authored matches left untouched
    pub links: usize,
}

impl Store {
    /// Merges scanned candidates beside authored schemas; authored rows are never modified.
    pub fn upsert_scanned_schemas(
        &self,
        root: &Path,
        schemas: &[SchemaRecord],
        links: &[FunctionSchemaLink],
    ) -> anyhow::Result<ScannedMerge>;

    /// Touchpoints inferred by the last scan, for One Hop / Split / Node badges.
    pub fn schema_links(&self, root: &Path) -> anyhow::Result<Vec<FunctionSchemaLink>>;
}
```

`ScanReport` gains two additive fields:

```rust
pub struct ScanReport {
    // manifest_path/function_count/file_count/warnings unchanged
    pub schemas: Vec<SchemaRecord>,
    pub schema_links: Vec<FunctionSchemaLink>,
}
```

Store schema 7 adds `schemas.origin TEXT NOT NULL DEFAULT 'authored'`,
`schemas.source_file TEXT`, and:

```text
function_schema_links(project_id, fn_id, schema_id, kind)
  PRIMARY KEY (project_id, fn_id, schema_id, kind)
```

Merge rules:

- Default origin is `authored`; a scan candidate is `scanned`, or `synced` when its source
  file starts with the `fnscope:generated` marker.
- Match a candidate by `(source_file, name)`, then by `name`. A match whose origin is
  `authored` is **protected**: fields, relations, id, constraints and description are not
  changed; only links may reference it.
- A `scanned`/`synced` match keeps its schema id; fields are matched by name and keep their
  field id and constraint map, take the new type/required, gain new fields and drop fields
  that no longer exist in the scan. Relations match by `(target name, kind, label)` and keep
  their relation id the same way.
- A candidate with no match is inserted with generated ids.
- Canvas positions live in UI state and are never touched by a scan.
- Links for the project are replaced from the scan (they are derived data, not authored).

Parser formats (v1): Prisma `model`, SQL `CREATE TABLE` (+ `FOREIGN KEY`), exported
TypeScript interfaces/type aliases/classes, Python classes inheriting
Pydantic/SQLAlchemy bases or `@dataclass`, exported Go structs, and Rust `pub struct`s with
public fields. Noise filter: exported/public types with at least two fields, or files named
`schema.prisma`/`*.sql`; internal helper types are skipped.

Touchpoints: a scanned function links to a schema when the schema name (word-boundary,
case-insensitive, singular/plural) appears in its parameters, return type, module/file or
body. Kind is `deletes`/`creates` when the function name or the nearby body verbs say so,
`writes` for update/save/insert/mutate verbs, otherwise `reads`; the strongest kind wins per
pair.

HTTP (additive): `GET /api/scopes/{id}/schema-links` returns
`{"links":[{"fnId","schemaId","kind"}]}`. The schemas list carries `origin` and `sourceFile`
on each record.

CLI (additive): `fnscope schema links --path <DIR> [--db <FILE>] [--json]`, with the same
active-server forwarding and local fallback as the other schema commands.

MCP tool (additive): `list_schema_links`, accepting exactly one of `scopeId` or `path`.

## 23. Assistant operator actions (2026-12-09, additive to 0.13.1)

The assistant may now return a short list of validated workspace instructions alongside its prose.
This section is additive: every existing route, field and prompt rule remains valid.

```rust
pub struct AssistantRequest {
    #[serde(default)] pub fn_id: String, // empty = scope-level operator turn
    pub question: String,
    #[serde(default)] pub history: Vec<AssistantMessage>,
    #[serde(default)] pub include: Vec<String>,
}

pub struct AssistantResponse {
    pub ok: bool,
    pub answer: Option<String>,
    pub error: Option<String>,
    pub context: Option<AssistantContextSummary>,
    // Wave 4 removed the active `actions` field; see Â§42.
}
```

`AssistantContextSummary` gains `scope_only: bool`; it is `true` when `fn_id` is empty. A
scope-level turn renders the project label, function/file counts and a bounded function index
instead of one function's source, callers and steps. An unknown non-empty `fn_id` still returns
`400`.

**Historical note (superseded by Â§42).** This section described the pre-Wave-4 fenced
`fnscope-actions` envelope. Wave 4 removed the fenced parser, `AssistantActionEnvelope`,
`ACTION_ALLOWLIST` and the active `AssistantResponse.actions` field. The model now calls only the
native tools supplied by `ToolDispatcher`; a provider that returns plain prose gets a plain final
answer and no action extraction. Archived rows that still carry `assistant_messages.actions_json`
remain readable through `AssistantMessageView.actions` and the historical event projection, but
the UI renders them as read-only chips and never executes them.

Native `ui.newProject` is still the first-class "start a project/scope" tool. Its optional `name`,
`path`, `language`, `framework`, `database` and `notes` prefill the existing New Project dialog; it
creates nothing until the user chooses the folder and confirms. The system prompt tells the model to
use it for a new fnscope project instead of scaffolding a sibling through `terminal.run`, unless the
user explicitly asks for a shell scaffold.

## 24. Vision-gated viewport image (2026-12-09, additive to 0.13.1)

`AiSettingsView` gains `vision: bool`, derived from a conservative model-name allowlist. Unknown
or empty model names are text-only. `AssistantRequest` gains `image: Option<String>`, a
`data:image/png|jpeg|webp;base64,â€¦` URL capped at `MAX_IMAGE_CHARS = 2_800_000` (about 2 MB
decoded).

An image sent while the configured model is not vision-capable returns `400` before the backend is
called. A valid image is forwarded exactly once to the backend. Text-only requests serialize the
user message `content` as a string, unchanged; image requests use the OpenAI content-part array
`[{type:"text",text},{type:"image_url",image_url:{url}}]`.

The UI exposes no camera control when `vision` is false. `ui.captureViewport` accepts an optional
`target` of `canvas`, `drawer` or `auto`; the handler captures the open drawer for `auto`, otherwise
the canvas, as a JPEG no wider than 1024 px at quality 0.62.

## 25. Optional voice proxy (2026-12-09, additive to 0.13.1)

The embedded UI cannot call a third-party voice service directly: the CSP is
`connect-src 'self'`. Three additive routes proxy Speech Spark from the local server.

- `GET /api/voice/status` â†’ `{"available","provider","tts","stt"}`. It probes
  `{FNSCOPE_SPEECHSPARK_URL}/api/health` with a 2 s timeout; any failure returns
  `available:false`. The token is never returned.
- `POST /api/voice/tts` with `{"text","voiceId"?}` â†’ the provider's WAV bytes as `audio/wav`.
  Text is trimmed and capped at 600 characters.
- `POST /api/voice/stt?sessionId={id}&sequence={n}` with a raw `audio/wav` body â†’ the provider's
  transcript JSON. The body is capped at 512 KiB; the session id is 1-64 ASCII letters, digits,
  dashes or underscores.

Configuration environment: `FNSCOPE_SPEECHSPARK_URL` (default `http://127.0.0.1:3847`),
`FNSCOPE_SPEECHSPARK_TOKEN` (optional bearer, never echoed) and `FNSCOPE_SPEECHSPARK_VOICE`
(default `en_US-lessac-medium`). A missing or unreachable provider hides every voice control.
The UI plugin contract is `isAvailable / startListening / stopListening / speak`; Speech Spark is
preferred when both directions answer, otherwise the browser's own recognition is the fallback, and
otherwise no mic is rendered.

## 26. Hybrid PTY terminal sessions (2026-12-09, additive to 0.13.1)

A server-owned PTY registry lets the browser and desktop share persistent interactive sessions.
This section is additive; the desktop Cards runner and every existing route remain valid.

```rust
pub struct CreateRequest { pub owner: String, pub title: Option<String>,
    pub command: Option<String>, pub cwd: Option<String>,
    pub rows: Option<u16>, pub cols: Option<u16> }
pub struct SessionView { pub id: String, pub title: String, pub owner: Owner,
    pub status: SessionStatus, pub exit_code: Option<i32>, pub command: Option<String> }
pub enum SessionStatus { Idle, Running, AwaitingInput, Exited } // "awaiting_input" on the wire
```

Routes (all return 403 unless the listener is bound to a loopback address):

- `POST /api/terminal/sessions` â†’ `SessionView`. `owner` is `user` or `agent`; `command` absent opens
  an interactive shell. Rows/columns are clamped (2â€“200, 10â€“400). At most 32 sessions; at the cap
  the oldest exited session is evicted (see Â§75) and only an all-live cap returns 400.
- `GET /api/terminal/sessions` â†’ `{"sessions":[SessionView]}` oldest first.
- `POST /api/terminal/sessions/{id}/input` `{"input"}` â†’ 204. Raw bytes, including `\r` and `\x03`.
- `POST /api/terminal/sessions/{id}/resize` `{"rows","cols"}` â†’ 204.
- `GET /api/terminal/sessions/{id}/output?lines=25` â†’
  `{"sessionId","status","exitCode","command","digest","durationMs","text"}`. `text` is
  ANSI-stripped and capped at 1,200 characters; `digest`/`durationMs` are null until exit.
- `DELETE /api/terminal/sessions/{id}` â†’ 204; kills the child and removes the session.
- `GET /api/terminal/sessions/{id}/stream` â†’ SSE. `event: output`, `data:` base64 raw PTY bytes;
  `event: status`, `data: {"status","exitCode"}`; 15 s keep-alive.

Digest: `"{command} Â· exit {code} Â· {durationMs} ms"` plus the newest 5 lines on exit 0 or newest 25
on non-zero, hard-capped at 1,200 characters. Raw PTY output is never sent to the assistant.

The shell is `FNSCOPE_TERMINAL_SHELL`, else `powershell.exe` on Windows, else `$SHELL` or `/bin/sh`.
Command sessions run `-lc <command>` (POSIX), `-Command <command>` (PowerShell) or `/C <command>`
(cmd). The PTY sets `TERM=xterm-256color` and `FNSCOPE_TERMINAL=1`.

## 27. Session-aware agent terminal verbs (2026-12-09, additive to 0.13.1)

The assistant may now start, answer and inspect Â§26 PTY sessions through three action verbs in
addition to `terminal.open`. This section is additive: no Â§23/Â§26 route, field or meaning changes,
and no new HTTP route is introduced â€” the verbs are action-layer handlers over the Â§26 API.

| Verb | Arguments | Class | Handler result |
| --- | --- | --- | --- |
| `terminal.run` | `{ command: string, sessionId?: string, timeoutMs?: number }` | destructive | `{ status, sessionId, exitCode?, digest?, tail }` |
| `terminal.send` | `{ sessionId: string, input: string }` | destructive | `{ status, sessionId, exitCode?, digest?, tail }` |
| `terminal.read` | `{ sessionId: string, lines?: number }` | read-only | `{ status, sessionId, exitCode?, digest?, tail }` |

`status` is `done`, `awaiting_input` or `running`. `exitCode` and `digest` are present only after the
session exits; `tail` is always an ANSI-stripped Â§26 text tail. Raw PTY bytes never enter the chat
or the model context.

- `terminal.run` without `sessionId` creates an agent-owned Â§26 command session with `command`, then
  polls the output route every 150 ms until the session exits or the action times out. `timeoutMs`
  defaults to 30,000 ms and is capped at 120,000 ms; malformed values fall back to the default.
  Exit returns `status: "done"` with `exitCode` and the stripped `digest`. A timeout returns
  `awaiting_input` when the tail matches the prompt heuristic, otherwise `running`, so the operator
  can inspect or take over the live session.
- `terminal.run` with `sessionId` writes `command + "\r"` into that session, waits a short quiet
  window and returns the tail. Completion is observed by a later `terminal.read`, never guessed.
- `terminal.send` writes `input` verbatim â€” no newline is added â€” to `sessionId`, then returns the
  tail. It always requires the Â§23 UI Allow gate. A manual key in that session cancels a matching
  pending confirmation chip and labels it "You took over this prompt"; no assistant message is
  injected.
- `terminal.read` fetches the ANSI-stripped tail with `lines` defaulting to 25 and clamped to 1..100.
  It is not gated because it cannot mutate the shell.

Results render inside the action chip: the `digest` first, then the `tail`, plus a `Show Terminal`
button when the result carries a `sessionId`. The button sets `terminalOpen: true`,
`terminalTab: "pty"` and `terminalSessionId` through an explicit user click; it never focuses the
xterm input. Agent runs never change the tab, selected session or focus by themselves.

The Â§23 allowlist extends `terminal.{open,run}` to `terminal.{open,run,send,read}`; `terminal.run`
and `terminal.send` join the destructive set, while `terminal.read` stays read-only.

## 28. Assistant session memory and recall (2026-12-09, additive to 0.14.1)

One continuous assistant session per canonical scope. Store schema 8 adds two tables; no existing
table, `FnGraph` field or route changes.

### 28.1 Store

```rust
pub const STORE_SCHEMA_VERSION: i64 = 8;

pub struct AssistantSession {
    pub id: String,              // as_<hex>
    pub scope_id: String,        // canonical root, unique
    pub culture_notes: String,   // deterministic index JSON
    pub compaction_mode: String, // "deterministic" | "llm"
    pub token_ceiling: i64,      // 16000 | 50000 | 200000
    pub focus_seq: i64,          // Clear Working Focus boundary
    pub created_at: String,
    pub updated_at: String,
}

pub struct AssistantMessage {
    pub id: String,              // am_<hex>
    pub session_id: String,
    pub seq: i64,                // monotonic per session, rendered as m<seq>
    pub role: String,            // "user" | "assistant"
    pub content: String,
    pub status: String,          // streaming | awaiting_confirmation | complete | interrupted
    pub actions_json: Option<String>,
    pub source_msg_id: Option<String>,
    pub created_at: String,
}

pub fn message_ref(seq: i64) -> String; // "m<seq>"
```

`assistant_sessions(id, scope_id UNIQUE, culture_notes, compaction_mode, token_ceiling, focus_seq,
created_at, updated_at)` and `assistant_messages(id, session_id FK, seq, role, content, status,
actions_json, source_msg_id, created_at, UNIQUE(session_id, seq))` are created idempotently.
Forgetting a project deletes its assistant rows in the same transaction.

Store helpers (additive): `get_or_create_assistant_session(scope_id)`,
`append_assistant_message(session_id, role, content, status, actions_json, source_msg_id)`,
`update_assistant_message(session_id, seq, status, content, actions_json)`,
`list_assistant_messages(session_id, limit)`,
`recall_assistant_messages(session_id, query)`, `reset_assistant_focus(session_id)`,
`set_assistant_settings(session_id, token_ceiling, compaction_mode)`.

### 28.1a Multi-owner sessions (schema 28, additive 2026-12-24)

Store schema 28 rebuilds `assistant_sessions` with `owner_key TEXT NOT NULL DEFAULT 'main'`
and `UNIQUE(scope_id, owner_key)` instead of `scope_id UNIQUE`; existing v27 rows migrate
as `main`. `AssistantSession` gains `pub owner_key: String` (`main` for the human thread,
`watcher:<id>` for a watcher). Schema 28 is idempotent and preserves child rows through the
`assistant_sessions(id)` foreign keys.

```rust
pub const STORE_SCHEMA_VERSION: i64 = 28;
pub const MAIN_SESSION_OWNER: &str = "main";

pub fn get_assistant_session_for_owner(&self, scope_id: &str, owner_key: &str)
    -> Result<Option<AssistantSession>>;
pub fn get_or_create_assistant_session_for_owner(&self, scope_id: &str, owner_key: &str)
    -> Result<AssistantSession>;
pub fn get_or_create_assistant_session_for_owner_with_defaults(&self, scope_id: &str,
    owner_key: &str, token_ceiling: i64, compaction_mode: &str) -> Result<AssistantSession>;
pub fn delete_assistant_session_for_owner(&self, scope_id: &str, owner_key: &str)
    -> Result<bool>;
```

- Existing helpers (`get_assistant_session`, `get_or_create_assistant_session`,
  `get_or_create_assistant_session_with_defaults`) operate on `owner_key = "main"`.
  Owner keys are trimmed and must not be empty.
- Engine bindings remain keyed by `(engine_id, assistant_session_id)`, so each owner has
  its own per-engine binding and deletion cascades to messages, scopes, runs and bindings.
- The server watcher reset route deletes the watcher owner's session for the project
  (`watchers::session_owner(id) == "watcher:<id>"`) after clearing its scope state.

### 28.2 HTTP

`GET /api/assistant/session?scopeId=<canonical-root>` â€” 200:
```json
{
  "session": {"id":"as_â€¦","scopeId":"â€¦","createdAt":"â€¦","updatedAt":"â€¦","compactionMode":"deterministic","tokenCeiling":200000,"focusSeq":0,"cultureNotes":""},
  "messages": [{"id":"am_â€¦","seq":1,"ref":"m1","role":"user","content":"â€¦","status":"complete","createdAt":"â€¦"}],
  "pending": [{"id":"inb_â€¦","seq":1,"delivery":"queue","text":"â€¦","createdAt":"â€¦"}]
}
```
`pending` is omitted when empty. 404 unknown scope; 400 missing `scopeId`.
`GET /api/scopes/{id}/assistant/session` is an alias.

The server-owned session runtime lives in `crates/fnscope-server/src/session/`
and owns session keys, durable pending-input inbox admission/list/steer/queue/
cancel, pending pump delivery, cancellation/status routes and snapshot hydration.
Schema 31 adds `session_inbox` (`id`, `assistant_session_id` cascade FK,
`project_scope_id`, `owner_key`, monotonic `seq`, `delivery` = `queue`|`steer`,
`text`, `request_json`, timestamps). Pending rows stay outside
`assistant_messages` until delivery.

Session inbox routes:

- `POST /api/scopes/{id}/assistant/inbox` â€” `AssistantRequest` fields plus
  `delivery: "queue" | "steer"` (default `queue`). Returns 200
  `{"ok":true,"sessionId":"as_â€¦","pending":{â€¦}}`; validates question/mode/access
  before admission. `queue` waits for the active main turn then runs FIFO;
  `steer` takes priority at the next safe boundary (cooperatively cancels an
  active human turn while preserving partial output, then runs the steered
  prompt). Human admission cancels watcher countdowns and queued watcher
  auto-continues with `human` stop notices.
- `GET /api/scopes/{id}/assistant/inbox` â€” `{"pending":[...]}` oldest-first.
- `POST /api/scopes/{id}/assistant/inbox/{item_id}/steer` and `.../queue` â€”
  change one pending row's delivery; unknown/delivered ids are 404.
- `POST /api/scopes/{id}/assistant/inbox/{item_id}/cancel` â€”
  `{"ok":true,"cancelled":true,"id":"inb_â€¦"}` without calling the model.

Pending changes publish a session-level `StreamEvent` with `kind:"InboxChanged"`,
empty `scopeId`, and `payload:{"pending":N}` on the existing assistant stream.
Pending rows survive restart and wake their session pump on router start.

`POST /api/assistant/session/reset?scopeId=â€¦` â€” advances `focus_seq` to the newest message, clears
`culture_notes`, returns the same shape.

`POST /api/assistant/session/settings?scopeId=â€¦` body:
`{"tokenCeiling":200000,"compactionMode":"deterministic"}` â€” updates the active session and returns
the same shape. Invalid ceiling/mode â†’ 400.

`POST /api/assistant` / `/api/scopes/{id}/assistant` responses add:
`"sessionId": String`, `"userSeq": i64`, `"assistantSeq": i64`, `"assistantStatus": String`,
`"turnId": String` (Â§58). Existing `ok`, `answer`, `error`, `context` and status codes are
unchanged. Wave 4 (Â§42) removed the active `actions` response field; historical archives still
expose `actions` on message rows.

`POST /api/scopes/{id}/assistant` runs through the server TurnController (Â§58). A human request
on the main conversation gets `409 Conflict` (JSON `AssistantResponse` with `ok:false`) only when
another human turn is already active on that conversation; rejection happens before persisting
or calling the model. If a watcher auto-continue is active, the human request cancels it, drops
queued watcher auto-continues with `human` stop notices, waits for the active lease to release,
and then runs the human turn. A late `session.idle` from a prior aborted turn is ignored until
the current turn reports busy, creates an assistant message or finishes.

`POST /api/scopes/{id}/assistant/cancel` â€” cancels every live agent turn whose project root
matches that scope and returns `{"ok":true,"cancelled":N}` with the number of live turns; an
unknown or invalid scope is a 404 with the usual error body. The controller checks its
`CancelToken` at every step boundary and before every tool call, so the turn seals as
`interrupted` at the next boundary. A non-streaming backend, tool or opaque engine call already
executing still finishes; built-in SSE model reads are cancellation-aware, so a cancel/steer
stops at the next streamed frame and returns the streamed prose collected so far without
accepting later frames or recording the cancelled call's usage. Any assistant prose already
produced (late reply text, streamed text or accumulated OpenCode text parts) stays on the
interrupted assistant message, and no late `FinalReply` is emitted, so Stop/steer does not erase
the current output. UI hydration also keeps an interrupted assistant row whose persisted scope
trace has events even when no prose arrived; truly empty interrupted placeholders stay hidden.
The browser must call the cancel route because aborting the ask fetch does not stop the blocking
loop. Â§58 adds the turn-targeted cancel route (`POST /api/scopes/{id}/turns/{turn_id}/cancel`)
and the `GET /api/scopes/{id}/assistant/status` snapshot.

`DELETE /api/scopes/{id}` cancels every live turn for the project, waits up to five seconds for
the loop to retire its registry entry, then calls `Store::forget`. A turn cancelled this way
seals as `interrupted` and its late writes fail against the removed project; the agent's own
`workspace.scanProject` / `workspace.generateCode` refuse to write once their token is cancelled.


`AssistantRequest` also accepts optional `terminalDigest` (the ANSI-stripped terminal tail). It is
placed in the dynamic prompt tail for that turn and is never persisted as a message.

`AssistantRequest` also accepts optional `activeContext` and `focus` strings. They join the dynamic
prompt tail in the order `focus`, `activeContext`, `question`; only `question` is archived as the user
turn. Hidden context therefore never reaches the session archive, a rendered user bubble or a
replayed history turn. A client that still packs context into `question` remains valid, and the UI
strips the legacy `Active context:` / `The user explicitly mentions:` prefixes when it hydrates an
older archive.

### 28.3 Prompt and recall

The backend receives `(system, history, prompt, image)`. `system` is the static prompt plus the
session culture; `history` is the 20K hot window plus the 15K recall slot; `prompt` is the live
workspace anchor plus up to five Memory Hints plus the terminal digest plus the question. Total
tokens are bounded by `token_ceiling` using `ceil(chars / 4)`. `actions_json` is never serialized
into prompt text.

Wave 4 (Â§42) removed the server-internal fenced `session.recall` envelope and its recall loop.
Memory Hints are still injected from deterministic history scanning; archived `RecallQuery` store
helpers remain for historical data and diagnostics, but no model text is parsed into a recall
request.

### 28.4 AI settings

`ai.json` gains `tokenCeiling` (default 200000) and `compactionMode` (default `deterministic`).
`GET/POST /api/ai/settings` and `AiSettingsView` expose both; saving updates the active session.
Older files load with the defaults.

## 29. Execution Scope event log (2026-12-11, additive to 0.16.4)

Schema 9 adds two append-only tables. Every existing table, route and field is unchanged.

```sql
agent_scopes(
  id TEXT PRIMARY KEY,              -- s<assistant_seq> or s<parent>.<k>
  session_id TEXT NOT NULL,         -- assistant_sessions.id, cascade
  assistant_seq INTEGER NOT NULL,   -- the #mN reply that owns the scope
  parent_scope_id TEXT,             -- null for a primary turn
  mode TEXT NOT NULL,               -- plan | build (legacy orchestrator reads as build)
  status TEXT NOT NULL,             -- open | awaiting_approval | sealed
  title TEXT NOT NULL,
  opened_at TEXT NOT NULL,
  sealed_at TEXT,
  seal_reason TEXT                  -- final | cancelled | step_limit | error | permission_denied
);

agent_events(
  id TEXT PRIMARY KEY,              -- ae_<hex>
  scope_id TEXT NOT NULL,           -- agent_scopes.id, cascade
  seq INTEGER NOT NULL,             -- monotonic per scope, unique(scope_id, seq)
  kind TEXT NOT NULL,
  call_id TEXT,
  payload_json TEXT NOT NULL,
  created_at TEXT NOT NULL
);
```

`GET /api/scopes/{id}/assistant/scopes/{scope_id}/events?after=<seq>` returns:

```json
{
  "scopeId": "s2",
  "projected": false,
  "scope": { "id": "s2", "assistantSeq": 2, "mode": "build", "status": "sealed", "sealReason": "final" },
  "events": [
    { "seq": 1, "kind": "ScopeOpened", "callId": null, "payload": {}, "createdAt": "..." }
  ]
}
```

Canonical `kind` values: `ScopeOpened`, `StepStarted`, `ThoughtStarted`, `ThoughtDelta`,
`ThoughtCompleted`, `ThoughtSummary`, `InterimMessage`, `TasksUpdated`, `ActionProposed`,
`PermissionAsked`,
`PermissionReplied`, `ActionStarted`, `Observation`, `WorkspaceInvalidated`, `Diagnostics`,
`ActionFailed`, `FocusChanged`, `UiCommand`, `ScopeSealed`, `FinalReply`.

Upgrade 1 additive event fields: `ThoughtCompleted.fullText` carries the complete unedited reasoning
for the step (while `summary` remains the short label) and `ActionProposed.args` carries the full
tool arguments for lossless session export. Oversized tool/runner/terminal output is written verbatim
under `<temp_dir>/fnscope-spill/<scope_id>/`; observations carry `spillPath`, `totalLines`,
`headPreview`, `tailPreview` and a `hint` instead of discarding content.

When a scope has no event rows, the route projects the archived `assistant_messages.actions_json`
into the same event view and sets `"projected": true`; the UI keeps its action-chip fallback for
older servers. The scope id stays `s<assistantSeq>` and the event seq is per scope.

## 30. Server-owned ReAct loop and live scope stream (2026-12-11, additive to 0.16.4)

`AssistantRequest` gains `agentLoop` (default `false`). When true and the archive exists, the
server opens `s<assistantSeq>`, runs a bounded ReAct loop (default 10 steps) and persists every
step in `agent_events`. The provider request uses the output ceiling in Â§50 (32k tokens by
default, overridable with `FNSCOPE_MAX_OUTPUT_TOKENS`).

P1 server tools are read-only and root-contained:

- `workspace.read_file { path, offset?, limit? }` -> line-numbered text (default 400 lines, max
  1000); unpaged reads keep the 96 KB guard, while `offset`/`limit` page large files and files under
  `<temp_dir>/fnscope-spill/`.
- `workspace.list_dir { path }` -> sorted entries, directories suffixed `/`.
- `workspace.search_file { path, pattern, caseSensitive?, maxMatches? }` -> matching line numbers
  with surrounding context lines in project or spill files.
- `workspace.delete_temp_file { path }` -> removes one file strictly inside `fnscope-spill/`.

The controller loops model -> tool -> observation -> model. Calls to tools the server does not own
were originally deferred to `actions_json`; Â§37 supersedes that path for the agent loop. All
catalog tools are executable through the one registry, and `ui.*`/frontend tools are bridged to
the browser inside the turn. A repeated `(tool, args, result)` signature injects a synthetic
`ok:false` observation from 3 repeats instead of sealing; `max_steps` seals `step_limit` rather
than looping.

`GET /api/scopes/{id}/assistant/stream?scopeId=s2` is the SSE feed. Each persisted event is sent
as `event: agent` with a JSON body:

```json
{ "scopeId": "s2", "seq": 3, "kind": "Observation", "callId": "call-1", "payload": { "ok": true }, "createdAt": "..." }
```

Events are persisted before broadcast. A slow client may receive `event: gap` with `{ "missed": N }`;
it rehydrates with the per-scope events route. The POST response keeps `ok`, `answer`, `error`,
`context`, `sessionId`, `userSeq`, `assistantSeq`, `assistantStatus` and `wrote`; the active
`actions` field was removed in Wave 4 (Â§42).

The UI opens the stream while a real scope is selected, buffers events by `s<seq>`, and renders
rows inside the existing `#sN` scope. Historical turns keep the `actions_json` projection fallback.

## 31. Native tool schemas and validation repair (2026-12-11, additive to 0.16.4)

`AssistantBackend` gains an optional `answer_with_tools(system, history, prompt, image, tools)`
method. Its default calls `answer` and returns `BackendReply::Text`, so every existing fake and
older provider keeps working. The OpenAI-compatible adapter sends the advertised tools with
`tool_choice: "auto"` and parses `choices[0].message.tool_calls` into
`BackendReply::ToolCalls { text, calls }`.

The server advertises the full legacy action catalog as JSON Schema, including the nested shapes
the model previously had to guess:

- `blueprint.upsertSchema`: `schema` with `name`, optional `id`/`description`, `fields[{name,
  fieldType, required, constraints}]`, `relations`.
- `blueprint.upsertDraft`: `draft` with `name`, `kind`, `module`, `inputs[{name, fieldType,
  required, default}]`, `steps[{title, detail, code, language}]`, `returns`, `errors`, `edges`.
- `workspace.generateCode`: optional `dryRun` (defaults true) and `overwrite`.
- `ui.*`, `terminal.*`, `workspace.*` and `blueprint.delete*`/`wireEdge` as catalogued.

Every model tool call is validated against its advertised schema at the controller boundary. A
missing/wrong field emits an `ActionFailed` observation with the exact message and appends a
`role: "tool"` transcript entry; the model gets the next step to correct it. At most the normal
step budget applies.

Tools the server does not execute were originally deferred to `actions_json` only after their
arguments passed validation; Â§37 replaces that deferral with `UiBridgeTransport` execution for
`ui.*`, `app.*`, `workspace.applyFix` and terminal panel verbs. Wave 4 (Â§42) removes the fenced
`fnscope-actions` fallback entirely: only native tool calls reach the validator, dispatcher and
observation log. A provider without native tool calling receives plain prose only.

Provider-facing function names are wire-safe: `ToolSpec::to_openai` and native replay of assistant
tool calls render canonical dotted names through `tool_names::wire_tool_name` (characters outside
`[A-Za-z0-9_-]` become `_`, so `code.run` is sent as `code_run`; strict OpenAI-compatible providers
reject dots with HTTP 400). The canonical name stays in the registry, transcript, discovery, MCP
and this contract; `FenceModel` maps returned call names back through `resolve_tool_name` against
the advertised list before the controller sees them, so both `code_run` and `code.run` dispatch.

## 32. Suspended permissions and plan/build modes (2026-12-11, additive to 0.16.4)

`AssistantRequest` gains `mode` (`plan` or `build`, default `build`). The scope stores the mode;
`plan` advertises only read/inspect tools and denies mutations. `build` allows the full catalog;
destructive terminal and blueprint-delete actions are `ask`.

Permission rules are ordered and last-match-wins with the lattice `deny > ask > allow`. The server
policy has a broad allow followed by `ask` rules; `plan` starts from deny and allows read/list,
check, invoke, terminal read/open and all `ui.*`. A shared mutability classifier
(`catalog::is_mutating` delegating to the argument-aware `opencode::tool_is_mutating`) overrides
the plan and limited allow-lists, so `workspace.scanProject` (a store/graph rescan) is mutating:
plan neither advertises nor allows it (`Policy::plan` and `catalog::tools_for_mode("plan")` exclude
it). Mode and access spellings are normalized case- and whitespace-insensitively once
(`agent::mode::is_plan_mode` / `is_limited_access`), so `" PLAN "` and `" LIMITED "` choose the
same policy as their lowercase forms.

Per-session policy is applied through `ServerPermission::with_policy(&allowed_tools, read_only)`.
An empty allowlist admits every tool; a non-empty set admits only listed tools, matching canonical
dotted names and the `fnscope_`/underscore spellings used by MCP and OpenCode. The hard read-only
flag denies every mutating tool (through the argument-aware shared classifier) and native
shell/edit (`shell`, `bash`, `edit`, `write`, `patch`) even under full access or a remembered
"Always" rule. Both denials surface as the typed `permission` error naming the tool. `TurnInput`,
`CodeContext` and `McpContext` carry the fields into the built-in turn, delegated children, nested
Code Mode calls and the stateless MCP/REST bridge. When an allowlist is set, Code Mode's signature
index, `fnscope.list()` and `fnscope.describe()` expose only allowed tools (the outer `code.run`
entry stays exempt so nested calls can still be evaluated); the gate enforces the same allowlist
before dispatch.

When a server-owned tool evaluates to `ask`, the gate reports whether a UI stream can answer it
(`PermissionGate::can_prompt`; `ServerPermission::approvals_available()` requires a live SSE
stream attached for that gate's assistant session and is false for headless/stateless callers).
With no session-matched stream the dispatcher fails closed before notifying the observer, returning
a `permission_unavailable` observation ("approval requires an attached UI stream") and persisting
no `PermissionAsked` or `PermissionReplied` event. With an attached stream, the controller emits
`PermissionAsked` and blocks on a reply channel inside the active tool task. The scope stays open
(`Scope open - Waiting for approval`). The UI posts:

`POST /api/scopes/{id}/assistant/scopes/{scope_id}/permissions/{call_id}`
body `{ "reply": "once" | "always" | "reject", "feedback": "optional" }`

- `once` resumes and executes the same call.
- `always` resumes, executes, and appends an allow rule for that tool.
- `reject` resumes with a `PermissionReplied` and an `ActionFailed` observation; optional feedback is
  given to the model.
- An unknown/expired call returns 404; a 600-second wait becomes a rejection, never a silent allow.

Deferred UI actions are checked too: `plan` denies a mutation with an `ActionFailed` observation
and never archives it as an action. In Wave 2 (Â§37) frontend tools execute inside the active scope
through the bridge after the same permission check; no action is deferred or archived.

Limited access (`access: "limited"`) asks before mutating tools (via the shared classifier,
argument-aware: simulated `workspace.invokeFn` (`live: false`) and `workspace.generateCode`
(`dryRun: true`) remain reads) and fails closed as `permission_unavailable` when no session-matched
UI stream can answer. The stateless REST and MCP routes are headless and never wait for an
approval.

## 33. Real mutations, code bodies, live invoke and diagnostics (2026-12-11, additive to 0.16.4)

Store schema version is **10**: `draft_fn_steps` gains `code` and `language` (both `TEXT NOT NULL
DEFAULT ''`). `DraftFnStep` gains `code` and `language` (empty on older rows). Codegen emits a step's
`code` verbatim, indented for the stack, and only falls back to `return undefined` / `todo!()` /
`NotImplementedError` when no step has a body.

New server-owned tools (all gated by the P3 policy):

- `workspace.write_file { path, content }` - root-contained, rescan after writing.
- `workspace.patch_file { path, find, replace }` - exact first occurrence, rescan after writing.
- `workspace.scanProject { path? }` - re-parses the current root only; another path is rejected.
- `workspace.checkBlueprint {}` - runs the deterministic audit over the stored schemas, drafts and
  edges and returns the same `BlueprintCheck` the HTTP route returns. It is an observation, never a
  UI deferral.
- `workspace.generateCode { dryRun?, overwrite? }` - dry run by default; `dryRun:false` writes and
  rescans. This tool is no longer deferred to the UI.
- `workspace.invokeFn { fnId, args?, className?, receiverArgs?, live? }` - detects `node`, `python3`,
  `go` or `cargo` from the function's file extension. A live envelope carries `simulated:false`; when
  no runtime exists the call returns a simulated envelope with `simulated:true` and a `SIMULATED`
  summary, unless `live:true` was requested, which fails instead of pretending. The `Observation`
  event carries `simulated` so `#sN` renders a `SIM` badge.

`DTO /api/workspace/refresh` now rescans every registered scope root before reloading the registry and
returns `rescanned: true`. `POST /api/scopes/{id}/invoke` and `/invoke/stream` keep their existing
contract.

After a successful mutation (`write_file`, `patch_file`, `generateCode` with `dryRun:false`) the
controller asks the stack for a check: `npx tsc --noEmit` (when `node_modules/.bin/tsc` exists),
`node --check src`, `python -m pytest -q`, `go vet ./...` or `cargo check --quiet`. It emits one
`Diagnostics { command, ok, errors }` event and feeds the error lines back to the model as a tool
observation so repair happens before sealing. `AssistantResponse.wrote` is true when the turn changed
files; the UI reloads the graph and keyed views on that flag.

## 34. Sub-agent delegation and MCP tools (2026-12-11, additive to 0.16.4)

The parent scope gains one tool:

`task { prompt, subagent_type?: "explore" | "plan" | "build", description? }`

Each call opens a child scope `s<parentSeq>.<k>` (`k` starts at 1), stores `parent_scope_id`, and runs
the same bounded controller with an empty history and the task prompt as the child question. `explore`
and `plan` use the `plan` policy; `build` uses `build`. Child scopes never receive the `task` tool, so
delegation depth is one. A child seal does not archive an assistant message; its result is the concise
`TaskOutcome { scopeId, answer, steps, sealed }` returned to the parent.

Successful `Observation` events gain an optional `childScopeId`. The parent transcript receives the
child answer as the tool observation summary, and the UI fetches `s<parent>.<k>` events and renders
them as a collapsible sub-scope under the `task` row.

`fnscope-agent::delegation` defines `ExternalHarness` (`run(&TaskRequest) -> Result<TaskOutcome, String>`)
and `TaskTool`; the local sub-agent is one implementation, so an external runtime can replace it.

MCP bridge: `McpClient` lists and calls tools; `register_mcp_tools(registry, server, client)` registers
each as `<server>_<tool>` with the server's JSON Schema, under the existing `allow`/`ask`/`deny`
policy. The server ships `StdioMcpClient` (newline-delimited JSON-RPC, `initialize` +
`notifications/initialized` + `tools/list` + `tools/call`). Servers are configured with
`FNSCOPE_MCP_SERVERS` as a JSON array of `{ "name", "command", "args": [] }`; an absent or malformed
value leaves the built-in catalog unchanged. Only the parent scope registers MCP tools.

## 35. Live trace, task manager, server shell and progressive tools (2026-12-12)

### Events

- `ThoughtStarted { step }` / `ThoughtDelta { step, text }` /
  `ThoughtCompleted { step, durationMs, summary }` wrap every model call. `summary` is the
  provider's `reasoning_content` when present, otherwise its stated prose.
- `TasksUpdated { tasks: [{ id, title, status }] }` carries the whole task list; `status` is
  `pending`, `in_progress` or `completed`.
- `ActionStarted` carries a server-written `label` (`Write  src/a.py`, `Shell  pytest -q`,
  `Blueprint  upsertDraft signup`). `Observation` carries `durationMs` and a full `output` JSON
  string. `WorkspaceInvalidated { paths }` replaces the `wrote` flag as the refresh trigger.
- `StepStarted` stays persisted as an internal boundary and is not rendered as a row.

### Control tools

- `tools.discover { tools }` loads full JSON Schemas into the active turn. Only core tools
  (`tools.discover`, `todo_write`, `workspace.read_file`, `workspace.list_dir`,
  `workspace.searchFunctions`, `workspace.getFunction`, `workspace.setFocus`,
  `workspace.clearFocus`, `blueprint.listSchemas`, `task`) are callable before discovery; calling an
  executable tool that is not loaded fails with a repair observation.
- `todo_write { tasks }` replaces the task list, emits `TasksUpdated`, and injects the live list into
  the model tail. When every task is completed the controller appends one system nudge to finish.
  A text-only final reply with open tasks gets at most two continuation nudges (a `ThoughtSummary`
  plus a system tail message) before the scope seals `final`; the nudge never rewrites the model
  text. Deferred UI-only batches no longer exist.

### Graph and blueprint tools

- `workspace.searchFunctions { query?, module? }` and `workspace.getFunction { fnId }` read the stored
  graph so the model can find the id `workspace.invokeFn` needs.
- `blueprint.upsertSchema`, `upsertDraft`, `deleteSchema`, `deleteDraft`, `wireEdge` and the
  `upsertEdge` alias are server-executed. `upsertSchema`/`upsertDraft` return the full saved record;
  `wireEdge` returns `{ id, fnId, target, kind, label }`.
- `terminal.run { command, timeoutMs? }` executes in the shared PTY registry, so the assistant panel
  and terminal dock see the same shell id, command and output. Non-zero exits keep stdout/stderr in
  the observation.

### Policy, loop control and diagnostics

- The model adapter receives the mode (`plan`/`build`) and states the allowed/denied boundary.
- The doom guard counts denied, rejected and failed calls with normalized arguments. At three
  repeats it injects a synthetic `ok:false` observation; repeated or alternating calls never seal
  on their own, only the step budget can end a still-repeating turn (`step_limit`). The default
  step budget is 24: a seven-task module build legitimately needs more than 16 steps.
- Diagnostics select a command whose binary and target exist. Python uses pytest only when it is
  installed and tests exist, otherwise `py_compile` on changed files; TypeScript uses `tsc` only with
  a tsconfig and local tsc, otherwise `node --check` for JS; Go/Rust check their manifests. A failed
  command always returns non-empty error lines.
- `open_agent_scope` resets a reused scope id: scope ids are per session (`s2` in every project), so a
  new turn must not inherit another session's events.

### Access level

- `AssistantRequest.access` is `full` (default) or `limited`; an unknown value is a 400.
- `full` allows standard reads, writes, blueprint mutations, codegen and shell commands, while explicit
  deny rules still win. A destructive shell segment (`rm -r`/`-R` targeting an absolute, home,
  variable, parent or root-glob path; `sudo`/`doas`; `mkfs`; `dd of=`; shutdown/reboot; or an inline
  `sh -c` script containing one) is denied before any remembered rule or policy. `plan` mode denies
  mutations, live code execution and delegation: `workspace.invokeFn` runs only with `live:false`,
  `flow.run` only when every step is a read, and `task` is denied.
- `limited` asks before `terminal.run`/`terminal.send`, `write_file`, `patch_file`, `generateCode`
  with `dryRun:false`, and blueprint deletes; reads and dry-run codegen stay allowed.
- Clicking **Always** stores a session rule in schema 11 table `agent_permission_rules`. Shell rules
  keep a normalized command prefix (`pytest -q` -> `pytest`, `cargo check --all` -> `cargo check`);
  other tools remember the whole tool. The rule is reloaded for later turns in the same session.
- Terminal sessions are visible in the shared PTY dock. A remote development server may opt in with
  `FNSCOPE_ALLOW_REMOTE_TERMINAL=1`; loopback remains the default.

## 36. Streaming thoughts, focus, rich approvals and replies (2026-12-13)

Store schema version is **12**: `assistant_messages` gains `reply_to_seq INTEGER` and
`reply_snippet TEXT`. Both are nullable; the column-list migration adds them to existing stores.
`AssistantMessage` and the archive view expose `replyToSeq` / `replySnippet` only when set.

### Streaming thoughts

- `ThoughtDelta { step, text }` is persisted and broadcast for each provider reasoning or pre-tool
  prose fragment. `ThoughtStarted` still opens the row and `ThoughtCompleted` closes it with
  `durationMs` and a summary that replaces the streamed text.
- `OpenAiAssistant` requests `"stream": true` and parses `data:` SSE frames. It joins fragmented
  `tool_calls` names/arguments by index, forwards `reasoning_content` (or `reasoning` / `thinking`)
  deltas, forwards `content` deltas only while no reasoning and no tool call has arrived, and falls
  back to the non-streaming body when a gateway answers with plain JSON. A backend without streams
  (tests, fakes) forwards one delta so the UI never renders an empty thought row.

### Focus

- `workspace.setFocus { kind?, target }` resolves `target` against the scanned functions, then the
  blueprint drafts and schemas, then files under the root. `kind` is one of `function`, `draft`,
  `schema`, `file`; a missing or wrong kind searches in that order.
- `workspace.clearFocus {}` clears it. Both tools are core tools, registered in both modes, and
  allowed by both the plan policy and the full/limited access policies.
- A successful call emits `FocusChanged { targetKind, id, name, file?, scopeId }`. `targetKind` is
  used because the event envelope's internal tag already owns `kind`; the rest of the metadata is
  unchanged. The UI applies the selection immediately, narrows to the target and shows
  `<name> Â· selected` in the composer until another focus event or an explicit clear.

### Approval previews

- `PermissionAsked.preview` is human-readable and exact: a shell line starts with `$ ` and quotes
  the command verbatim; a write shows the path and the first lines prefixed `+ `; a patch shows the
  path, `- find` and `+ replace`; every other tool shows its name and pretty-printed arguments.
  `resources` carries the command or path as chips. The UI renders both above the reply buttons.
- `Full Access` is audited in tests across reads, writes, patches, blueprint upserts/edges/deletes,
  codegen, invoke, focus, `ui.*` and standard shells; only destructive shell segments
  (`destructive_shell`) and the plan-mode isolation rules remain as denies.

### Replies

- `AssistantRequest` gains `replyToSeq` and `replySnippet`. The server stores the reference on the
  user row, quotes the referenced archived message (`The user is replying to #mN...`) into the
  hidden prompt tail, and never renders that quote as user typed text.
- The UI shows `â†³ Replying to #mN Â· excerpt` on the user bubble and survives reload through the
  archive route. Every message bubble also exposes `Copy` and `Reply`; the composer shows the reply
  bar with a cancel control.

### Thread behaviour

- The thread starts at the bottom on open, project switch and hydration, and follows streaming
  updates only while the user is within 56 px of the bottom; an explicit send restores following,
  and scrolling up keeps the position. The scroll container keeps 64 px of bottom padding.
- The Execution Scope is a flat sequence of work groups, not a card: every group has its own
  `Used N <categories>` line with a collapse chevron, rows sit directly on the thread background,
  and file/shell/output drawers are subtle indented blocks. The task list, `#sN` and the status
  footer are turn-level; there is no aggregate header wrapping all groups. While the first event has
  not arrived, the thread shows an animated `Thinkingâ€¦` indicator.
- `InterimMessage { step, content }` carries prose the model emits before continuing with tools.
  The UI renders it as an assistant message between groups and opens a new `Used N ...` group for
  the following steps, so one turn can surface information and continue working instead of sealing
  everything into one box.

## 37. Cross-scope symbol breadcrumbs (2026-12-13, Stage 1)

Store schema version is **13**: `symbol_breadcrumbs` stores one pointer per row
(`definition`, `export`, `caller`, `indirect`, `test`) with indexes on
`symbol_name`, `def_file` and `caller_file`. The migration is additive.

- `fnscope-core::link_breadcrumbs` runs after every scan/refresh/generation over
  all registered roots. It indexes Rust `pub` and `pub use`, TS/JS `export` and
  `export { ... } from`, Python `__all__`, call sites outside the definition,
  registry/test references, and untrusted boundaries (`http`, `mcp`, `cli`,
  `parser`). Names defined more than four times are treated as ambiguous and are
  not caller targets; per-symbol caps keep the row count bounded.
- `workspace.read_file { path }` now resolves the active root first and then any
  registered project root. Paths stay canonicalized and contained; the result
  carries the owning `root`.
- `workspace.traceSymbol { symbol, file? }` is a core, read-only tool. It returns
  `definitions`, `exports`, external `callers` (with `callerScopeId`,
  `callerRoot`, `file:line`, preview and boundary flags), `indirect` and `test`
  counts, and an `untrusted` flag.
- `GET /api/scopes/{id}/breadcrumbs?symbol=&file=` returns the same aggregate for
  the UI; `GET /api/scopes/{id}/file?path=&line=&root=` reads a source peek from
  any registered root.
- The function header badge reads `0 local ï¿½ N external (exported)` or
  `0 direct ï¿½ N indirect refs`; the popover lists every trace and opens the exact
  file:line. The focused context injects up to eight compact breadcrumb lines,
  and the system prompt tells the agent to trace the highest-risk caller with
  `workspace.traceSymbol` plus `workspace.read_file` before judging loopholes,
  exploitability or dead code.

## 38. Embodied app control (2026-12-13, Stage 2)

### Screen snapshot

- `AssistantRequest` gains optional `screenSnapshot`: `view` (canonical `story`, `map`, `split`,
  `raw`, `node`), `inspectorOpen`, `hasBlueprint`, `scope` (`level`, `kind`, `id`, `name`, `file`),
  `selection` (`nodeIds`, `edgeIds`), `panels` (`assistant`, `terminal`, `inspector`, `diff`,
  `breadcrumbs`), `invokeMode` (`simulate`/`live`), optional `highlight`, and an optional visible
  `error`. Blueprint is an inspector state, never a `view` value.
- The server appends the compact JSON snapshot to the dynamic context for every step; it is
  prompt-only and never archived.

### UI commands

- `UiCommand { commandId, action, params }` is persisted and broadcast over the existing SSE feed.
- `POST /api/scopes/{id}/assistant/ui-ack/{command_id}` resolves the pending command with the
  refreshed snapshot. The tool waits up to six seconds; a timeout is an `ok:false` observation with
  `timedOut:true`, never a hung turn.
- Six core tools, advertised in Plan and Build and allowed by the plan policy and both access
  levels: `app.navigate`, `app.focus`, `app.openPanel`, `app.highlight`, `app.selectNode` and
  `app.setInvokeMode`. Their observation carries the acknowledged snapshot.
- The UI applies each command before acknowledging: views are the canonical `ViewId` set
  (`story`, `map`, `split`, `raw`, `node`; `graph`/`blueprint` alias `map`, `code` aliases `story`,
  `diff` aliases `split`, `terminal` opens the dock), focus by function,
  class, file, module or project, panel visibility, node/edge highlights on the canvas and the
  selected node. The acknowledgement is built after the state commit, so its `snapshot.view` is the
  view the user now sees.
- `app.setInvokeMode` sets a per-run override. `InvokeRequest.live` (`true`/`false`) forces a live
  runner or simulation; when true and the scope is configured for simulation, the server picks a
  runner from the target file extension (Node/Python/Go/Rust) and falls back honestly.

## 39. Five-level scope boundaries (2026-12-13, Stage 3)

### Core

- `fnscope_core::ScopeLevel` is `function`, `class`, `file`, `module`, `project`.
- `resolve_boundary(graph, level, target)` resolves a name, symbol id or path and returns a
  `ScopeBoundary`: the internal function ids, internal call edges, inbound/outbound
  `BoundaryEdge` rows and the same rows grouped by external module.
- `boundary_prompt(boundary)` renders the compact prompt block: full internal symbol list and
  module-grouped inbound/outbound lines. It never dumps the whole repository.

### Server

- `workspace.setFocus` accepts `kind` `function`|`class`|`file`|`module`|`project` (plus draft and
  schema) and returns `kind`, `id`, `name`, `file`/`path`, `level`, `internalNodes`,
  `internalEdges`, `inboundPins` and `outboundPins`.
- Every ask whose `screenSnapshot.scope.level` is not `project` appends the matching
  `boundary_prompt` to the dynamic context before the snapshot JSON. An unknown or stale target is
  ignored; the snapshot is untrusted and only shapes prompt wording.
- `app.focus` accepts the same five `kind` values and resolves them in the browser graph.

### ScreenSnapshot

- `scope` gains `path`, `internalNodes`, `inboundPins` and `outboundPins`; `panels.breadcrumbs`
  is true while the scope bar is mounted.

### UI

- The workspace header renders a clickable `Project > module > file > class > function` trail and
  one-step Zoom Out / Zoom In controls. Every breadcrumb segment and zoom button changes the
  active boundary and clears any function selection that falls outside it.
- Narrow boundaries render internal functions and internal edges on the Node canvas; external
  callers/callees collapse into `? N external callers` / `? M external callees` pins. A pin opens a
  compact popover grouped by external module with `caller ? target @ file:line`, source peek and a
  Focus jump back into the external function.

## 40. Pre-seal impact checks and stateful live runs (2026-12-13, Stage 4)

### Pre-seal impact check

- After every successful `workspace.write_file`, `workspace.patch_file` or writing
  `workspace.generateCode`, the server runs the stack check for the project:
  `cargo check --quiet --all-targets`, `npx tsc --noEmit`, `go vet ./...`, Python
  `pytest -q`/`py_compile`, or `node --check`.
- `CommandDiagnostics` reads `symbol_breadcrumbs` for the changed file and records every external
  caller and mapped test file in `DiagnosticsReport.checked`; that list is emitted on the
  `Diagnostics` event.
- A failed report sets a controller gate: a final model reply cannot seal `#sN` while the gate is
  red. The controller feeds the compiler/test lines back into the transcript, gives the model two
  repair turns, and seals `stuck` (not clean) if the errors remain.

### Live TypeScript execution

- `runner::node::resolve_node` probes `FNSCOPE_NODE`, `node`, `nodejs` and, under WSL,
  the Windows Node install exposed through interop, choosing the first Node 22+ binary. The node
  runner always passes `--experimental-strip-types`.
- `workspace.invokeFn` runs one TypeScript function live when Node 22+ is available. If
  `tsconfig.json` and a local `tsc` exist, it runs `npx --no-install tsc --noEmit` first and returns
  the real file:line errors instead of executing. Only a Node without type-stripping support falls
  back to `simulated: true`.

### Stateful class / controller calls

- `InvokeRequest.calls` is an optional array of `InvokeCall { method, args }`.
- `workspace.invokeFn` accepts `className`, `receiverArgs`, `live` and `calls`. The Node harness
  constructs the class once, runs each method in order against the same receiver, and returns
  `{ steps: [{ method, ok, data, error }], finalState }`.
- Multi-step sequences are supported for TypeScript/JavaScript classes; other runtimes reject them
  with an explicit reason. `live:false` simulates each step, and a missing runtime returns a
  labelled simulation.

## 36. Unified tool contract and backend dispatcher (2026-12-14, Wave 1)

`fnscope-agent::tool` is the single registry and execution contract for backend tools:

- `ToolOrigin { Backend, Frontend }`; `ToolSpec` remains the one advertised schema.
- `ToolObservation { callId, tool, ok, summary, data, content, metadata, source, durationMs,
  error, simulated }` is returned for every dispatched call. `error` is a structured
  `ToolError { kind, message }`; Wave 1 kinds are `not_found`, `validation`, `not_executable`,
  `permission` and `execution`.
- `ToolHandler` has `spec()` and `execute(&ToolCall) -> ToolResult`; existing `Tool` adapters are
  wrapped by `LegacyHandler`. `ToolRegistry` holds exactly one spec per name plus an optional
  handler and visibility flag.
- `ToolDispatcher::dispatch` performs the only backend lifecycle: schema validation, permission
  check/ask, one handler call, normalization and one observation. It never returns a deferred
  result.
- `validate_arguments` is recursive: nested `properties`, `items`, `$ref`, `required`, `enum`,
  `const`, `allOf`/`anyOf`/`oneOf`, `additionalProperties` and `minItems` are checked. The typed
  `blueprint.upsertSchema`, `blueprint.upsertDraft` and `todo_write` schemas are generated with
  `schemars` and flattened; relation items therefore require `kind` and `targetSchemaId`.
- `tools.discover` and `todo_write` are registered handlers. Discovery reads only registry specs;
  the controller updates its visibility list from the observation and never executes a second
  catalog. The controller emits exactly one `Observation` or `ActionFailed` row per dispatched
  call, including validation and permission failures.

Wave 2 (Â§37) moves `ui.*`, `ui.captureViewport`, `workspace.applyFix`, terminal panel verbs and
the frontend `actions[]` path onto `UiBridgeTransport` inside the turn.

## 37. Unified tool bridge and loop sealing (2026-12-14, Wave 2)

`crates/fnscope-server/src/agent/ui_bridge.rs` owns the asynchronous `UiBridgeTransport`:

```rust
pub const ACK_TIMEOUT: Duration = Duration::from_secs(6);

#[async_trait]
pub trait UiBridgeTransport: Send + Sync {
    async fn execute(
        &self,
        command: UiCommand,
        timeout: Duration,
    ) -> Result<UiCommandResult, BridgeError>;
}
```

- `SseUiBridge` persists a `UiCommand { commandId, action, params }`, publishes it on the existing
  scope SSE stream, and waits up to 6 s for `POST /api/scopes/{id}/assistant/ui-ack/{command_id}`.
  A missing acknowledgement returns a typed timeout (`bridge_timeout`); transport failures return
  `bridge_error`.
- `app.*` (6), `ui.*` (8), `workspace.applyFix` and `terminal.send/read/open` are registered with
  catalog specs and execute as frontend-origin `ToolHandler`s through the same `ToolDispatcher`.
  The browser applies the command, awaits async handlers, flushes React state and acknowledges with
  its refreshed `ScreenSnapshot`; every call yields exactly one `Observation` row.
- `ui.switchView` normalizes `blueprint` to the Node swimlane canvas (`node`) and `graph` to `map`
  before validation/execution. All `ui.*` tools are core (callable without discovery).
- The deferred `ControllerOutcome.actions` queue is gone. `AgentTurnResult` and the agent response
  carry no new deferred actions, `actions_json` is left unset for new turns, and the UI no longer
  runs post-seal chips (archived chips may still render read-only for historical turns).
- `GET /api/tools` returns one server-driven manifest from the catalog: each entry carries
  `name`, `description`, `schema` (the same JSON Schema the model receives, also mirrored as
  `parameters`), `origin` (`backend` or `frontend`) and `permission` (`allow`/`ask`/`deny` from the
  build policy). The UI fetches it at startup and replaces the chip validator's argument rules so
  `workspace.applyFix` uses `{ patch }` and `blueprint.wireEdge` uses `fnId`.
- `todo_write` keeps the turn honest without blocking forever: a text-only final reply with open
  tasks is nudged at most twice, then seals `final` with the exact model text. The unfinished-answer
  rewrite and the deferred-batch nudge remain removed.
- A final reply containing raw `instrument:` tool-call text is never accepted as a final answer:
  the controller retries at most twice with a corrective system message and otherwise seals
  `error` without persisting the raw trace. History selection also drops raw-trace assistant rows.
- `ScopeSealed.reason` is one of `final`, `cancelled`, `step_limit`, `error` or
  `permission_denied`; the store validates the same set. A cancellation keeps no invented final
  text and emits no `FinalReply`, but preserves whatever partial assistant prose already arrived
  on the interrupted message; a final reply is emitted byte-for-byte.
- The repeat guard injects a synthetic `Observation { ok: false }` from the third identical call
  (and on alternating calls). It never seals; only the configured `max_steps` can terminate a turn
  that keeps repeating (`step_limit`).

## 41. Unified blueprint architecture (2026-12-14, Wave 3)

Wave 3 extends Â§18, Â§19, Â§21, Â§24 and Â§40. No public type was renamed; changes are additive and
backward-compatible with older payloads.

### Snapshot v2 and typed server validation

`ScreenSnapshot` in the assistant request is now a closed, typed contract in
`crates/fnscope-server/src/assistant.rs` (`#[serde(deny_unknown_fields)]` on every block):

```rust
pub struct ScreenSnapshot {
    pub view: ScreenView,              // story | map | split | raw | node
    pub theme: ScreenTheme,            // paper | graphite
    pub inspector_open: bool,
    pub has_blueprint: bool,
    pub scope: ScreenSnapshotScope,    // level + optional kind/id/name/file/path/pins
    pub selection: ScreenSnapshotSelection,
    pub draft_selected_ids: Vec<String>,
    pub schema_selected_ids: Vec<String>,
    pub panels: ScreenSnapshotPanels,  // assistant/terminal/inspector/diff/breadcrumbs
    pub terminal: ScreenSnapshotTerminal, // open, tab (cards|pty), sessionId
    pub invoke_mode: ScreenInvokeMode, // simulate | live
    pub highlight: Option<ScreenSnapshotHighlight>,
    pub error: Option<String>,
}

pub struct ScreenSnapshotSelection {
    pub node_ids: Vec<String>,
    pub edge_ids: Vec<String>,
    pub draft_selected_ids: Vec<String>,
    pub schema_selected_ids: Vec<String>,
}

pub struct ScreenSnapshotPanel { pub open: bool, pub mode: ScreenPanelMode } // docked|floating|window
```

The browser `buildScreenSnapshot` emits the same shape: `selection.edgeIds`,
`draftSelectedIds`/`schemaSelectedIds` both top-level and inside `selection`, `theme`,
`terminal { open, tab, sessionId }` and `panels.* { open, mode }`. A body whose snapshot has an
unknown field, missing required block, wrong enum or wrong array shape is rejected at transport
deserialization (`422`) before any assistant handler runs. Roundtrip and invalid-shape tests live in
`assistant.rs::tests::screen_snapshot_round_trips_and_rejects_invalid_shapes`; the HTTP rejection is
covered by `assistant_rejects_a_malformed_screen_snapshot`.

### Blueprint read parity and typed invoke

The server catalog and assistant allowlist now include read-after-write tools that are core
(callable without discovery):

- `blueprint.listDrafts {}` -> `{ drafts: DraftFnRecord[] }`.
- `blueprint.getDraft { fnId? | draftId? }` -> `{ fnId, draft }`; unknown id fails.
- `blueprint.getSchema { schemaId }` -> `{ schemaId, schema }`; unknown id fails.

Schema relations persist a local field binding in `schema_relations.source_field` (store schema
**14**). Canonical JSON is `sourceField`; input also accepts the legacy alias `field`.

`workspace.invokeFn` uses a typed schema in `fnscope-agent::tool.rs` (`invoke_fn_spec()`):
`fnId` is required; `args` and `receiverArgs` are JSON objects; `className`, `live` are optional;
`calls` is an array of `{ method, args? }` objects. Malformed nested arguments are rejected during
validation with a repair observation instead of reaching the handler.

### D-34: draft-to-draft edges

`FnSchemaEdge` now carries canonical `target_kind` (`"schema"` | `"draft"`, default `"schema"`)
and `target_id`. Serialization emits `targetKind` + `targetId` plus the matching legacy alias
(`targetSchemaId` for schema targets, `targetDraftId` for draft targets). Deserialization accepts
any of:

- legacy `{ "targetSchemaId": "<schema>" }` (kind defaults to `schema`),
- `{ "targetDraftId": "<draft>" }` (kind defaults to `draft` when no schema alias is given),
- canonical `{ "targetKind": "schema" | "draft", "targetId": "<id>" }`.

Store schema 14 adds `fn_schema_edges.target_kind` and `target_id`, backfills existing rows from
`target_schema_id` as schema targets, and keeps the legacy column mirrored for older schemas.
Both the store and HTTP draft routes validate targets against existing schemas **and** drafts, and
reject an unknown peer with a 400. `blueprint.wireEdge`/`blueprint.upsertEdge` accept
`targetSchemaId`, `targetDraftId`, or `targetKind`+`targetId`; the catalog requires one of the three
forms via `anyOf`. `blueprint.check` resolves `calls` to peer drafts, so a wired peer draft no
longer raises `unknown_edge_target` or `draft_not_wired`; `duplicate_edge` keys include the target
kind and id.

The Node canvas, Story and 1-Hop views resolve explicit draft targets first, draw draftâ†’draft wires
from the source right port to the target left port, accept drops onto `[data-draft-id]` cards, and
show/edit peer-draft edges in the edge dialog, hover card and draft inspector. Legacy payloads with
only `targetSchemaId` keep resolving a matching draft id before schemas.

### Vision and terminal bridge observations

`POST /api/scopes/{id}/assistant/ui-ack/{command_id}` accepts:

```json
{
  "ok": true,
  "snapshot": { "...": "ScreenSnapshot" },
  "image": { "mime": "image/jpeg", "data": "<base64>" },
  "data": { "...": "terminal or frontend result" },
  "error": "optional failure text"
}
```

`image` is optional and validated (`image/jpeg`, `image/png` or `image/webp`, non-empty base64
within the assistant image budget). The legacy snapshot-only acknowledgement is still accepted.
`UiAck`, `UiImage` and `UiCommandResult` in `ui_bridge.rs` carry the typed payload to `UiTool`:

- `ui.captureViewport` returns `{ ok: true, snapshot, image: { mime: "image/jpeg", data } }` and the
  browser also retains a `data:image/jpeg;base64,...` URL for the ordinary vision attachment path.
- `UiTool` maps `image` to `ToolResult.content = [ToolContent::Image { mime, data }]`; it is not
  duplicated as base64 inside observation `data` or the transcript text.
- `ToolObservation.content` flows into `TranscriptMessage.attachments`; `FenceModel` converts the
  newest tool image attachments to provider data URLs and passes them to the backend's
  `*_with_images` methods on the next model step only (already-delivered observations are not
  re-sent). `OpenAiAssistant::build_messages_with_images` attaches images to the final `user`
  message content array; `role: "tool"` messages stay plain strings.
- `terminal.open`, `terminal.send` and `terminal.read` return the real `TerminalVerbResult`
  (`status`, `sessionId`, optional `exitCode`/`digest`, and `tail` from the session output) in the
  ack `data`; `UiTool` merges it into observation data and transcript text. Without an explicit
  `sessionId`, `terminal.send`/`terminal.read` fall back to the active `getUiState().terminalSessionId`.

### Module-aware code generation

`workspace.generateCode` honors a path-like `draft.module` as the project-relative module file:

- `src/validation/hotelValidation.ts` writes `src/validation/hotelValidation.ts` (an extension is
  appended when omitted). Path safety still goes through `safe_join`.
- Multiple drafts sharing one module path (or one simple module name) are rendered into **one**
  module file with every export in order; `GeneratedLink.file` points every draft/fn id at that
  shared file and no export is clobbered or renamed with a draft suffix.
- A single draft with a simple module name keeps the legacy per-draft path (`src/<module>/<fn>.ts`,
  `app/<module>/<fn>.py`, `src/generated/<module>/<fn>.rs`, `internal/<module>/<fn>.go`, or
  `<module>/<fn>.<ext>`).

Covered by `draft_module_paths_consolidate_exports_without_clobbering` and
`shared_simple_module_fans_into_one_file` in `fnscope-core/src/codegen.rs`.

## 42. Unified tool architecture sign-off (2026-12-14, Wave 4)

Wave 4 completes the four-wave unified tool architecture. It adds pluggable transports, deletes
the legacy fenced action system and divergent UI catalog, and locks the final invariants.

### 42.1 Transport adapters

`crates/fnscope-server/src/agent/ui_bridge.rs` owns one `UiBridgeTransport` and three
hot-swappable adapters:

- `SseUiBridge` (browser/CLI serving): persists `AgentEvent::UiCommand`, publishes on the existing
  scope SSE stream, and awaits `POST /api/scopes/{id}/assistant/ui-ack/{command_id}` with
  `ACK_TIMEOUT = 6 s`.
- `MockBridge`: deterministic in-process scripted responses for headless contract tests. Each
  scripted `MockResponse` is `WorkspaceSnapshot(Value)`, `ImagePayload { snapshot, image }`,
  `DataPayload { snapshot, data }`, `BridgeTimeout` or `BridgeError(String)`; helpers
  `snapshot/image/data/timeout/error` build them. `calls()`, `commands()` and `called_actions()`
  expose the call history for assertions.
- `TauriIpcBridge`: implements `UiBridgeTransport` over a `TauriIpcRuntime` event adapter
  (`emit(event, payload)` / `listen(event, handler)`) without depending on HTTP or SSE. It emits
  `fnscope-ui-command` with `{ commandId, action, params }` and subscribes to `fnscope-ui-ack`
  with `{ commandId, ok, snapshot?, image?, data?, error? }`; a missing ack times out cleanly and an
  emit failure returns `BridgeError::Transport`.

The desktop shell implements `TauriIpcRuntime` with `tauri::AppHandle` (`emit` / `listen_any`) and
installs `TauriIpcBridge` in Tauri `setup` through `WorkspaceServer::set_ui_bridge` (backed by
`AppState.ui_bridge`). `run_turn_with_ui(turn, Option<Arc<dyn UiBridgeTransport>>)` accepts the
same runtime composition for parent and child scopes; `None` keeps `SseUiBridge`. No handler,
`ToolDispatcher` or controller loop branch knows which transport is active. The frontend
`UiBridgeClient` (`ui/src/lib/uiBridge.ts`) subscribes to `fnscope-ui-command` via Tauri IPC event
plugin when desktop, emits `fnscope-ui-ack`, and falls back to the existing HTTP `ui-ack` route in
browser tabs.

### 42.2 Removed legacy fenced actions and divergent catalog

Removed in `crates/fnscope-server/src/assistant.rs`:

- `AssistantActionEnvelope`, `ACTION_ALLOWLIST`, `ACTION_BLOCK_OPEN`, `parse_action_block`,
  `parse_actions_json`, `action_is_allowed`, `action_is_destructive`, `parse_session_recalls` and
  `recall_query`.
- The active `AssistantResponse.actions` field and `actions_json` writing for new turns.
- The model prompt's fenced `fnscope-actions` instructions and `session.recall` fence contract.

`FenceModel::interpret` now treats `BackendReply::Text` as a plain final answer; only native
`BackendReply::ToolCalls` reach the controller. `OpenAiAssistant` calls and fenced prose are never
parsed into tool calls. Historical `assistant_messages.actions_json` rows remain readable through
`AssistantMessageView.actions` and the `agent/store.rs` projection, but no active path can emit or
execute an action from them.

Removed in `ui/src/actions/*`: the hand-written `ACTION_CATALOG`, argument validators
(`validateEnvelope`, `applyToolManifest`), destructive/preview/summary helpers, `ActionBus`,
`ActionBusProvider` and provider hooks. `ui/src/lib/contextHeader.ts` keeps the compact surface
header; `ui/src/assistant/actions.ts` keeps only read-only normalization of archived actions
(`normalizeHistoricalAction`, `hydrateActionChips`), terminal-result readers, `terminalShowState`,
`contextNote` and `spokenSummary`. Archived chips are rendered display-only and can never run.
`GET /api/tools` remains the single typed `ToolSpec` manifest for backend and frontend tools
(`fetchToolManifest` in `ui/src/api.ts`).

### 42.3 Core invariants (locked)

1. **One observation per tool call.** Every model tool-call yields exactly one `ToolObservation`
   and one transcript tool-result, including validation, permission, transport and duplicate
   failures.
2. **One dispatcher lifecycle.** Only `ToolDispatcher` validates, authorizes, times out, truncates
   and records calls; handlers never emit their own observations.
3. **One typed spec source.** Backend and frontend tools share one `ToolSpec` catalog, exposed as
   `GET /api/tools` and used by discovery, validation, permission and the prompt.
4. **No frontend post-turn queue.** The frontend never owns or executes a post-seal action queue;
   it answers `UiBridgeTransport` requests inside the turn or the call fails cleanly.
5. **Honest sealing.** `ScopeSealed` records `final | cancelled | step_limit | error |
   permission_denied` and never rewrites the assistant's final prose.
6. **SQLite is canonical.** The canvas is a projection of SQLite/graph state refreshed by
   invalidation events; UI state is not a second source of truth.
7. **Hot-swappable transports.** `MockBridge`, `SseUiBridge` and `TauriIpcBridge` implement the same
   `UiBridgeTransport` and swap at runtime composition without touching handlers or the agent loop.

### 42.4 Verification evidence

- `MockBridge` scripts and call-history tests: `mock_bridge_scripts_snapshots_images_data_timeouts_errors_and_history`.
- `TauriIpcBridge` event/ack/timeout/transport tests:
  `tauri_ipc_bridge_emits_command_events_and_resolves_native_acks`,
  `tauri_ipc_bridge_times_out_and_reports_transport_errors`.
- Headless mixed loop:
  `mock_bridge_headless_turn_mixes_backend_and_frontend_tools_and_seals_final` (discovery,
  `blueprint.upsertSchema`, `blueprint.upsertDraft`, `blueprint.wireEdge`, `ui.switchView`,
  `ui.selectBlock`, `ui.captureViewport`, `terminal.send`, `terminal.read`, exact final prose,
  ten observations, captured image delivered on the next model step).
- Runtime composition: `workspace_server_accepts_a_runtime_ui_bridge`.
- UI: `UiBridgeClient` desktop event/ack and browser HTTP tests, historical read-only chip tests;
  no local action catalog or validators remain (`npm --prefix ui test`, `UI_CHECK_OK`).
- `cargo test --workspace`, `cargo fmt --all -- --check`, `CULTURE_OK`, and
  `bash scripts/check-surfaces.sh` (`SURFACES_OK`) are the merge/sign-off gates.

## 43. Live-only thought deltas and readable session export (2026-12-16, additive)

`AgentEvent::ThoughtDelta` remains a live SSE event for word-by-word UI rendering, but it is
**not persisted** in `agent_events`. `EventSink::emit_live` defaults to `emit` for in-memory test
sinks; `StoreSink::emit_live` broadcasts `ThoughtDelta` through `agent::stream::publish_transient`
and writes no SQLite row. Only the single completed `ThoughtCompleted` event (with `fullText`) is
persisted and later exported.

The browser export drops `ThoughtDelta` rows defensively for older archives. Markdown thinking
headings use `#### Step <n> (<durationMs>ms)` without dumping the short summary or final reply into
the heading; the full completed thought is rendered in the step body. Tool `output` blocks are
pretty-printed JSON fences (like `args JSON`) while oversized outputs remain spill-file metadata
with `spillPath`.

## 44. Universal Flow Runner (`flow.run`) (2026-12-16, additive)

`flow.run` is a core tool implemented in `fnscope-agent/src/flow.rs` and dispatched by the
controller through the normal validation/permission path. Its typed arguments are:

```json
{
  "steps": [{
    "id": "create",
    "name": "Create record",
    "tool": "workspace.invokeFn",
    "fnId": "create_record",
    "args": { "name": "{{customer}}" },
    "extract": { "recordId": "output.id", "status": "output.status" },
    "branches": [{ "when": "output.status == 'pending'", "goto": "approve" }],
    "next": "audit",
    "onFailure": "fallback"
  }],
  "scratchpad": { "customer": "Ada" },
  "maxExecutions": 64
}
```

- A step sets `tool` (any registered executable tool) or `fnId` (shorthand for
  `workspace.invokeFn` with `args` as function arguments).
- A shared in-memory scratchpad starts from `scratchpad`; `extract` stores dot/bracket paths into
  the step envelope (`output.id`, `output.items[0].id`, `ok`, `summary`, `error.kind`, `metadata`)
  and rolls back partial updates on a missing path.
- String leaves in `args` resolve `{{variable}}` / `{{variable.path}}` placeholders; a string that
  is exactly one placeholder preserves the referenced JSON type, embedded placeholders stringify.
- `branches` evaluate in order after each step; conditions support `==`, `!=`, `>`, `>=`, `<`,
  `<=` and `contains` over `ok`, `summary`, `output`, `error`, `scratchpad` or an output-relative
  path. `goto`/`next`/`onFailure` accept a step id, `end` (finish) or `halt` (stop early). An
  unhandled failed step halts the flow with `status: "failed"`.

- `maxExecutions` bounds branch loops (default 64, max 200). The outer result carries a readable
  `steps[]` trace with each step's `resolvedInputs`, `extracted`, `output`, `error`, `branch`, and
  `durationMs`, plus the final `scratchpad` and `finalOutput`; nested step calls go through
  `ToolDispatcher` with the same scope spill folder and permission gate. A flow that runs a
  mutating nested tool emits `WorkspaceInvalidated`.

## 45. Model picker, OpenCode-native catalog and `modelSource` (2026-12-18, additive)

Additive to `GET /api/agent/catalog`:

- `models[]` entries add `provider` (provider group label), `source` (`"opencode"` or
  `"provider"`), and `free` (true when the engine reports zero input and output cost).
  Existing `id`, `label`, `vision`, `thinking` are unchanged; variant order is canonical
  (`none, minimal, low, medium, high, xhigh, max`, then alphabetical).
- OpenCode models come from `<opencode> models --verbose` (cached 60 s, 8 s timeout) and are
  listed before deduped provider `/models` entries.
- `current` adds `source` (`"provider"` or `"opencode"`).

`ai.json`, `AiSettingsView` and `AiSettingsUpdate` add `modelSource`: `""`/`"provider"` uses the
configured OpenAI-compatible endpoint, `"opencode"` means the saved `model` is an OpenCode-native
`provider/model` id. Omitted `modelSource` on update preserves the saved value; unknown values are
rejected with HTTP 400. Legacy files without the field load as `""`.

When the active OpenCode provider has `model_source == "opencode"` and the model contains `/`,
the generated sidecar config omits the `fnscope` provider/model override and the prompt body sends
`model: { providerID, modelID }` with `variant` from `thinking`. The `FNSCOPE_OPENCODE_MODEL`
environment override still wins.

## 46. Goal, detachable Skill and per-patch Plan (2026-12-18, additive)

Store schema 20 adds project-scoped tables with foreign keys to `projects(id)`:
`goals`, `goal_revisions`, `skills`, `plans`, `plan_patches` and `project_goal_state`.
Existing v18 databases migrate by creating the missing tables; v19 databases also rename the
old `concepts` rows into `skills` and rename `plans.concept_id` / `project_goal_state.active_concept_id`
to `skill_id` / `active_skill_id`; both stamp `schema_version = 20`.

Every custom project skill is canonical at `.agents/skills/<slug>/SKILL.md` (YAML frontmatter
`name` + `description`, then a heading and the skill instructions) so OpenCode and other coding
agents discover project skills automatically; SQLite stores a derived cache/index. `<slug>` is
the lowercased user-visible name for custom skills (`teach` -> `teach`, `Domain first` ->
`domain-first`); custom names are unique case-insensitively per project and folder slugs are
unique. Reads (`list_skills`, `get_skill`) reconcile disk first: edits on disk update the cache
fields without rewriting the file, new folders are adopted, and folders deleted on disk are
pruned from SQLite (resetting the active skill pointer to `builtin-default`, never recreating
the folder). UI/assistant `create_skill`, `update_skill` and `delete_skill` write/remove the
canonical file/folder before updating the SQLite cache; renaming a skill moves its folder and
removes the old one. Code-owned builtin skills (`builtin-default`, `fnscope-cli`, `fnscope-mcp`,
`fnscope-code` and the bundled strategy skills) remain read-only and resolve in memory:
`list_skills` / `get_skill` never create or modify `.agents/skills`. Explicit
`Store::materialize_skill(root, skill_id)` writes only the selected skill, and
`Store::cleanup_materialized_builtin_skills(root)` removes only fnscope-owned builtin files
whose `.fnscope-owner` digest matches while preserving user-edited/unowned files.

The active approved goal is canonical at `.agents/goals/GOAL.md` (heading title, Markdown intent
with a duplicate leading title heading stripped, then `## Constraints` bullets when present).
Reads (`list_goals`, `get_goal`, `goal_state`, `goal_context`) reconcile disk first: disk edits
to the active goal update its cache row and append an approved user revision, a missing file
removes the active goal cache and clears `active_goal_id` without recreating the file, and a
present goal file is adopted as the active goal. UI/assistant `create_goal`, `update_goal`,
`approve_goal_edit`, `delete_goal` and `set_goal_state` write or remove `GOAL.md` before
updating SQLite; `delete_goal` promotes/writes the latest remaining goal file or removes the
file when none remains. Goal proposals and rejections never change the file. Active goal id,
revisions and active skill id remain explicit SQLite metadata. Agents read the file when needed
and never edit it directly.

Model types (`fnscope-model`) and constants:

- `DEFAULT_SKILL_ID = "builtin-default"`; `default_skill() -> SkillRecord` is the
  code-owned planning skill that always exists and is immutable to users, with a workflow for
  schema-by-schema, function-by-function, draft-by-draft planning, saving patches with
  `plan.upsert`, then gradual code generation.
- Built-in mode cookbooks are also read-only `SkillRecord`s with `builtin: true`:
  `CLI_SKILL_ID = "fnscope-cli"`, `MCP_SKILL_ID = "fnscope-mcp"` and
  `CODE_SKILL_ID = "fnscope-code"`, returned by `tool_mode_skills()` and `builtin_skills()`.
  `builtin_skill_in_mode(id, mode)` always surfaces the default planner, surfaces
  `fnscope-cli` in `cli|both`, `fnscope-mcp` in `mcp|both` and `fnscope-code` only in `code`;
  `skill.list` applies that filter in the agent tool and `fnscope skill list`. The agent tool
  `skill.get` serves any built-in by `skillId` (or the active/default skill when omitted) with
  `{ skill, truncated }`, where `truncated` is true only when the serialized skill exceeds
  the 24,000-char inline observation budget; `fnscope-code` is 4,463 chars and stays whole.
- `GOAL_FILE_PATH = ".agents/goals/GOAL.md"`; `skill_slug(&str) -> String` maps a stable id to
  its legacy folder name; `skill_folder_slug(&SkillRecord) -> String` maps a skill to its managed
  folder/frontmatter name (`builtin-default` for the builtin skill, the lowercased name for
  custom skills).
- `GoalRecord { id, title, intent, constraints: Vec<String>, revision, created_at, updated_at }`.
- `GoalRevision { id, goal_id, revision, title, intent, constraints, status, author, note, created_at }`
  where `status` is `approved | proposed | rejected` and `author` is `user | agent`.
- `SkillRecord { id, name, description, instructions, builtin, created_at, updated_at }`.
- `GoalState { active_goal_id: Option<String>, active_skill_id }`.
- `PlanPatch { id, title, summary, status, schema_ids, draft_ids, depends_on }` with status
  `planned | in_progress | done`.
- `PlanRecord { id, goal_id, goal_revision, skill_id, title, summary, patches, created_at, updated_at }`.
- `GoalContext { state, goal, skill, plan, proposals, goals, skills }`.
- `parse_goal_text(&str) -> (String, String, Vec<String>)` accepts JSON `{title,intent,constraints}`
  or plain text where the first non-empty line is the title and the rest is the intent.

Store API (`fnscope_store::Store`): `list_goals`, `get_goal`, `create_goal`, `update_goal`,
`propose_goal_edit`, `approve_goal_edit`, `reject_goal_edit`, `pending_goal_proposal_changes`,
`goal_revisions`, `delete_goal`,
`list_skills`, `get_skill`, `create_skill`, `update_skill`, `delete_skill`,
`goal_state`, `set_goal_state`, `sync_goal_file`, `adopt_goal_file`, `reconcile_goal_file`,
`adopt_skill_files`, `reconcile_skill_files`,
`goal_context`, `list_plans`, `plans_for_goal`, `get_plan`, `save_plan`, `delete_plan`.
`adopt_goal_file`/`reconcile_goal_file` align disk with the active goal cache; `adopt_skill_files`/
`reconcile_skill_files` import hand-authored `.agents/skills/<slug>/SKILL.md` folders while
skipping builtin/reserved slugs and conflicting names, update disk edits and prune deleted
folders. `update_goal` appends an `approved` revision authored by the caller; `propose_goal_edit`
appends a `proposed` revision authored by `agent` and never changes the live goal; approval
copies that revision onto the goal, rejection leaves the goal unchanged. The builtin skill
cannot be updated or deleted; deleting the active custom skill resets the active skill to
builtin. `sync_goal_file` explicitly writes or removes `.agents/goals/GOAL.md` from the active
goal for compatibility; read paths reconcile instead of overwriting disk.
`save_plan` fills omitted `goal_id`/`skill_id` from active state, validates schema/draft
references against stored blueprint records and `depends_on` against patch ids.

HTTP routes (same scope resolution as schemas; JSON error `{ error }`, 400 invalid, 404 unknown):

- `GET /api/scopes/{id}/goals` -> `{ goals, state }`
- `POST /api/scopes/{id}/goals` body goal fields or `{ text }` -> `{ goal, state }` (activates it)
- `GET /api/scopes/{id}/goals/{goal_id}` -> `{ goal, revisions, plans }`
- `PUT /api/scopes/{id}/goals/{goal_id}` -> updated goal (new approved user revision)
- `DELETE /api/scopes/{id}/goals/{goal_id}` -> `{ ok, deleted }`
- `POST /api/scopes/{id}/goals/{goal_id}/revisions/{revision}/approve` -> updated goal
- `POST /api/scopes/{id}/goals/{goal_id}/revisions/{revision}/reject` -> rejected revision
- `GET /api/scopes/{id}/skills` -> `{ skills, activeSkillId }`
- `POST /api/scopes/{id}/skills` body `{ name, description?, instructions }` -> skill
- `PUT /api/scopes/{id}/skills/{skill_id}` -> updated custom skill
- `DELETE /api/scopes/{id}/skills/{skill_id}` -> `{ ok, deleted }`
- `GET /api/scopes/{id}/plans?goalId=` -> `{ plans }`
- `GET /api/scopes/{id}/plans/{plan_id}` -> plan
- `POST /api/scopes/{id}/plans` body plan -> saved plan
- `DELETE /api/scopes/{id}/plans/{plan_id}` -> `{ ok, deleted }`
- `GET|PUT /api/scopes/{id}/goal-state` body `{ activeGoalId?, activeSkillId? }` -> state

Agent tools (catalog + unified registry for builtin, OpenCode and external engines; read tools
allowed in `plan` mode, mutations denied): `goal.list`, `goal.get`, `goal.proposeEdit`,
`skill.list`, `skill.get`, `plan.list`, `plan.get`, `plan.upsert`, `plan.delete`.
`goal.proposeEdit` is the only agent write to goals and always produces a proposed revision;
`workspace.write_file` and `workspace.patch_file` reject `.agents/goals/GOAL.md` as approval-only.
`GET /api/scopes/{id}/source-control` includes pending proposed goal revisions as artifact rows
with `pendingApproval: true`, and approval records a normal goal artifact change.
`answer_in_scope` appends a compact `Goal workspace (project-scoped):` pointer to the shared turn
context: the `.agents/goals/GOAL.md` path with approved goal title/revision (or a prompt to add
one), active skill name/id and `.agents/skills/<slug>/SKILL.md` path, latest plan id and patch
count, pending proposal count, and the planning rules. Full goal text, skill instructions and
patch lists are not repeated on every turn; agents read the files or call
`goal.get`/`skill.get`/`plan.get` when needed. `runtime_rules` carries the same rules and the
`.agents/goals/GOAL.md` path for every engine.

CLI: `fnscope goal list|import|show|approve|reject`, `fnscope skill list|import`, and
`fnscope plan list` accept `--path` and optional `--db`/`--json`; `--file` on imports accepts JSON
or plain text.

UI: in the filesystem-first workspace, opening `.agents/goals/GOAL.md` in the Inspector shows a
structured Goal inspector with the active title/revision, pending proposed revisions, rendered
Markdown preview and Approve/Reject buttons; approval rewrites the file and Source Control
shows pending and applied goal changes. The goal file remains human-owned and agent file tools
cannot edit it directly. (Earlier Goal workspace notes below describe the pre-filesystem layout;
the Inspector panel now carries revision approval.) The top-bar Goal button appears only while an active stored project is selected; with no
projects it is absent and removing the last project closes the workspace. Every Goal workspace
names its active project and states that goals/skills/plans live inside that project while the
assistant and operator stay global. The Goal tab is a folded list showing each goal's title and
plain description (with a note that the active goal is written to `.agents/goals/GOAL.md`);
clicking a goal opens the shared `MarkdownPreviewModal` (an `AppModal` shell)
with rendered Markdown, constraints, prior revisions/pending proposals and Make active/Edit/
Delete actions. New goal/Edit switches the Goal tab to a title + Markdown editor (Write/Preview)
with constraints; JSON/plain-text import remains under a folded details row. The Skills tab is a
folded list showing only each skill's name and description, with an Add Skill (+) button that
opens an `AppModal` creation form; clicking a skill opens the same shared Markdown preview modal
with its instructions and Use/Delete actions. The Plan by patch tab shows ordered patches 1, 2,
3... with status and schema/draft ids that open the corresponding blocks. Type labels in
function Inputs, Return type, Return fields and draft Story inputs/returns that resolve to a
project schema or draft (case/separator-insensitive, unwrapping arrays, `<...>` wrappers, generics
and unions via `ui/src/lib/typeLinks.ts`) render as buttons calling the existing schema/draft
inspector navigation; non-matching labels stay plain text. The locked five `ViewId` canvas views
are unchanged.

## 47. Shared composer and explicit context targets (Phase 0)

Additive request/model contract (no store schema change):

- `ContextRef { kind, id }` in `fnscope-model` (camelCase JSON `kind`, `id`).
- `AssistantRequest.contextRefs?: ContextRef[]` defaults to empty. Kinds accepted now:
  `project`, `view` (`story|map|split|raw|node`), `schema`, `draft`, `function`, `file`
  (safe relative path only), `goal`, `skill`. `type` and `model` are reserved and return
  HTTP 400 with `type context targets are not available until the Types / Models phase`
  until the schema 21 Types / Models phase.
- `MAX_QUESTION_CHARS = 50_000`. `normalize_question` trims and rejects over-limit text
  with `question is too long ({n} characters; limit 50000)` (HTTP 400); it never clips a
  valid prompt. The UI textarea has no `maxlength`, auto-grows and scrolls, and shows a
  counter from 40,000 characters (`"{n} / 50,000"`).
- `resolve_context_refs(store, root, graph, scope_label, refs) -> Result<String, String>`:
  dedupes `(kind, id)` pairs, rejects more than `MAX_CONTEXT_REFS = 4` unique targets with
  `at most 4 context targets are allowed per prompt`, resolves every target against the
  stored project (unknown/invalid targets are 400 errors), and clips the combined
  `Mentioned context targets:` block to `CONTEXT_REF_BUDGET = 12_000` characters with an
  explicit `[context truncated at 12000 chars...]` marker. `answer_in_scope` appends the
  block after the shared goal context so every engine sees the same targets. **Superseded by
  Â§60 (2026-12-28):** explicit targets now carry complete blocks and the single assembler
  inline budget + spill owns every cut; see also drift D-105.
- UI automatic context: canvas selection (`schema`, `draft`, `function`), else current
  view, else project. Explicit chips take priority; with explicit chips the request uses
  `fnId = ""` plus `contextRefs` so the server builds scope context and resolves the
  mentions. The automatic target is dismissible; `/clear-focus` clears agent focus and
  suppresses it.
- UI slash commands: `/plan`, `/build`, `/goal`, `/skill`, `/clear`, `/clear-focus`.
  `@` picker groups: In this view, Schemas, Drafts, Functions, Files, Goal & skills,
  Messages (`@mN` newest archived turn). Selecting an object inserts `@Label`, attaches a
  chip and focuses it through the App callbacks (schema/draft inspector, function
  selection, view switch, project clear, Goal workspace).
- Persisted geometry in `uiState`: `assistantComposerHeight` and
  `liveOperatorComposerHeight` (0 = automatic grow, else 64..360 px). The floating
  Live Operator is not a detached card: the round checkpoint stays the drag anchor and
  click target, the expanded surface stays attached beside it (choosing the side with
  room, flipping below near the top, width/height clamped to the viewport by
  `hudPanelLayout`), only the reply/progress area scrolls, and the shared composer stays
  pinned at the bottom and resizes vertically from its own top grip. `format` of
  `GET /api/health` is unchanged; `ui_hash` carries the UI source stamp.

## 48. Types / Models layer (Phase 1, schema 21)

Additive store schema 21 keeps types separate from Blueprint schemas:

- `TypeDefinition { id, name, kind, description?, fields: SchemaField[], definition?,
  sourceFile?, origin, createdAt, updatedAt }`; `type_name_key(&str) -> String`
  lowercases ASCII alphanumerics for cross-link name matching (`Guest Profile` ->
  `guestprofile`). `skill_folder_slug(&SkillRecord)` is unchanged from Â§46.
- `Step` gains optional `line`, `endLine`, `codeHash` fields (camelCase JSON; omitted
  when absent), persisted in `steps` columns `line`, `end_line`, `code_hash`. The
  TypeScript body adapter fills 1-based start/end lines and `fnv1a:<hex>` hash of the
  step code; other adapters leave them absent.
- Store table `type_definitions(project_id, id, name, kind, description, fields_json,
  definition, source_file, origin, created_at, updated_at)`, removed with the project.
  `create_type`/`update_type` require a non-empty name unique by `type_name_key`,
  generate ids `type_<hex>`, default kind `model`, trim fields and generate empty
  field ids `field-<n>`.
- HTTP: `GET|POST /api/scopes/{id}/types`, `GET|PUT|DELETE /api/scopes/{id}/types/{type_id}`.
- CLI (read-only parity): `fnscope type list --path DIR [--db FILE] [--json]` and
  `fnscope type show --path DIR --id TYPE_ID [--db FILE] [--json]`.
- Context refs: `kind: "type"` (input alias `"model"`) resolves a `TypeDefinition`
  block with kind, name, description, fields, definition (clipped 2,000 chars),
  source file and `Matching Blueprint schema` when `type_name_key` matches a schema.
  Schema blocks include `Matching type/model` when a type matches.
- UI: `@` picker group `Types / Models`; selecting a type inserts `@Name`, attaches a
  `Type / Model Â· Name` chip and opens the Goal workspace `Types / Models` tab. That
  tab lists folded rows (name, kind, summary, `links Schema <name>` badge), expands to
  fields/definition, supports Add/Edit/Delete, and dispatches
  `fnscope:context-library-changed` so the assistant picker refreshes without reload.

## 49. Annotations and Change Blueprint (Phases 2-3, schema 22-23)

Annotations (schema 22):

- `Annotation { id, targetKind, targetId, targetName?, title, body, status, author,
  changeId?, resolvedBy?, createdAt, updatedAt }`; statuses `open | stale | in_progress |
  resolved | dismissed` (`open` + `stale` + `in_progress` are active). `resolvedBy` is
  only `user` or `apply`. Agents may create open annotation notes authored `agent`
  (`annotation.note`), reply with `planned` proposals, and move only their own notes
  between `open` and `in_progress` (`annotation.setStatus`/`annotation.markInProgress`),
  starting from one of those two states; they can never resolve, dismiss or edit annotations, change a
  user-authored annotation's status, or reopen an agent note closed by a human.
  `AnnotationReply { id, annotationId, author, body, status, changeId?, createdAt }`;
  agent replies must be `status: "planned"` proposals, user replies are `note`.
  `AnnotationCounts { open, stale, inProgress, resolved, dismissed, active }`
  (`active = open + stale + inProgress`). Every annotation ID is shown in popover and
  overview rows. When an annotation context is actually sent with an assistant turn,
  open/stale targets move to `in_progress` (UI marks on send, server auto-marks after
  accepting a turn; resolved/dismissed history is never overwritten). Route
  `POST /api/scopes/{id}/annotations/{annotation_id}/in-progress` exists for the UI
  send path; agent tools `annotation.markInProgress`/`annotation.setStatus` move only
  the assistant's own active notes; no agent resolve/dismiss tool exists.
- Store schema 22 adds `annotations` and `annotation_replies` (cascade/forget cleanup),
  `create_annotation`, `create_annotation_note`, `list_annotations(root, Option<filter>)`
  (`active` includes open+stale), `get_annotation`, `annotation_replies`,
  `annotation_detail`, `annotation_counts`, `update_annotation`,
  `set_annotation_status`, `set_annotation_status_by_agent`, `add_annotation_reply`,
  `link_annotation_change`.
- HTTP: `GET|POST /api/scopes/{id}/annotations`, `GET|PUT
  /api/scopes/{id}/annotations/{annotation_id}`, `POST .../reply` (user note),
  `POST .../resolve` (explicit user click, resolvedBy user), `POST .../dismiss`,
  `POST .../reopen`. List returns `{ annotations, counts }`.
- Context refs kind `annotation`: id `all` renders active annotations only (`open` +
  `stale`, grouped by target) with exact counts `showing X of Y open, Z stale` and cap
  `ANNOTATION_CONTEXT_LIMIT = 25` plus a truncation marker; id `<annotation_id>` renders
  the annotation and replies. Every annotation block starts with the annotation-turn
  policy marker: read-only files, planned proposals only, never resolve directly.
- Annotation turn guard: `answer_in_scope` detects annotation context (context ref or
  `@annotation`) and the built-in loop registers only `catalog::tools_for_annotation_turn()`
  â€” read/inspect tools plus `goal.*`/`skill.*`/`plan.*` reads and
  `annotation.list/get/note/reply/setStatus/markInProgress`; workspace writes, schema
  mutations, terminal runs, scan/generate/invoke, MCP and sub-agent delegation are
  hard-blocked for that turn. External/OpenCode native `bash` is guarded by the same
  policy block in prompt context (policy-level, not an OS hard block; stated in docs/UI).
- Agent tools: `annotation.list`, `annotation.get`, `annotation.note` (creates an open
  `agent` note), `annotation.reply` (planned only), `annotation.setStatus` (`open` or
  `in_progress`, own active notes only), `annotation.markInProgress` (same authority;
  no resolve/edit tool). Plan mode advertises annotation.list/get only.
- CLI read-only: `fnscope annotation list --path DIR [--status active|all|...] [--json]`
  and `fnscope annotation show --path DIR --id ID [--db FILE] [--json]`.
- UI: Goal workspace `Annotations` tab with filters (Open & stale, Resolved, Dismissed,
  All), exact counts line, Add annotation form (target kind/id/name, title, body),
  folded rows with lazy replies, explicit Resolve/Dismiss/Reopen, and "Send to
  assistant"/"Send all open to assistant" dispatching
  `fnscope:annotation-to-assistant` (attaches annotation context chip + fills prompt,
  never auto-sends). Inline popovers and overview rows label assistant-authored notes
  with an `Agent note` badge. Focused target annotations join `In this view` focus
  candidates.
- Top-bar `Workspace` dropdown (follow-up): the former Goal trigger is replaced by a
  `Workspace` menu (`aria-label="Workspace menu"`) with items Goal, Annotations,
  Skills, Types / Models and Plan by patch; each opens the project workspace directly
  on that section so Annotations/Types are not hidden under Goal. The Goal workspace
  modal remains the shell with tabs Goal, Types / Models, Annotations, Skills, Plan by
  patch.
- In-view annotation UX (follow-up): a shared `AnnotationsProvider` +
  `AnnotateTargetButton` + anchored `AnnotationPopover` let users annotate directly on
  elements in every view. Annotate buttons and active counts appear on:
  - Node: function node cards, schema cards (`SchemaLayer`), draft cards (`DraftCard`),
    and a `ModelsStrip` of model/type chips on the canvas
  - Story: function `HeaderCard` action row, `SchemaStory` header, scope overview
    draft/schema rows, and `DraftStory` selected header
  - 1-Hop: current function card and caller/callee function cards, `SchemaMapPane`
    current schema and inbound/outbound neighbour rows, `DraftMap`, `ScopeMapPicker`
    function/schema/draft rows
  - Split: every pane header via shared `InspectSwitcher` annotation button
  - Raw: selected target button in the header + `InspectSwitcher`
  - Inspectors and Types tab: schema/draft inspector headers and every type/model row
  The popover shows active annotations for that exact target with quick
  Send to assistant / Resolve / Dismiss actions, creates a new open annotation from a
  short note (title derived from first line), and links to the Annotations overview
  (`fnscope:open-annotations`). Send to assistant attaches the annotation context chip,
  fills the review prompt, closes the popover, and opens the full assistant drawer
  (closing Goal workspace first so the drawer is visible). Buttons stop
  pointer/drag propagation so dragging/selecting cards is unaffected. Composer picker
  portal z-index is 70 (below Goal workspace 75 / AppModal 90) and closes on outside
  pointerdown, fixing the picker empty-state banner appearing above modals.

Change Blueprint (schema 23):

- `ChangePatch { id, filePath, baseHash, startLine?, endLine?, oldText, replacement,
  status, appliedAt? }` with `deny_unknown_fields`; full-file rewrite fields (such as
  `content`) are rejected at deserialization. `ChangeBlueprint { id, title, summary,
  annotationIds, status, patches, createdBy, appliedAt?, promotedAt?, createdAt,
  updatedAt }`; statuses `preview | applied | promoted | rejected | stale`.
  `ChangeCounts { preview, applied, promoted, rejected, stale }`.
- Store schema 23 adds `change_blueprints` and `change_blueprint_patches`
  (`proposed_json` stores only the targeted patch fields), CRUD/list/counts,
  `update_change_blueprint_status` (applied stamps patches; promoted stamps
  promotedAt; stale marks preview patches stale), `link_annotation_change`, cascade and
  forget cleanup. A preview requires at least one patch, safe relative file path,
  non-empty `oldText` and `baseHash`, and valid start/end pair.
- HTTP: `GET|POST /api/scopes/{id}/change-blueprints`, `GET .../{change_id}`, `POST
  .../{change_id}/apply|promote|reject`. `POST /change-blueprints` always creates a
  `preview` (compact one-item preview is still a normal preview; no threshold bypass);
  it reads each file, rejects full-file rewrites (`oldText == file content`), verifies
  the hunk exists uniquely or matches the requested `startLine..endLine`, and fills
  `baseHash = step_code_hash(file contents)`.
- Apply validates every patch before writing anything: path safety, base hash match,
  exact hunk match (with optional line span); any mismatch marks the blueprint `stale`
  and returns 400 without touching files. On success it writes only the targeted
  replacements (sequential hunks per file), calls
  `agent::tools::filesystem::rescan`, marks blueprint/patches `applied`, then links and
  resolves each `annotationId` with `resolvedBy = "apply"`. Promote requires `applied`
  and marks `promoted`; reject accepts preview/stale only. No agent tool can apply,
  promote or reject.
- CLI read-only: `fnscope change list --path DIR [--status ...] [--db FILE] [--json]`
  and `fnscope change show --path DIR --id CHANGE_ID [--db FILE] [--json]`.
- UI: `Annotations` tab includes Change Blueprint previews: "Preview edit" form
  (linked annotation, title, project-relative file path, exact old hunk, replacement,
  optional start/end lines) -> Generate preview; folded blueprint rows with compact
  one-patch preview, old/new hunk snippets, base hash, and Apply / Reject / Promote
  actions; verified apply refreshes annotations and picker metadata.

## 50. Assistant reply metadata: model, duration and token usage (2026-12-18, additive)

Store schema 24 adds three nullable columns to `assistant_messages`: `model TEXT`,
`usage_json TEXT`, `duration_ms INTEGER`. Existing rows and databases migrate by the
idempotent ALTER loop and read `None`; nothing else in the table changes.

```rust
#[serde(rename_all = "camelCase")]
pub struct AssistantUsage {
    pub input_tokens: u64,     // uncached prompt tokens (fresh input)
    pub output_tokens: u64,    // completion tokens excluding reasoning
    pub reasoning_tokens: u64, // reasoning tokens, a separate bucket
    pub cached_tokens: u64,    // prompt tokens served from cache, a separate bucket
    pub total_tokens: u64,     // provider total; the sum of the buckets when absent
}

pub struct BackendUsage { pub model: Option<String>, pub usage: AssistantUsage }
pub struct TurnUsage { pub model: Option<String>, pub usage: AssistantUsage }

pub trait AssistantBackend {
    /// Model and token usage of the most recent call, when the backend reports it.
    fn last_usage(&self) -> Option<BackendUsage> { None }
}

pub fn set_assistant_message_meta(
    &self, session_id: &str, seq: i64,
    model: Option<&str>, usage_json: Option<&str>, duration_ms: Option<i64>,
) -> Result<()>;
```

- `OpenAiAssistant` records its model plus the `usage` object of each response
  (`prompt_tokens`, `completion_tokens`, cached/reasoning details, `total_tokens`);
  the streaming body sends `stream_options: {"include_usage": true}` and reads the final
  usage-only frame; frames merge field by field (max per field), so a partial frame never
  erases an earlier count.
- Every adapter stores disjoint buckets. OpenAI-shaped `prompt_tokens` includes
  `cached_tokens` and `completion_tokens` includes `reasoning_tokens`, so `OpenAiAssistant`
  stores `prompt - cached` and `completion - reasoning` (saturating); OpenCode already reports
  disjoint `tokens.input` (cache read excluded), `output`, `reasoning` and `cache.read`.
  Consumers add the buckets, never a subset twice.
- Provider HTTP failures retry up to 4 attempts with bounded exponential backoff
  (750 ms doubling, capped at 8 s) honoring a short `Retry-After`; an empty provider reply
  retries up to 3 times before the turn seals `error`, except an empty reply with
  `finish_reason: length` (a truncated reasoning/reply is not blindly re-sent and seals
  with its diagnostic).
- The provider request carries the saved `thinking` variant as sanitized `reasoning_effort`
  and never sends `temperature` (provider default sampling, matching OpenCode's undefined
  temperature for this model), an output ceiling of 32k tokens (`FNSCOPE_MAX_OUTPUT_TOKENS`
  can lower it) that adapts to a provider's 400/422 output-limit error by switching between
  `max_tokens` and `max_completion_tokens` or lowering the value, and connect/read timeouts
  instead of one global 120 s timeout. An empty stream reports its `finish_reason` and
  reasoning tokens, and a stream that produced any non-empty fragment is never re-sent as
  a second full request. Every stream/reply attempt logs `finish_reason`, completion and
  reasoning tokens, retries log every attempt, and built-in turns keep `turn.start`,
  per-call `model.step` and `turn.finish` rows in `agent_traces` with
  `finish_reason`/token counts. Native OpenAI message replay is opt-in with
  `FNSCOPE_NATIVE_MESSAGES=1` (proper system/assistant(tool_calls)/tool(tool_call_id)
  messages); the legacy flattened transcript remains the default.
- `FenceModel` merges `last_usage()` across the turn's model steps; `AgentTurnResult`
  gains `model`, `usage` and `duration_ms` and each engine writes the message meta
  after its status/content update.
- OpenCode sums `tokens` from assistant message info (falling back to `step-finish`
  parts), takes `providerID/modelID`, and times the sidecar turn. External NDJSON
  engines store the engine id as `model`, no usage, and their adapter-drive time.
- `AssistantResponse` and `AssistantMessageView` add optional `model`, `usage` and
  `durationMs` (omitted when absent). The session payload exposes them per message so
  the drawer shows the same values live and after reload.
- UI: the assistant actions row next to Copy/Reply shows `model Â· duration Â· tokens`
  on hover or focus of the reply, with the input/output/reasoning/cached breakdown in
  the native title. User turns render no metadata; missing values render nothing.

## 51. Live sync, change ledger and visual change effects (2026-12-19, additive)

Store schema 25 adds the observed post-edit ledger:

```rust
pub struct GraphChangeEvent { id, project_id, revision, source,
    changed_paths_json, added_count, modified_count, removed_count,
    moved_count, formatted_count, created_at }
pub struct GraphFunctionChange { id, event_id, project_id, revision,
    function_id, function_name, file_path, change_kind, added_lines,
    removed_lines, diff_text, prev_ast_hash, next_ast_hash,
    changed_step_ids_json, reviewed_at, created_at }
pub struct GraphChangeSummary { project_id, revision, function_count,
    file_count, added, modified, removed, moved, formatted, unchanged,
    event_id, added_ids, modified_ids, removed_ids, moved_ids,
    formatted_ids, changed_paths }
```

- Tables `graph_change_events` and `graph_function_changes` (project/event FKs with
  cascade), indexes on `(project_id, revision)` and `(event_id)`, deleted with the
  project, newest 100 events retained per project.
- `upsert_graph_from(root, display_root, label, note, graph, source)` replaces a graph
  and records the ledger; `upsert_graph` keeps its `ProjectSummary` return with source
  `manual`. Classification by stable function id: `modified` when the ast hash
  changed, `formatted` when only source text changed, `moved` when the file path
  changed; leftover removed/added pairs with equal name and ast hash pair as `moved`;
  otherwise `added`/`removed`. A line-only shift is not a ledger row but still
  rewrites the rows. An identical rescan rewrites nothing, keeps the revision and
  reports `unchanged: true`.
- `changed_step_ids_json` is the LCS over old/new step code hashes (normalized code
  fallback) recording inserted new step ids; `diff_text` is a bounded (4,000 chars)
  unified diff with a truncation marker.
- `list_project_changes(root, unreviewed_only, limit)` and
  `mark_project_changes_reviewed(root, Option<&[function_id]>)`.
- `GET /api/scopes/{id}/changes?unreviewed=&limit=` returns
  `{ events: GraphChangeEventView[], changes: GraphFunctionChangeView[] }`;
  `POST /api/scopes/{id}/changes/review` takes `{ functionIds?: string[], all?: bool }`
  and returns `{ reviewed }`.

Server rescan coordination:

- `fnscope_core::walk_source_files(root, &ScanOptions, visit)` is the public filtered
  walk shared by the scanner and watcher (pruned dirs, include/exclude globs, symlinks
  skipped).
- `RescanCoordinator` in `crates/fnscope-server/src/rescan.rs` owns one lock per
  canonical scope id: single-flight, one coalesced trailing scan (a repeated trigger
  with the same filtered fingerprint is a no-op), the full pipeline
  (`upsert_graph_from` + `upsert_scanned_schemas` + breadcrumb relink + registry
  refresh), timing logs and the `GraphChanged` broadcast.
- `WorkspaceConfig.watch` starts the server-owned watcher
  (`crates/fnscope-server/src/watcher.rs` - 750 ms filtered metadata poll, 300 ms
  settle, first poll is baseline, stop flag joined on shutdown). `--no-watch` sets it
  false; the CLI watcher module is removed.
- `GET /api/scopes/{id}/events` streams `event: graph` frames of
  `GraphChanged { revision, source, changedPaths, addedFnIds, modifiedFnIds,
  removedFnIds, movedFnIds, formattedFnIds }` (camelCase) from the scope's broadcast
  channel, with the axum SSE keep-alive. `WorkspaceInvalidated` on the assistant
  stream is unchanged.
- Every rescan trigger goes through the coordinator: workspace refresh/open, scope
  generate, `workspace.write_file`/`patch_file`/`scanProject`/`generateCode`,
  Change Blueprint apply, OpenCode native mutating tools (before
  `WorkspaceInvalidated`; source `shell` for bash, `tool` otherwise),
  `file.edited`/`file.watcher.updated`, and the end of every Built-in, OpenCode and
  external turn (source `agent`). External NDJSON adapters may omit the coordinator in
  tests.
- UI: `GET /changes` hydrates unreviewed marks on scope load; the `/events`
  subscription merges `GraphChanged` ids into a per-function map keyed by revision,
  pulses changed nodes for 3 s, refreshes the manifest and the ledger rows, and shows
  a jump toast for off-screen changes. Node cards carry a badge (`New`,
  `Updated +18/-2`, `Moved`, `Formatted`, `Removed`) with a source tag and open the
  stored diff with Mark reviewed / Clear all. Step rows listed in `changedStepIds`
  get a left accent bar and wash. `ToastProvider.push` accepts an optional
  `{ label, onClick }` action.

## 52. Session tree, read-only sub-agent viewer and orchestrator guidance (2026-12-19, additive)

Store schema 26 adds one table; `engine_sessions` is unchanged:

```rust
pub struct AgentSession {
    pub id: String, pub project_scope_id: String,
    pub session_kind: String,            // main | subagent | watcher
    pub parent_session_id: Option<String>,
    pub parent_action_id: Option<String>,
    pub owner_key: Option<String>,       // main, subagent:<sid>, watcher:<id>
    pub engine_id: String,
    pub external_session_id: Option<String>,
    pub event_scope_id: String,          // s4 or s2.1
    pub label: String,
    pub interaction_mode: String,        // interactive | read_only | supervised
    pub model: Option<String>, pub thinking: Option<String>,
    pub status: String,                 // running | idle | completed | failed | cancelled
    pub created_at: String, pub updated_at: String,
}

pub fn register_agent_session(&self, session: &AgentSession) -> Result<AgentSession>;
pub fn list_agent_sessions(&self, project_scope_id: &str) -> Result<Vec<AgentSession>>;
pub fn get_agent_session(&self, project_scope_id: &str, id: &str) -> Result<Option<AgentSession>>;
pub fn update_agent_session(&self, project_scope_id: &str, id: &str,
    status: Option<&str>, label: Option<&str>,
    external_session_id: Option<&str>, event_scope_id: Option<&str>) -> Result<()>;
```

- `agent_sessions` has an index on `project_scope_id` and a unique partial index on
  `(project_scope_id, owner_key) WHERE owner_key IS NOT NULL`; registering an existing
  owner updates that row. An empty `id` gets `fs_<hex>` from the store.
- Every ask upserts the `main` row (`owner_key = "main"`, interactive, event scope
  `s<assistantSeq>`).
- HTTP: `GET /api/scopes/{id}/sessions` -> `{ sessions: AgentSessionView[] }`;
  `GET /api/scopes/{id}/sessions/{session_id}/events` -> the `ScopeEventsResponse`
  projection of that session's event scope (404 unknown). Optional `?scopeId=s<N>`
  selects an earlier archived turn scope in the same owner session, and `?after=<seq>`
  returns events newer than that seq.
- `AssistantRequest.targetSessionId?: String`: a `read_only` (subagent) or
  `supervised` (watcher) target returns HTTP 403 `{ok:false,error}`; unknown 404;
  interactive main proceeds. This enforces read-only on the server, not only the UI.
- `EngineCapabilities.subagents: bool` (serde default false; OpenCode true; built-in and
  external false). `agent/guidance.rs` appends a capability-gated orchestrator block:
  the direct path for tiny jobs, the orchestrator path (decompose, delegate, verify)
  only when sub-agents exist, or a sequential fallback that forbids naming a spawn
  tool. `native_guidance(mode)` keeps the no-subagent behavior; OpenCode uses
  `native_guidance_with(mode, true)`.
- OpenCode child sessions: a `task` tool part carrying `state.metadata.sessionId`
  registers a `subagent` row (`read_only`, `parentActionId = call id`,
  `eventScopeId = s<parent>.<k>`) and opens that child scope. Child message/part
  frames are routed through a separate emitter into the child scope and excluded
  from the parent's final answer; the `task`'s own rows stay in the parent. Cancelling
  the parent aborts every child session and marks its row `cancelled`.
- UI: `AgentSessionView` types, `fetchAgentSessions`/`fetchAgentSessionEvents`,
  pure `ui/src/assistant/sessionViewer.ts` (breadcrumb, siblings, read-only,
  kind/status labels). The drawer opens any session with the same scope renderer, a
  sticky breadcrumb/sibling header and Back; a `read_only` session replaces the
  composer with a read-only banner. The five `ViewId` values are unchanged.
- Deviations from the source prompt: actor identity is carried by the child scope and
  its `agent_sessions` row instead of new `StreamEvent` fields (no envelope change,
  so the following watcher work can extend it deliberately); Step ids are positional
  `step-N` (1-based) in this tree.

## 53. Persistent read-only watchers (Phase 4: presence, countdown, auto-continue) (2026-12-19, additive)

Store schema 27 adds three tables; profiles are global, state and findings are per project.
Schema 28 adds `assistant_sessions.owner_key` with unique `(scope_id, owner_key)` (Â§28.1a) so
the persistent watcher session can coexist with the human `main` session. Schema 29 adds
nullable `assistant_messages.origin` (`watcher:<id>` for turns dispatched by a watcher;
`NULL` for human turns), carried through `AssistantMessage.origin`,
`AssistantRequest.origin` and `AssistantMessageView.origin` (omitted when `None`), and
`set_assistant_origin(session_id, seq, origin)` stamps both the user and assistant rows of
one turn.

```rust
pub struct WatcherProfile { id, name, enabled, engine_id, model, thinking,
    instructions, allowed_tools_json, mode, countdown_seconds, presence_aware,
    max_consecutive_turns, session_policy, created_at, updated_at }
pub struct WatcherScopeState { project_scope_id, watcher_id, enabled,
    last_session_id, consecutive_turns, last_finding, updated_at }
pub struct OpenFinding { project_scope_id, watcher_id, finding_key, severity,
    title, detail, created_at, resolved_at }
pub struct CountdownView { watcher_id, state, remaining_seconds, total_seconds, prompt }
pub struct StopView { reason, message, at }
```

- `watcher_profiles(id PK)`, `watcher_scope_state(project_scope_id, watcher_id PK)`,
  `open_findings(project_scope_id, watcher_id, finding_key PK)`. Scope state and
  findings are deleted with the project; profiles stay.
- Methods: `create_watcher_profile` (empty id -> `wat_<hex>`), `list_watcher_profiles`,
  `get_watcher_profile`, `update_watcher_profile` (nullable COALESCE fields; a present empty
  `model` or `thinking` clears that override to `NULL`, while `None` leaves it unchanged),
  `delete_watcher_profile`, `set_watcher_scope_enabled`,
  `reset_watcher_scope_state`, `record_watcher_scope_run`, `record_watcher_manual_run`
  (creates an absent row disabled and never changes an existing row's enabled flag),
  `list_watcher_scope_states`, `get_watcher_scope_state`,
  `upsert_open_findings` (by key, reopens), `list_open_findings` (open only, optional
  watcher filter), `resolve_open_finding`; schema 29 also
  `set_assistant_origin(session_id, seq, origin)`.
- HTTP: `GET|POST /api/watchers` (create normalizes blank `model`/`thinking` to absent),
  `PUT|DELETE /api/watchers/{id}` (a present blank `model`/`thinking` clears the saved
  override; every absent field, including `mode`, is preserved; an explicit valid `mode`
  updates it while a blank or invalid mode returns 400),
  `GET /api/scopes/{id}/watchers` (`{ watchers: [{ profile, enabled, lastSessionId?,
  consecutiveTurns, lastFinding?, countdown?, stop? }] }`), where
  `countdown = { watcherId, state: "running" | "paused", remainingSeconds, totalSeconds,
  prompt }` and `stop = { reason, message, at }`,
  `POST /api/scopes/{id}/watchers/{watcher_id}/enable` `{enabled}`,
  `POST .../run` (manual check), `POST .../reset`,
  `POST /api/scopes/{id}/watchers/{watcher_id}/countdown` `{action: "pause" | "resume" |
  "cancel" | "take_over"}` -> `{ok, countdown?}` for pause/resume, `{ok, prompt}` for
  take_over (404 when no active countdown, 400 on an unknown action), and
  `POST /api/scopes/{id}/assistant/activity` `{kind?: "typing" | "focus" | "send" | "edit"}`
  -> `{ok, paused}` (number of countdowns paused). Reset clears the scope state and deletes
  the persistent `watcher:<id>` assistant session for the project when one exists.
- `GET /api/scopes/{id}/watchers/{watcher_id}/session` returns camelCase
  `{ watcherId, session, messages, agentSession }` for the `watcher:<id>` owner session
  keyed by `session_scope_key(scope)`: `session` and `agentSession` are `null` and
  `messages` is `[]` when no session exists yet, and an unknown watcher is 404.
  `scoped_agent_session_events` resolves the target assistant session from the session
  row's `owner_key` (`main`, `watcher:<id>`, `subagent:<id>`) before loading events for
  its `event_scope_id`; `?scopeId=s<N>` loads an earlier turn's scope in that owner
  session so the watcher viewer can show every archived message with its own trace.
- The assistant panel renders a watcher session from the owner transcript
  (`hydrateWatcherTurns`), attaching each assistant message's `s<seq>` events and
  treating terminal messages/sessions as sealed rather than live working scopes.
- `POST /api/scopes/{id}/watchers/{watcher_id}/chat` `{ message }` runs one bounded
  read-only human chat turn in the watcher's own persistent `watcher:<id>` session (same
  engine selection, plan/limited read-only policy, allowlist, tool mode and transcript)
  and returns the refreshed session payload plus `{ ok: true }`. Human chat user and
  assistant rows stay unstamped (`origin` absent); automatic wake rows keep
  `watcher:<id>` origin. Chat resets that watcher's human-activity streak and preempts
  its countdown before running, and never parses a verdict, persists findings or updates
  watcher scope state. A failed turn interrupts the placeholder, marks the mapped
  `agent_sessions` row `failed` and returns an error; a successful turn updates that row.
- `GET /api/scopes/{id}/findings` (optional `?watcher=<id>`) lists unresolved findings
  newest first as `{ findings: [{ watcherId, key, severity, title, detail, createdAt }] }`.
  Unknown scopes return 404; a server without a store returns an empty list.
- The run always starts with zero-token deterministic checks: empty schemas
  (`schema-empty:*`, warn), dangling schema relations (`schema-relation-dangling:*`,
  error), draft edges to unknown targets (`draft-edge-dangling:*`, error), unreviewed
  graph changes (`graph-unreviewed`, info) and active annotations (`annotations-active`,
  info). A recent-failures check is a future item only, not part of v1. Built-in,
  OpenCode and compliant external adapters then spend one bounded
  LLM turn and return
  `{ ok, verdict, rationale, nextPrompt?, findings: [{key,severity,title,detail}],
  sessionId? }`; without a Built-in backend, or on an unregistered/incapable engine, the
  wake fails closed as `halt` with a `watcher-model-unavailable` /
  `watcher-engine-blocked` finding and no model call. Verdict is `halt` with any error
  finding (or a malformed model reply,
  recorded as `watcher-malformed-verdict`), `nudge` with any warning finding, else `complete`;
  info-only notes never escalate into a nudge or stage a prompt; `nextPrompt` is staged for
  the composer and is suppressed for `audit_only` mode and `complete`. Nothing is ever sent
  automatically by the manual route.
- A manual `POST .../run` check is allowed whether or not the watcher is enabled for the
  project. It must not change project `enabled` (an absent state row is created disabled),
  must not increment `consecutive_turns`, cancels that watcher's pending countdown before
  running, and clears that watcher's stop notice on success; verdict, findings, session id
  and `lastFinding` persistence are unchanged. The same manual preserve-enablement and
  preserve-streak rule applies when a manual check is blocked before a model call.
  Deterministic checks and the model verdict run as usual; the dialog's "Last manual run"
  card (with Stage in composer) is session-local to the open dialog and disappears on
  close â€” reopening shows stored findings, transcript and `lastFinding`; no run-history
  schema is added.
- The LLM turn runs through `agent::run` in `plan` mode, `limited` access, hard
  read-only and the profile allowlist (empty allowlist resolves to a no-tools sentinel
  rather than "allow all"), in the persistent `watcher:<id>` session keyed by
  `(scope_id, owner_key, engine_id)`, with standing instructions in the ambient system
  slot. The mapped `watcher:<id>` `agent_sessions` row is created/updated, `session_id`
  is returned and stored on the scope state, and reset deletes both its assistant and
  agent sessions. A failed turn halts with a `watcher-turn-failed` finding and never wakes
  again recursively.
- External NDJSON adapters declare `EngineCapabilities.readOnly` (`readOnly` in the manifest
  `capabilities` object; serde default false). A watcher on an external engine is allowed only
  when that capability is true and the command resolves; otherwise the wake fails closed with
  `watcher-engine-blocked` before the adapter is spawned. The turn request line gains
  `readOnly`, `allowedTools`, `parentSessionId` and `parentActionId`, and the adapter's
  `mcpUrl` carries `?watcher=<id>` so fnscope-side MCP policy is enforced independently of
  the adapter. An adapter turn that reports a workspace write during a read-only watcher run
  is refused as `watcher-turn-failed` instead of accepting its verdict.
- OpenCode watchers (Phase 3 Option B): each watcher gets its own sidecar and temp
  key (`watcher_scope_key(project_scope_id, watcher_id)`) with a generated config whose
  permission map is deny-by-default (`*: deny`, native reads allowed, bash/edit/write/
  patch/webfetch/task denied, only the watcher's non-mutating allowlisted `fnscope_*`
  tools allowed; Code Mode allows only `fnscope_code_run`, whose nested calls stay
  bounded by the MCP watcher policy). Its MCP URL carries `?watcher=<id>`, the sidecar
  never uses CLI tool mode, and an unexpected permission event is checked with the
  watcher's hard read-only + allowlist policy in headless mode, so it rejects at once
  instead of waiting for an approval. Main-session OpenCode config is unchanged
  (`*: allow` with asks per mutating tool). `EngineCapabilities.readOnly` is true for
  Built-in and OpenCode and opt-in via the manifest for external adapters.
- Watcher MCP policy: `GET .../agent/tools`, `POST .../agent/tools/call` and the MCP route
  accept `?watcher=<id>`; when present the bridge context is forced to that profile's
  `plan`/`limited`, hard read-only and resolved allowlist policy (and the watcher's assistant
  session) regardless of the request body's mode/access.
- A watcher is woken automatically only after a non-watcher-origin main turn seals clean
  with `ScopeSealed { reason: "final" }`; cancellation, error, step limit and `session.idle`
  never wake it, and a watcher-origin auto-continue final (`origin: "watcher:<id>"`) never
  wakes watchers again, so one human turn starts at most one watcher round.
  `maxConsecutiveTurns` bounds automatic wakes (a blocked wake records
  `watcher-turn-limit` without calling the model and without counting a turn); human activity
  resets the streak. Built-in, OpenCode and compliant external adapters run in order.
  Multi-watcher cycles are sequential and
  deterministic (`watcher_profiles` ordered by `created_at ASC, id ASC`), and every verdict
  for one seal is collected before any countdown or veto decision. Watcher wake cycles run
  detached from the completed main turn and are serialized per project: the main turn finishes
  and releases its conversation lease before watcher wakes complete, so a slow or retrying
  watcher cannot delay the assistant response or block the next human ask.
- Auto-continuation: after a clean final seal all eligible watcher verdicts are collected
  first. Any watcher `halt` is a project-wide veto: it drains every pending countdown in
  the project (including countdowns scheduled by an earlier seal), never starts new
  auto-continues from that seal, and records halt/veto `halt` stop notices for each
  affected watcher. Otherwise a watcher with `mode == "auto_continue"`, a
  non-empty `nextPrompt`, and a still-allowed streak schedules an in-memory countdown
  (`countdown_seconds` clamped to 3600) keyed by `(scope, watcher)`. The countdown task
  polls presence every 250 ms; when it reaches zero it queues the prompt through the
  TurnController (Â§58) with `origin: "watcher:<id>"` for the main conversation, so both
  archived rows carry that origin. A busy main conversation queues the watcher instead
  of failing it; on dequeue the watcher is revalidated (profile exists, profile+scope
  enabled, mode `auto_continue`, turn cap allows another turn, non-empty prompt) before
  archiving or calling the model. Only real route/model failures record
  `dispatch_failed`; a human turn preempts active and queued watcher auto-continues with
  `human` stop notices. Watcher-origin turns do not reset the streak or preempt other
  countdowns, so the cap applies; human turns reset the streak and cancel pending
  countdowns (`human`). `presenceAware` countdowns pause on `/assistant/activity`. Every
  stop (halt, activity, paused, cancelled, take_over, human, turn_limit, dispatch_failed,
  disabled) records a `stop` notice that wakes the human; resume, a successful manual run
  and reset clear it. Watcher verdict wakes, manual runs and direct chat acquire the
  watcher's own conversation lease and serialize only within that watcher; different
  watchers keep independent conversations, sidecar keys and engine bindings.
  Countdowns are ephemeral: a server restart leaves no automatic turn behind. An automatic
  `auto_continue` wake whose parsed `nextPrompt` equals the previous automatic watcher verdict's
  prompt halts with a `watcher-repeated-prompt` error finding instead of scheduling another turn.
  An automatic wake that reports the same unresolved `(key, severity)` finding set as the
  previous open findings halts with a `watcher-no-progress` error finding and clears
  `nextPrompt`, catching reworded prompts and alternating profiles; internal `watcher-*`
  sentinel findings are excluded from the comparison and manual runs never self-brake.
  Watcher model history excludes the watcher's own earlier automatic verdict turns, and the latest
  reply excerpt keeps both its opening and conclusion.
- UI: the dedicated `WatchersDialog` workspace modal is the full manager, opened from
  AI Settings â†’ Watchers and from the compact watcher sticker. It lists profiles with a
  New watcher flow, enable switch, Run check now, Reset session, Open in assistant,
  countdown controls (Pause/Resume/Cancel/Take over), findings, a staged-prompt Stage
  action (enabled only when a non-empty `nextPrompt` exists; `complete` and `audit_only`
  never stage) and a direct human chat composer backed by `POST .../chat`. Session and
  Profile panes stay mounted while hidden; the Profile tab extracts
  `WatcherProfileEditor` (name, instructions, tools, model, reasoning, supervisor engine)
  and exposes Built-in, the inherited active engine and every available runtime while
  disabling unavailable ones. `WatchersDialog` passes the active assistant `model` and
  `thinking` into `WatcherProfileEditor` so inherited defaults resolve; the server
  fallback in `resolve_watcher_backend` stays unchanged. Tool catalogs align both sides:
  the default read-only catalog is the canonical 18 tools (including `annotation.list`
  and `workspace.list_dir`, without phantom `change.list`/`type.list`), and the tools panel renders the mutating
  list as locked/disabled rows (including `terminal.send`). Session transcript polls and
  refreshes on selection, run and chat, with origin/status badges; manual runs dispatch
  `fnscope:watcher-run`, and `fnscope:open-session` `{sessionId}` opens the assistant on
  that session. Docked/floating uses the in-window event; popped-out assistant windows
  receive the same handoff across the workspace sync `BroadcastChannel` as an
  `open-session` message that re-dispatches `fnscope:open-session` in the panel webview.
  The dialog chat textarea pings `POST .../assistant/activity` `{kind:"typing"}` with the
  same 1500 ms throttle as the assistant composer so presence-aware countdowns pause
  while drafting; Send keeps the existing blanket chat preemption. Automatic
  watcher-origin assistant verdict messages render as structured verdict cards (verdict
  badge via `watcherVerdictLabel`/`watcherVerdictTone`, rationale, `nextPrompt` with
  Stage in composer when stageable, findings list); malformed/non-JSON replies fall back
  to markdown/plain text with a halt badge, and stored message content stays unchanged.
  The dialog transcript stays message-centric: tool traces stay in the assistant's
  Execution Scope reached via Open in assistant (per-turn `?scopeId=s<seq>`), and tasks
  stay only in the side Tasks sticker. The compact `WatcherSticker` polls scope watchers
  and distinguishes states: running countdown = pulsing accent dot and "countdown
  active" title; paused countdown = static warn dot and "countdown paused" title; an
  error-tone stop still wins the red alert. Its click target priority is running
  countdown â†’ paused countdown â†’ any stop â†’ first enabled â†’ first row;
  run/countdown/findings/staging controls live in the dialog. `AssistantPanel` accepts
  inline `stickers` and pins them inside the panel's left edge when floating or popped
  out (the pop-out window owns its stickers); docked stickers stay on the panel's outer
  edge beside the compact `TasksSticker`, whose popover opens right while inline, and
  the main window renders no abandoned duplicate docks. The manual run notice keeps its
  fail-closed headline and appends the first error finding detail when present; composer
  focus/typing/send still pings `/assistant/activity`, and tasks live only in the tasks
  sticker, not above the composer. Turns with a `watcher:<id>` origin show a Watcher
  badge in the thread, and archived watcher turns merge into a live SSE placeholder
  once final.
- OpenCode isolation Option B (D-75) and Phase 5 multi-watcher ordering and external
  NDJSON watcher parity are implemented.

## 54. Token quick wins: bounded goal payloads, compact echoes, tool-name resolution (2026-12-19, additive)

Observed-payload changes only: store records and HTTP bodies are unchanged. This section
supersedes the `upsertSchema`/`upsertDraft`/`wireEdge` payload shapes in Â§35.

### Spill and goal payloads

`fnscope_agent::spill` keeps `INLINE_OBSERVATION_CHARS = 24_000` but the generic preview
shrinks to `HEAD_PREVIEW_CHARS = 4_000` + `TAIL_PREVIEW_CHARS = 1_000`. Metadata still
carries `truncated`, `fullChars`, `totalLines`, `headPreview`, `tailPreview`, `hint` and
`spillPath`; a payload under the threshold is untouched.

```rust
/// Records a scope whose spill folder this process wrote.
pub fn record_scope(scope_id: &str);
/// Scope ids recorded by this process, sorted.
pub fn created_dirs() -> Vec<String>;
/// Removes this process's spill folders; returns how many were removed.
pub fn remove_created_dirs() -> usize;
```

`WorkspaceServer::shutdown` drains `remove_created_dirs` (outside unit tests, which run
servers concurrently). `crates/fnscope-server/src/workspace.rs` exposes
`pub(crate) fn remove_project_spill(store: &Store, scope_id: &str)`; the project delete
route calls it with the canonical project root before `Store::forget`, and startup keeps
the existing 24 h `cleanup_stale` sweep.

`goal.get` builds `{goal, revisions, plans}` as before and returns it unchanged when the
serialized payload fits the inline budget. Otherwise it writes the full pretty JSON to
`mcp-goal.get.json` (scope component: the goal id, because `ToolCall` carries no scope)
and returns:

```json
{ "goalId": "...", "title": "...", "revision": 3, "fullChars": 135813,
  "totalLines": 4200, "truncated": true,
  "outline": [{ "heading": "...", "level": 2, "line": 120, "charOffset": 5400,
                "charLength": 2100 }],
  "preview": "first 2000 chars",
  "incomplete": "INCOMPLETE: showing 2000 of 135813 chars. ...",
  "paging": "workspace.read_file { path: <spillPath>, offset: <line>, limit: 2000 } ...",
  "spillPath": "/tmp/fnscope-spill/<goal>/mcp-goal.get.json" }
```

Outline entries come from markdown headings inside the payload (line, char offset and
length index the real file), one entry per top-level key when there are none, capped at
40. The paging recipe uses line offsets because `workspace.read_file` pages by line.
`plan.upsert` echoes `{planId, title, patchCount}`.

### Compact mutation echoes and id hints

- `blueprint.upsertSchema` -> `{status: "created"|"updated", schemaId, name, fieldCount, relationCount}`
- `blueprint.upsertDraft` -> `{status, fnId, name, stepCount, edgeCount}`
- `blueprint.wireEdge` -> `{fnId, name, edgeId, targetKind, targetId, kind}` (both the
  already-exists and the saved branches)

A relation or edge target that is not an id but matches an existing schema/draft name
fails with `` target `X` must be a schema id (sch_...). Did you mean sch_...? `` (the
draft variant says `fn_...`). The value is never rewritten.

### Tool-name resolution

```rust
/// Resolves a canonical, MCP-prefixed or underscore tool name against known names.
pub fn resolve_tool_name(raw: &str, known: &[String]) -> Option<String>;
```

Rules in order: trim (empty -> `None`); exact match; strip `fnscope_`; exact match again;
when no dot is present replace the first `_` with `.` and match; unique case-insensitive
suffix match (`upsertDraft` -> `blueprint.upsertDraft`); unique whole-name case-insensitive
match. Ambiguous or unknown input returns `None`. The resolver is used by the live
`DiscoverHandler` for `tools.discover`, by `discover_schemas`, and by MCP dispatch in
`mcp_bridge::call_tool` (helper `mcp::resolve_registry_tool_name`). `tools/list` advertises
only canonical names. `tool_names::wire_tool_name` is the inverse for provider transport: it
replaces characters outside `[A-Za-z0-9_-]` with `_`, and `resolve_tool_name` maps the wire name
back (`code_run` -> `code.run`).

### Assistant token headline

`ui/src/assistant/replyMeta.ts`: with `cached > 0` the row shows
`{in} in Â· {cached} cached Â· {out} out` where `in = inputTokens` (already uncached) and
`out = outputTokens` (reasoning is never folded in); with `cached == 0` it shows
`{in} in Â· {out} out`, and total-only usage keeps `{total} tokens`. The hover title keeps exact
integers: input (uncached), cached, output, reasoning and total processed. `opencode.rs` token
mapping is unchanged; `assistant.rs` normalizes OpenAI-shaped usage to the same disjoint buckets.

## 55. Tool mode switch: MCP, CLI or Both (2026-12-19, additive)

`ai.json` gains `toolMode` (`mcp` default, `cli` or `both`); a missing field loads as
`mcp`. `AiSettingsView` adds `toolMode`, `toolModeEnvOverride`, `cliAvailable`,
`cliBinary` and optional `cliReason`; `AiSettingsUpdate` accepts an optional `toolMode`
(omitted preserves the saved value) and rejects anything else with 400. The
`FNSCOPE_OPENCODE_TOOL_MODE` environment variable overrides the saved value for the
process (startup-only, like `FNSCOPE_OPENCODE_MODEL`) and the view flags the override.

- Generated OpenCode config: `cli` omits the whole `mcp` key (no `fnscope_*` schemas, no
  MCP server startup); `mcp` and `both` keep `mcp.fnscope` enabled. A config change
  respawns the sidecar on the next turn. In `cli`/`both` a change of turn mode, access
  level or store path also respawns it, so the shell never reads a stale policy; `mcp`
  keeps its sidecar across plan/build toggles.
- Sidecar env for `cli`/`both`: the resolved fnscope binary directory prepended to
  `PATH`, plus `FNSCOPE_DB` (the active store path), `FNSCOPE_SCOPE` (the bare scope id;
  the CLI resolves it to the project root through the store), `FNSCOPE_SERVER_URL`,
  `FNSCOPE_TOOL_MODE`, `FNSCOPE_TURN_MODE` and `FNSCOPE_ACCESS`. `mcp` mode keeps the
  previous env exactly.
- Session isolation: OpenCode bindings are keyed by engine id `opencode` (`mcp`),
  `opencode-cli` (`cli`) and `opencode-both` (`both`) in `engine_sessions`; switching
  back to MCP reuses the untouched MCP session.
- `fnscope_server::agent::opencode::resolve_fnscope_binary()` finds `fnscope.exe` /
  `fnscope` beside the running executable first, then PATH;
  `fnscope_cli_status() -> (bool, String, Option<String>)` feeds the view.
- Guidance:
  ```rust
  pub enum ToolMode { Mcp, Cli, Both }
  pub fn native_guidance_for(mode: &str, subagents: bool, tool_mode: ToolMode) -> String;
  ```
  `native_guidance_with` remains the MCP wrapper; shared semantic rules are identical
  across modes and only the tool-interface section changes: MCP keeps the existing
  names, CLI teaches the `fnscope` CLI (`--help` discovery, scoping env, JSON via
  file/stdin, bounded output, goal proposal-only, completeness paging, UI tools
  unavailable, error recovery, milestone cadence) without any MCP tool name, Both adds
  a short combined section. The per-turn prompt blurb follows the same mode.
- REST dispatcher `POST /api/scopes/{id}/agent/tools/call` accepts optional `mode` and
  `access` (an unknown access level is 400). `mode: "plan"` rejects a mutating call with
  403; `opencode::tool_is_mutating` accepts both canonical dotted names
  (`workspace.write_file`) and OpenCode/MCP underscore names, with
  `workspace.scanProject` classified as mutating. A successful mutating call
  triggers a workspace rescan before returning so the UI reflects the change. `limited`
  asks on mutating tools through `ServerPermission`; the REST/MCP callers are headless, so
  an ask fails closed as `permission_unavailable` immediately instead of waiting.
  OpenCode's generated permission config derives one `ask` per mutating catalog tool plus
  `ask` for native `bash`/`edit`/`write`/`patch`/`webfetch`/`task`, and the driver answers
  each ask through the same `ServerPermission` policy, failing closed with
  `permission_unavailable` when no session-matched UI stream is attached.
- CLI: `FNSCOPE_DB` and `FNSCOPE_SCOPE` supply defaults for `--db` and the scope/path
  (a bare id selects the default scope; `ID=PATH` stays an override).
  `fnscope tool list` (grouped names, or raw JSON with `--json`) and
  `fnscope tool call <name> [--json JSON | --json - | --file FILE]` wrap the dispatcher
  routes and print the observation summary/data; `goal show` is bounded with
  `--offset`/`--limit` and an outline/incomplete footer (JSON pages carry `goalId`);
  `plan get|upsert|delete`, `skill get`, `goal propose`, `draft edge`, `annotation reply`
  and `annotation progress` are native verbs.
- UI: AI Settings Tool mode selector (MCP default/CLI/Both) with helper copy, a
  fresh-engine-session warning on change, the CLI binary status, the env-override note,
  a mode badge in the assistant session metadata and `runtime.toolMode` in the export.

### Code Mode (2026-12-22, additive; embedded QuickJS 2026-12-23)

`toolMode` gains a fourth value, `"code"`; the saved default stays `"mcp"`, and a missing
field still loads as `mcp`. `ai_settings::TOOL_MODES` is now
`["mcp", "cli", "both", "code"]` and `guidance::ToolMode` gains `Code` (the enum block above
is the pre-Code snapshot). OpenCode bindings stay keyed by engine id: `opencode` (mcp),
`opencode-code` (code), `opencode-cli` (cli), `opencode-both` (both); switching back to MCP
reuses the untouched MCP session. The `code` UI segment comes from the shared
`TOOL_MODES` list in `ui/src/lib/toolMode.ts`.

**`code.run`** is the only tool advertised to the model in Code Mode:

```json
{ "name": "code.run",
  "description": "Code Mode (build, `code.run` only): ... <rules, skill pointer + generated signature index, at most 6,000 chars>",
  "parameters": { "type": "object",
    "properties": {
      "code": { "type": "string" },
      "language": { "type": "string", "enum": ["javascript"] } },
    "required": ["code"], "additionalProperties": false } }
```

`language` is optional and defaults to `javascript`. `parse_code_args` rejects
`typescript` and every other value before a runtime exists ("the embedded runtime executes
JavaScript only"), and `fnscope code` rejects them too. `code` is capped at 100,000 chars.

**Description = usage rules + signature index.** `code_run_spec(registry, mode)` renders
`code_manifest::code_run_description`: a build or plan intro, cross-tool rules including a
terse selective pointer (`fnscope.skill.get({skillId:'fnscope-code'})` once first for
multi-step workflows, gotchas and return shapes such as `workspace.read_file`; skip for
simple reads) and `signature_index(registry)`. The index is generated from
`ToolSpec.parameters` for every executable tool - never hand-maintained - as
namespace-sorted one-line TypeScript-style signatures with exact top-level required and
optional keys and nested object shapes (maximum depth 2, up to 12 properties, arrays do not
consume depth), short primitive names (`str`, `bool`, `num`, `obj`) with the header legend
`// [mut]=mutates [ui]=UI-only; str=string bool=boolean num=number obj=object`, `[mut]` for
mutating tools and `[ui]` for frontend-origin tools. Plan mode's intro says `[mut]` calls are
blocked. Each signature also carries a compact return hint where one is known:
`return_hint(name)` appends `->{...}` shapes (for example
`blueprint.upsertSchema ->{schemaId,name,status,fieldCount,relationCount}`,
`workspace.generateCode` adds `dryRun defaults true; false writes`, and
`workspace.read_file ->{path,text,truncated}`). The hints are manually curated beside the
renderer because `ToolSpec` carries no output schema; `return_hints_name_the_wrapped_payloads`
keeps them honest. On the 62-tool test registry (the catalog plus `code.run` and `task`) the
index is 4,949 chars; the full description is 5,659 (build) or 5,664 (plan) chars - 341 and
336 chars of headroom under the 6,000-char budget test. Applying the current manifest text to
the captured live v6 catalog gives 5,426 (build) / 5,431 (plan) chars (4,716-char index, 708
chars of preamble+rules); that is an exact reconstruction, not a new server render, and the
fixture and the live catalog differ slightly.

**Built-in `fnscope-code` skill.** The canonical QuickJS cookbook lives in
`crates/fnscope-model/src/skills/fnscope-code.md` as a read-only built-in skill
(`CODE_SKILL_ID`, 4,463 chars, `builtin: true`): JavaScript-only limits, exact return shapes
and gotchas (`workspace.read_file` returns `{path,lines,offset,limit,truncated,text,root}`,
`upsertSchema` relation ids and `sourceField` rule, `upsertDraft` kind and edge reset,
`wireEdge` one-target rule, `generateCode` dry-run/stub fallback, trusted mutation echoes,
0/1 rescan behavior), plus one
copy-ready one-script-per-phase recipe chaining `upsertSchema` -> `upsertDraft` -> `wireEdge`
-> `plan.upsert` with local ids, `FnscopeError` handling and a tiny JSON return. It carries
no MCP-only (`fnscope_*`, `tools.discover`) or CLI-only (`fnscope tool call`) terms. The
Code Mode guidance section points to it once for multi-step work and tells the model to skip
it for simple single-call reads or Q&A; the inline recipe was removed from `code.run` to
leave budget headroom.
`blueprint.upsertSchema` renders its `relations` item shape (`id`, `kind`,
`targetSchemaId`, `sourceField`, `label`) and `fields` (`name`, `fieldType`);
`blueprint.upsertDraft` renders `steps`, `title`, `code`, `language`, `inputs` and `edges`;
`blueprint.wireEdge` renders `targetSchemaId`, `targetDraftId`, `targetKind` and `targetId`.

**SDK.** `code_sdk.mjs` is a plain non-module prelude defining
`globalThis.__fnscopeCreateSdk` (no `import`/`export`/`process`). The wrapper calls it once:
`fnscope.<namespace>.<tool>(args)` is a Proxy that returns the call's `data` directly and
rejects with `FnscopeError` on failure (`.name = "FnscopeError"`, `.tool`, `.kind`,
`.message`, `.summary`, `.hint`, `.data`, `.__fnscope`). `fnscope.call(name, args)` is the
exact-name escape hatch; `await fnscope.describe(name)` returns one compact schema;
`await fnscope.list()` returns `[{name, mutating, summary}]` (plan mode filters mutating
tools) and `await fnscope.index` is a lazy alias for it. `fnscope.log(value)` and
`console.*` route into the bounded host capture.

**Runtime and bridge.** Code Mode executes JavaScript in an embedded QuickJS-NG engine from
pinned `rquickjs = "0.15.0"` (`default-features = false`, `features = ["std"]`) and a
direct `rquickjs-sys = "0.15.0"`; the loader feature is disabled, there is no module loader
and no `futures`. Building needs a C compiler (`cc`). Node is no longer required for Code
Mode (it remains for `workspace.invokeFn` through `runner/node.rs`). Each script runs on a
dedicated `fnscope-code` worker thread with an 8 MB native stack; the QuickJS `Runtime`
gets a 256 MB hard memory limit (JS heap plus ArrayBuffer), a 1 MB JS stack and an
interrupt handler wired to the 120 s script clock (paused during approval waits) and the
turn's `CancelToken`, so timeout or cancel aborts an infinite loop. The script sees only
`__fnscope_call(name, argsJson)` and `__fnscope_log(text)` plus standard JavaScript: no
filesystem, child process, network/socket, Node module/`require`/`import`, `fetch`,
`WebSocket`, `EventSource`, `process` or `Buffer` (the host-global and module cases are
covered by tests). The host callback calls `CodeRunHost` in the same process through the
same `ServerPermission`, `ToolDispatcher`, registry, `code-<run_id>-<seq>` ids,
`code.call` traces, call log and spill.

**Warm REPL pool and snapshots.** `code_repl` keeps at most 4 warm QuickJS workers across
all sessions in production builds (`MAX_WARM_WORKERS`; test builds raise the cap so
parallel harness tests stay deterministic); each worker exits after 10 minutes idle
(`WORKER_IDLE_TTL`) and the oldest idle worker is LRU-evicted (dropping its sender) when a
new session needs a slot. In-flight requests finish on their generation, and stale senders
are replaced on the next call. `code_repl::shutdown_all()` drains every worker on server
shutdown; `evict_session(session_id)` runs on assistant session reset/delete and watcher
reset, and `evict_project(project_scope_id)` runs on project removal through
`EngineRegistry::cleanup_project`. Snapshots in `repl_snapshots` are capped at
`MAX_REPL_SNAPSHOT_BYTES` (512 KiB): `put_repl_snapshot` rejects larger JSON, workers skip
storing it with a `code.repl_snapshot` trace, and restore skips oversized legacy rows.
`reset_assistant_focus`, `delete_assistant_session_for_owner`, and `forget` delete the
session's builtin and engine-prefixed snapshot rows; `delete_repl_snapshots_for_session`
exposes the same all-engine deletion for one assistant session.

**Limits.** 120 s clock (paused during approval), 120 nested calls, 100,000-char script,
8,000-char stdout tail, 2,000 chars per log line, 4 MiB result ceiling, 16,000-char inline
budget and a 600 s approval wait. A result over the inline budget returns `truncated`,
`fullChars`, `spillPath` and a hint, with the complete JSON spilled to
`fnscope-spill/<scope>/code-<run>.json` (or `code-<run>-result.json` above 4 MB) through
`fnscope_agent::spill::write_file`. Exceeding a cap fails with a structured
`code_limit`/`cancelled`/`code` reason and the call log so far.

**Authority and permissions.** `CodeRunHost` owns the `ServerPermission` gate, the
`ToolDispatcher` into the nested registry, the `code.call` trace per call and the rescan
flag. Plan mode denies mutating nested calls before dispatch (reads and `[ui]` still run);
limited access asks through the persisted `PermissionAsked` event keyed by the nested call
id, answered `once`/`always`/`reject` through `POST .../permissions/{call_id}`, and the
script clock pauses while the prompt is open. With no live SSE stream for the gate's session
(or for a headless caller) the dispatcher fails closed before notifying the observer,
returning `permission_unavailable` ("approval requires an attached UI stream") instead of
publishing or persisting an unanswerable prompt.

**Rescan.** At script end, if any successful filesystem-mutating call ran
(`workspace.write_file`, `patch_file`, `scanProject`, `invokeFn`, `applyFix`,
`terminal.run`, or `generateCode` with `dryRun: false`), Code Mode calls
`RescanCoordinator::rescan_code_batch(project_scope_id, "code")` once. It shares the legacy
pipeline but forces exactly one `GraphChanged` announcement even when the tree is already
current (nested tools rescan themselves), so two writes in one script publish one event;
DB-only mutations publish none. Legacy `rescan` keeps its silent no-op.

**Traces.** `code.start` (run, language, codeChars, mode, access), one `code.call` (tool,
ok, summary, durationMs, callId) per nested call, and `code.finish` (run, calls, elapsedMs,
ok, rescanned, spillPath).

**MCP and CLI.** When `tool_mode == "code"`, the server's MCP endpoint returns exactly one
entry from `mcp_bridge::list_tools`, `code.run`, built by `code_run_spec`, and `tools/call`
rejects any other name with `not_found`; the `fnscope mcp` stdio front-end likewise exposes
only `code.run` when the active server catalog is code-only. Legacy `mcp`, `both` and `cli`
keep their previous lists. The REST dispatcher
`POST /api/scopes/{id}/agent/tools/call` accepts optional `mode`/`access` and hands them to
nested Code Mode calls; the MCP JSON-RPC route carries no such fields, so it uses the scope
row's mode and full access (drift D-68). `fnscope code --script FILE | --json JSON|@FILE|-
[--language javascript] [--scope ID] [--server URL] [--db FILE]` stays a thin HTTP client:
it posts one `code.run` through the dispatcher and prints the summary, script result and
nested call log; no JavaScript runs in the CLI process.

## 56. Saved provider profiles and model discovery (2026-12-24, additive)

`ai.json` gains optional `profiles: Vec<ProviderProfile>` and `activeProfileId: String`
(omitted when empty; older files load unchanged). API keys are never returned to the
browser: every profile view exposes only `apiKeySet`, `apiKeyHint`, `loopback` and `active`.

```rust
#[serde(rename_all = "camelCase")]
pub struct ProviderProfile {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub api_key: Option<String>, // never serialized to browser views
    pub model: String,
    pub thinking: String,
    pub models: Vec<String>,
}

#[serde(rename_all = "camelCase")]
pub struct ProviderProfileView {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub api_key_set: bool,
    pub api_key_hint: Option<String>,
    pub loopback: bool,
    pub model: String,
    pub thinking: String,
    pub models: Vec<String>,
    pub active: bool,
}
```

`AiSettingsView` adds `profiles: Vec<ProviderProfileView>` and `activeProfileId: String`.
`save()` preserves `profiles` and `activeProfileId`, and keeps the active profile's
`model`/`thinking` (and key when updated) synced when saving against the same endpoint.

Routes (additive to Â§11):

- `GET /api/ai/profiles` -> `{ profiles, activeProfileId }`.
- `POST /api/ai/profiles` -> creates a profile (201 `{ profile, settings }`; 400 invalid).
- `PUT /api/ai/profiles/{id}` -> updates a profile, reloading live settings when active
  (200 `{ profile, settings }`; 404 unknown id; 400 invalid).
- `DELETE /api/ai/profiles/{id}` -> deletes a profile without clearing the active fallback
  config (200 `AiSettingsView`; 404 unknown id).
- `POST /api/ai/profiles/{id}/activate` -> accepts optional `{ model?, thinking? }`, copies
  the profile's endpoint/key/model live and reloads runtime (200 `AiSettingsView`).
- `POST /api/ai/profiles/models` -> fetches OpenAI-compatible `/models` via
  `agent::curated::fetch_provider_models` (6 s timeout) using `{ profileId?, baseUrl?,
  apiKey? }`; blank/omitted key reuses the saved profile's key and persists fetched model
  ids on that profile (200/502 `{ ok, models, profile?, error? }`).

`GET /api/agent/catalog` merges the active profile's saved `models` under its name so
offline or custom endpoints remain selectable in the picker.

Desktop window lifecycle (Tauri shell): `list_panel_windows` and `focus_panel_window` are
registered and allowlisted in `apps/desktop/src-tauri/permissions/app.toml`, and destroying
a `fnscope-panel-*` native window emits `fnscope-panel-closed` with the panel id so the
main shell docks orphaned panels back safely (drift D-70).

## 57. Composer model picker env override reflection (2026-12-25, additive)

`FNSCOPE_OPENCODE_MODEL` forces a `provider/model` for OpenCode turns. The browser reflects
that override instead of silently ignoring the saved selection:

```rust
impl OpencodeManager {
    /// The `provider/model` forced by `FNSCOPE_OPENCODE_MODEL`, when one is set.
    pub fn model_env_override(&self) -> Option<String>;
}

#[serde(rename_all = "camelCase")]
pub struct AiSettingsView {
    // ...existing fields...
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opencode_model_env_override: Option<String>,
}
```

`GET /api/ai/settings` populates `opencodeModelEnvOverride` when the environment override is
active; it is omitted otherwise so older clients and saved files are unaffected. The composer
trigger tooltip and picker footer surface the override to the user.

## 58. Server-owned assistant turns and watcher queueing (schema 30, additive)

Store schema 30 adds a `turns` table; existing conversations, messages, scopes and findings
are unchanged. A Turn is one durable server-owned request/response job:

```sql
turns(
  id TEXT PRIMARY KEY,                 -- trn_<hex>
  project_scope_id TEXT NOT NULL,      -- canonical project root
  owner_key TEXT NOT NULL,             -- main | watcher:<id> | ...
  origin TEXT,                         -- NULL for human, watcher:<id> for watcher
  owner_kind TEXT NOT NULL,            -- human | watcher | system
  status TEXT NOT NULL,                -- queued | running | completed |
                                       -- interrupted | failed | cancelled
  queued_at TEXT NOT NULL,
  started_at TEXT,
  finished_at TEXT,
  assistant_session_id TEXT,
  user_seq INTEGER,
  assistant_seq INTEGER,
  scope_id TEXT,
  error TEXT,
  updated_at TEXT NOT NULL
)
```

`crates/fnscope-store` adds `TurnRecord` plus `create_turn`, `get_turn`,
`update_turn_status`, `bind_turn`, `list_turns`, `turn_for_scope` (child scopes inherit the
parent scope's turn) and `interrupt_dangling_turns`; schema 30 is written on open and
`forget` deletes project turns.

`crates/fnscope-server/src/agent/turns.rs` owns a `TurnController` keyed by conversation
`(canonical project root, owner_key)` with one active turn and a FIFO queue per conversation.
Conversation keys used by the product are `main` (the human orchestrator conversation,
shared by human turns and watcher auto-continue injection) and `watcher:<id>` (each
watcher's private transcript). `TurnController` creates a durable turn row, stores a
per-turn `CancelToken` registered in `AgentRuns` via `AgentRuns::register`, and releases the
conversation slot on every return path via a `TurnLease` guard; release wakes the next
queued turn and updates its status to `running`. Active/queued state is process-local while
the turn rows/status are durable; startup marks dangling queued/running turns `interrupted`.
The conversation lease is also the OpenCode/engine exclusivity lease: only the active turn
in a conversation may call `ensure_session` and submit a prompt to that conversation's
external engine binding.

Request policies:

- A human turn on `main` preempts watcher turns. `preempt_watchers` cancels the active
  watcher token and drains queued watcher auto-continues with `human` stop notices; the
  human waits for that active watcher lease to release and then runs. If another **human**
  turn is active, the new human request returns `409 Conflict` before archiving or calling
  a model.
- A watcher auto-continue into `main` acquires the queued path instead of failing on a
  busy conversation. After waking it revalidates profile existence, profile+scope
  enabled, mode `auto_continue`, turn cap and non-empty prompt before archiving or calling
  the model; a stale queued turn finishes `cancelled` and records the appropriate
  `disabled`/`turn_limit` stop without a model call. Only actual dispatch/model failures
  record `dispatch_failed` and `watcher-auto-continue-failed`.
- Watcher verdict wakes, manual runs and direct watcher chat acquire the watcher's own
  `watcher:<id>` conversation lease; different watchers run independently. Subagent child
  scopes belong to their parent turn and do not acquire another top-level turn.

HTTP/wire additions:

- `AssistantResponse` gains optional `turnId` (`trn_<hex>`).
- Live SSE frames (`StreamEvent`) gain optional `turnId`; the server binds each live
  conversation scope (`s<assistantSeq>`, child scopes inherit) to its turn while running.
- `GET .../assistant/scopes/{scope_id}/events` and
  `GET .../sessions/{session_id}/events` include optional `turnId` on the response when
  the scope belongs to a known turn.
- `POST /api/scopes/{id}/turns/{turn_id}/cancel` -> `{"ok":true,"cancelled":bool}` (404 for
  an unknown scope or a turn id outside that project). Active turns have their turn token
  cancelled; queued turns are removed and wake their waiter with a cancelled reason. The
  legacy `POST /api/scopes/{id}/assistant/cancel` still cancels all project turns/runs and
  reports the live cancelled count.
- `GET /api/scopes/{id}/assistant/status` -> `{"activeTurn"?: TurnInfo, "queued":
  [TurnInfo]}` for the main conversation, where `TurnInfo` is
  `{id, projectScopeId, ownerKey, origin?, ownerKind, status, queuedAt, startedAt?}`
  serialized in camelCase.
- UI: `AssistantProvider` captures `turnId` from the ask response or the first live SSE
  frame for the active scope and Stop calls `cancelAssistantTurnById` when known, falling
  back to legacy `cancelAssistantTurn` for older servers. `ui/src/assistant/turns.ts`
  normalizes `trn_â€¦` ids and status rows; `fetchAssistantTurnStatus` reads the status
  route.

## 59. Blueprint inspection, anchored agent annotations and structured OpenCode observations (2026-12-27, additive)

### Internal Blueprint inspection model

The Blueprint Issues modal and `workspace.inspectBlueprint` read one server-owned model built
from exactly the five deterministic watcher check families (`schema-empty:<id>`,
`schema-relation-dangling:<schemaId>:<relationId>`, `draft-edge-dangling:<draftId>:<edgeId>`,
`graph-unreviewed`, `annotations-active`). No additional failure bucket is invented.

```rust
#[serde(rename_all = "camelCase")]
pub struct BlueprintInspection {
    pub issues: Vec<BlueprintIssue>,
    pub checked: BlueprintCheckCounts, // rules is always 5
    pub unreviewed_changes: usize,
    pub active_annotations: usize,
}

#[serde(rename_all = "camelCase")]
pub struct BlueprintIssue {
    pub id: String,        // stable check key equal to the watcher finding key
    pub rule: String,      // schema-empty | schema-relation-dangling | draft-edge-dangling | graph-unreviewed | annotations-active
    pub severity: String,  // error | warning | info
    pub title: String,
    pub detail: String,
    pub target_kind: String, // schema | draft | project
    pub target_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<AnnotationAnchor>,
    pub auto_fixable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patch: Option<BlueprintPatch>,
}
```

`fnscope_core::inspect_blueprint(&BlueprintSnapshot, unreviewed_changes, active_annotations,
project_id) -> BlueprintInspection` is pure and deterministic. Only `draft-edge-dangling` and
`schema-relation-dangling` are auto-fixable: their `patch` is a complete PUT body with that
dangling edge/relation removed. `BlueprintCheckCounts` is reused unchanged (`rules = 5`).
`watchers::run_checks` maps this builder's issues to `WatcherFinding` (severity `warning` maps
to `warn`; key, title and detail stay aligned).

HTTP routes (additive, store-backed scopes only):

- `POST /api/scopes/{id}/blueprint/inspect` -> `BlueprintInspection` (read-only).
- `POST /api/scopes/{id}/blueprint/inspect/fix` with `{ "issueIds": [..] }` ->
  `{ "inspection": BlueprintInspection, "applied": [..], "skipped": [..] }`. Each repair
  re-reads the current schema/draft, removes the identified edge/relation and saves through
  `upsert_schema`/`upsert_draft`, so several issues on one record merge instead of overwriting.
- `POST /api/scopes/{id}/blueprint/inspect/annotations` with `{ "issueIds": [..] }` ->
  `{ "inspection": BlueprintInspection, "annotations": [Annotation], "skipped": [..] }`. Issues
  become durable `open` notes created only through `Store::create_annotation_note`
  (`author = "agent"`, `authorKind = "agent"`), with the issue's optional sub-anchor; active
  agent notes already carrying `Issue key: <id>` in the body are skipped. Source files are never
  written and no annotation is resolved, dismissed or edited.

Agent tool: `workspace.inspectBlueprint {}` (read-only, not mutating, advertised in plan mode and
annotation turns; Code Mode hint `->{issues,checked}`) returns the same inspection payload.

### Anchored agent annotations (store schema 30)

```rust
#[serde(rename_all = "camelCase")]
pub struct AnnotationLineRange { pub start: usize, pub end: usize }

#[serde(rename_all = "camelCase")]
pub struct AnnotationAnchor {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_step: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_range: Option<AnnotationLineRange>,
}

pub struct Annotation {
    // ...existing fields...
    #[serde(default)]
    pub author_kind: String, // user | agent; mirrors author for new rows
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<AnnotationAnchor>,
}
```

Store schema 30 adds `author_kind TEXT NOT NULL DEFAULT 'user'` and `anchor_json TEXT` to
`annotations` (ALTER when missing; existing rows backfill `author_kind` from `author`). Annotation
target kinds now also allow `project` (used by `graph-unreviewed`/`annotations-active` notes).
Anchors are trimmed; an empty anchor stores nothing; `lineRange` must be 1-based with
`start <= end`. `annotation.note` accepts an optional `anchor` object (`afterStep`, `field`,
`lineRange`) or the same keys flat, and advertises the `project` target kind. D-76 closure
authority is unchanged: agents still cannot resolve, dismiss or edit annotations.

### Structured OpenCode native tool observations

OpenCode native tool parts (`read`, `edit`, `multiedit`, `write`, `patch`, `grep`, `bash`) now
emit structured observation JSON when they complete, using the same shapes fnscope MCP tools
already produce:

- File edits/writes/patches: `{ path, linesAdded, linesRemoved, diff, created }` from
  `state.metadata.diff`/`filediff.diff`, else a diff synthesized from `oldString`/`newString` or
  write `content`; `created` is true when metadata reports `exists: false` or the diff is a new
  file.
- Shell runs: `{ shellId: "", command, output, exitCode }` (`exit`/`exitCode` from metadata,
  else 1 on an error status).
- Grep: `{ pattern, scope, glob, matches: [{ path, line, text }], count }`.

Native action labels use quiet verbs (`Read  path [offset= limit=]`, `Edit  path`, `Write  path`,
`Patch  path`, `Grep  pattern`) instead of the `Run  <tool>` fallback. Multi-file observation
payloads (`{ changes: [...] }`) render as a grouped file card; a single `path` stays compatible.
No event kind, route response shape or existing `data`-first payload is removed.

## 60. Unified assistant context assembly (2026-12-28, additive)

Additive request/summary fields; no store schema change. One typed assembler lives in
`crates/fnscope-server/src/assistant_context/` (re-exported through `assistant`). It
supersedes Â§47's `CONTEXT_REF_BUDGET = 12_000` clip and the `composer-context` GRILL's
4,000-character file excerpt / 12,000-character ref clips where they conflict (D-105).

### Request and summary

- `AssistantRequest.quotedRanges?: QuotedFileRange[]` (camelCase, `#[serde(default)]`, empty
  when absent) with `QuotedFileRange { id (default empty), path, startLine, endLine, text,
  comment (default empty, omitted when empty) }` (1-based inclusive lines). The optional
  `comment` is trimmed to 500 chars and emitted as a `User comment:` line in that quote's
  prompt section. Prompt-only; never archived.
- `AssistantContextSummary` gains `deduped: Vec<String>`, `omittedInline: Vec<String>` and
  `spilled: Option<ContextSpill>` (camelCase; arrays always present, `spilled` omitted when
  absent; `ContextSpill { path, chars, lines }`). `AssistantContextSummary` derives
  `Default`. `sourceTruncated` is true when any part of the selected function source is not
  inline.
- `MAX_INLINE_CONTEXT_CHARS = 40_000`; `agent/model.rs::MAX_CONTEXT_CHARS` aliases it.
- `assistant_context::prepare(PrepareInput) -> Result<Prepared, String>` and
  `Prepared::finish(FinishInput) -> Assembled`; `assemble_context` is the convenience
  wrapper. `answer_in_scope`/`answer_in_scope_with_turn` call `prepare` before archiving
  (validation errors stay HTTP 400), archive, then `finish`; the builtin agent, OpenCode,
  external engines and the legacy prompt all receive the same assembled context. The legacy
  prompt is `<context>\n\nQuestion: <typed question>\n`. The typed question is not part of
  the context budget.

### Sections and dedupe

Sections carry `Target`, label, rank/order, complete body and `Claim { path, line, text }`
records; line identity is path + 1-based line + `trim_end` text (unsaved edits never match).
Ranks and inline order: quotes 10, focus 15, replied message 18, explicit targets 20
(request order), selected function/scope 30, breadcrumbs 35, screen snapshot + boundary 40,
terminal digest 45, goal pointer 50.

- Quotes: lines already claimed by function source or earlier quotes are dropped; fully
  covered quotes keep a range-reference line; partially covered quotes keep only uncovered
  contiguous runs; duplicate `(path, startLine, endLine)` quotes drop; overlapping quotes
  yield to earlier request order.
- File targets: complete file text (no 4,000-char clip); lines claimed by functions/quotes
  become range markers; the function list drops included functions and is omitted when the
  scope index is shown.
- Project/view: the project scope index is emitted at most once (base scope or one project
  target), extra project targets drop with a `deduped` entry; a view target drops when a
  snapshot exists.
- Snapshot: serialized snapshot drops `draftSelectedIds`/`schemaSelectedIds` when identical
  to `selection` and `scope.kind`/`scope.path` when equal to `scope.level`/`scope.file`;
  `activeContext` JSON collapses into the snapshot (merging `openDrawer` when missing), or
  stays its own screen section when no snapshot exists / it is unstructured.
- Boundary: a function boundary already present as a function section is dropped; a file
  boundary with a matching file target replaces its internal symbol list with a pointer and
  keeps inbound/outbound groups.
- Goal pointer: `- Goal file:` omitted when the active goal target is included; `- Active
  skill:` omitted when the active skill target is included.
- Function block: duplicate step code omitted; breadcrumb callers already in the function's
  Callers list skipped; a function target equal to the selected function dropped.
- No builder text clippers remain (function source, step code, callers/callees, steps, scope
  index, file excerpt, include neighbours, annotation list/body/reply, goal/skill content,
  reply excerpt, type definition). Protocol limits stay: `MAX_CONTEXT_REFS = 4`, at most
  three included neighbour ids, 50,000-character question, supported target kinds.
- `resolve_context_refs` remains as a compatibility wrapper returning complete joined blocks.

### Budget and spill

- Inline context (including the `CONTEXT SPILL` header when present) is â‰¤ 40,000 characters.
  Sections are walked in rank order; a section that fits stays whole; the first non-fitting
  section is cut at the remaining budget keeping at least 200 characters when available plus
  `\nâ€¦[continued in the context spill]`; later sections are omitted inline.
- When anything is not fully inline the complete deduped context is written via
  `fnscope_agent::spill::write_file` to `<spill root>/<scope>/context-<assistant_seq>.md`
  (`context-<pid>-<millis>.md` when unarchived) with an outline `- line N: <label> (<chars>
  chars)` and `## [i] <label>` headings. The inline header names the absolute path, total
  chars/lines, every not-fully-inline section with its spill line number (`partially inlined`
  when cut) and the read recipe `workspace.read_file { path, offset, limit }` /
  `workspace.search_file` / `workspace.delete_temp_file`. A write failure keeps the explicit
  inline cut and reports the OS error in the header.
- `fnscope_agent::spill::ROOT_CAP_BYTES = 64 MiB`;
  `pub fn enforce_cap_at(root: &Path, max_bytes: u64, protect_dir: &Path) -> usize` evicts
  the oldest files outside `protect_dir` after each `write_file`, keeping the active scope
  folder readable. Existing cleanups stay (project forget, 24-hour startup sweep, shutdown
  removal).

### UI

- The composer sends typed `quotedRanges` (no quote text in `focus`), clears `include` on
  send / selection change / explicit target addition (restoring it on rejected sends),
  clears `agentFocus` when the selected function changes, and omits the working-focus line
  when the screen snapshot already names the target (`Current working focus (set by the
  assistant's app.focus) ...`). The active context header omits `visibleBlockIds`.
- `assistantContextLine` appends `Â· N deduped` and `Â· K spilled â†’ <file basename>`; its title
  lists deduped items, omitted inline sections and the spill path/chars/lines.

## 61. Source Control module, artifact events and scrollable diff popover (2026-12-28, additive)

The scattered change ledger, Change Blueprints and change-feed UI helpers move into
black-box `source_control` modules at each layer. Existing schema 25 tables, existing
`Store` methods, `/api/scopes/{id}/changes` and `/change-blueprints` routes, and UI
`data-change-popover` selectors keep their names and shapes.

Store schema 32 (additive):

```rust
pub struct SourceControlArtifactChange {
    pub id: String,           // sca_<hex>
    pub project_id: String,   // owning project row, text for the API
    pub kind: String,         // blueprint|change_blueprint|schema|draft|goal|skill|annotation
    pub artifact_id: String,
    pub title: String,        // e.g. "Schema Â· Order"
    pub change_kind: String,  // added|modified|removed
    pub subtitle: String,     // e.g. "field added", "step added", "created"
    pub diff_text: Option<String>,
    pub source: String,
    pub reviewed_at: Option<String>,
    pub created_at: String,
}
```

- Table `source_control_artifacts` (project FK cascade, index on `(project_id,
  created_at)`), deleted by `forget`, newest 200 rows retained per project.
- `list_source_control_artifacts(root, limit)` and
  `mark_source_control_artifacts_reviewed(root, Option<&[id]>)`.
- Store mutations for project blueprints, Change Blueprints, schemas, drafts, goals,
  skills and annotations record one artifact row inside the same transaction (scanned
  imports and non-mutating reads do not). Diffs are bounded `--- previous / +++ current`
  line diffs; subtitles derive from the first added line when possible.
- Existing `fnscope_store::GraphChangeEvent`, `GraphFunctionChange`,
  `GraphChangeSummary` are exported from `store::source_control` (facade re-exports at
  crate root); existing ledger behavior is unchanged.

Server route (additive):

- `GET /api/scopes/{id}/source-control?limit=` returns
  `{ events, changes, artifacts, counts: { changedFiles, changedBlueprints, pending, total } }`
  with the same event/change row shapes as `/changes` plus artifact rows.
- `POST /api/scopes/{id}/source-control/review` takes
  `{ artifactIds?: string[], functionIds?: string[], all?: bool }` and returns
  `{ reviewed }`.

UI module `ui/src/source-control` (facade `index.ts`):

- `changeFeed` and Change Blueprint helpers moved; old paths re-export the facade.
- `ProvenanceStrip` adds `SourceControlTrigger` (`data-source-control-trigger`, count
  badge). Clicking toggles the overlay drawer `SourceControlDrawer`
  (`data-source-control-drawer`, backdrop, `Esc`/X close, `Changes`/`History` tabs,
  `CHANGED BLUEPRINTS`, `CHANGED FILES`, scrollable diff viewer, quiet footer).
- `ChangeDiffPopover` keeps `data-change-popover`: bounded vertical/horizontal scroll
  (`overflow-y-auto`, `overflow-x-auto`, slim scrollbar, bottom fade hint), line-number
  gutter, Split/Unified toggle, and an `Open in Source Control` link focused on the
  file. Footer reports `Scrollable Â· 1 of N hunk(s)`.
- Pure `sourceControlModel` groups graph rows by file with A/M/D badges and line counts;
  `diffModel` parses unified/split rows.
- `SourceControlDrawer` has a left-edge resize separator (`data-source-control-resizer`,
  `role="separator"`, ArrowLeft/ArrowRight keyboard resize) persisted as
  `fnscope-source-control-width` in localStorage.
- `sourceControlForFile(response, path)` returns pending/accepted function ids and counts;
  `FileEditorHeader` renders `data-file-source-control-state` (`N unreviewed` / `Accepted`,
  `data-file-source-control-open`, `data-file-source-control-accept`), and
  `fileEditorDecorations` adds `cm-sc-pending-line` / `cm-sc-accepted-line` for changed
  function spans. Accept calls the source-control review route with those function ids.

## 62. Agent terminal control and live visibility (2026-12-29, additive)

This section extends sections 26, 27 and 40 without renaming any route, verb or field.

- `terminal.run` server tool accepts `{ command, sessionId?, timeoutMs?, background?, cwd? }`.
  `cwd` resolves relative paths under the project root and defaults to the root. The result
  keeps the existing `shellId`/`command`/`output` fields and adds `sessionId`, `status`
  (`done|awaiting_input|running`), `tail`, optional `digest`, `exitCode`, `background` and
  `timedOut`.
- With `sessionId`, `terminal.run` writes `command + "\r"` into that existing non-exited PTY
  session and returns its status/tail after a 400 ms quiet window; unknown or exited targets
  return a failed observation. Without `sessionId` it creates one agent command session.
- With `background: true`, `terminal.run` waits at most 350 ms for early output/exit and
  returns while the session stays live in the shared registry; without it, the existing
  exit/timeout loop applies and a timeout returns `status: awaiting_input|running` with
  `timedOut: true` and keeps the session. Oversized output still spills through the same
  cleaned-output fields; raw PTY bytes never enter the model context.
- OpenCode generation denies native `bash` (`permission.bash = "deny"`) in `mcp`, `both` and
  `code` tool modes so shell calls route through the fnscope terminal tools; `cli` mode keeps
  `ask` because MCP is disabled and native bash is the CLI transport. Shared guidance adds
  shell rules (shared terminal, `background`, `sessionId`, `terminal.read/send`, host shell
  syntax); CLI guidance keeps a one-line shell reminder within its 6,800-character budget and
  the Code Mode description stays within its 6,000-character budget.
- UI: a working shell row renders a best-effort live tail from the matched shared PTY
  session (`findLiveShellSession`, 400 ms polling, `data-shell-live-output` /
  `data-shell-live-open`) plus an explicit `Open in terminal` button. The terminal dock
  merges the server session list every 1.5 s while open so new agent tabs appear without
  changing the selected tab or xterm focus; a `Running` pill (`data-shell-running`) marks
  background/timed-out rows whose session is still live. Only the visible PTY tab holds an
  SSE stream; hidden tabs close it and reseed on activation when output changed, keeping the
  browser connection pool available for UI-command fetches/acks. `terminal.send` approval
  previews use the catalog `input` field. No new HTTP route or tool name is introduced.

## 63. Planning Watcher, quoted goal plan links and inbuilt implementation strategies (2026-12-29, schema 34, additive)

This section extends sections 46, 49, 53 and 59 without renaming any existing route, tool or field.

### Schema 34 (additive migration)
- `plan_patches.goal_refs_json TEXT NOT NULL DEFAULT '[]'`.
- `annotations.plan_id TEXT`, `annotations.patch_id TEXT` (optional plan/patch links).
- `change_blueprints.plan_id TEXT`, `patch_id TEXT`, `strategy_id TEXT NOT NULL DEFAULT ''`.
- `project_goal_state.active_strategy_id TEXT NOT NULL DEFAULT 'feature-pipeline'`.
Existing rows load with empty links/default strategy; `forget` behavior is unchanged.

### Goal areas and plan goal quotes (`fnscope_model`)
- `goal_areas(&GoalRecord) -> Vec<GoalArea { id, title, quote }>` deterministically splits
  the approved goal: list/numbered lines if any, else headings if any, else blank-line
  paragraphs; every constraint joins the list; a title-only goal yields one area. Ids are
  `goal_area_<12 hex>` content hashes.
- `GoalRef { quote, areaId? }` deserializes from a string or object. `plan.upsert` patches
  accept `goalRefs: [GoalRef]`; `save_plan` rejects empty quotes and quotes that do not
  appear (whitespace-normalized) in the active goal intent/constraints, and checks an
  optional `areaId` exists and contains the quote. `dependsOn` still validates inside the
  same payload; its error now names the supplied patch ids.
- Blueprint traceability on patches: when the project has at least one stored schema or
  draft, a patch with `status: "done"` must carry non-empty, stored `schemaIds` and/or
  `draftIds`; empty links are rejected with an actionable error naming both fields and
  `blueprint.listSchemas` / `blueprint.listDrafts` (code-first work must rescan with
  `workspace.scanProject` and backfill the scanned ids via `plan.upsert`). When the store
  has zero schemas and zero drafts, done patches are exempt so pure docs/config plans can
  close. `planned` and `in_progress` patches may omit links. `builtin-flow` keeps a
  deterministic `patches-no-blueprint-links` warning backstop for legacy or externally
  modified unlinked done patches.
- `goal.get` and `GET /api/scopes/{id}/goals/{goal_id}` include `areas`; goal context
  injects only the pointer and active strategy id.
- `plan_progress(&GoalRecord, &PlanRecord) -> PlanProgress { donePatches, totalPatches,
  patchPercent, coveredAreas, totalAreas, coveragePercent }` is the shared deterministic
  progress/coverage calculation.

### Built-in watcher profiles
- Two code-owned profiles are seeded idempotently with mode `nudge`, read-only tools,
  persistent sessions and the existing blueprint checks: `builtin-planning`
  (fnscope planning supervisor) and `builtin-flow` (fnscope implementation-flow
  supervisor). `list_watcher_profiles` includes them; delete is rejected; mode and
  thresholds remain editable through the existing profile API/UI; `profile_view` adds
  `builtin: bool`.
- Deterministic planning findings (`builtin-planning`): `planning-goal-missing` (warn),
  `planning-plan-missing` (warn), `planning-plan-stale` (warn when plan.goalRevision !=
  goal.revision), `planning-goal-uncovered:<areaId>` (warn), `planning-patch-no-goalref:<id>`
  (warn), `planning-invalid-goalref:<id>` (warn), `planning-progress` (info, percentages)
  and `planning-goal-coverage` (info). Its read-only LLM wake may add industry-standard and
  novel-feature suggestions as info findings only; info-only findings never escalate.
- Deterministic implementation-flow findings (`builtin-flow`):
  `flow-strategy-unknown` (warn), `flow-plan-missing` (warn for pipeline),
  `flow-change-no-strategy:<id>` (warn), `flow-change-unlinked:<id>` (warn: pipeline needs
  planId+patchId, surgical needs annotationIds or planId/patchId),
  `flow-change-unknown-plan:<id>` / `flow-change-unknown-patch:<id>` (error),
  `flow-task-unknown-plan:<id>` / `flow-task-unknown-patch:<id>` (error),
  `flow-task-unlinked:<id>` (warn for in_progress/completed pipeline tasks),
  `flow-patch-no-work:<id>` (warn for in_progress patch with no linked non-rejected change
  and no open linked task), `flow-annotation-unlinked:<id>` (warn for agent notes),
  `flow-annotation-unknown-plan/patch` (error), `flow-change-strategy-mismatch:<id>` (info)
  and `flow-patch-progress-stale:<patchId>` (info when an applied change's patch is not
  done). Watchers stay read-only and advisory.

### Inbuilt execution strategies and detachable manifests
- `ExecutionStrategy { id, name, description, instructions, kind, watcherMode, workflow,
  builtin }` with two code-owned builtins: `feature-pipeline` (`kind: pipeline`) and
  `surgical-change` (`kind: surgical`). Both are also builtin skills resolved in memory and
  visible through `skill.list`/`skill.get` without list/read materialization.
- Custom manifests load from `<project>/.agents/strategies/*.json` with the same fields;
  invalid ids/names/instructions or id collisions are ignored. Skill adoption skips every
  builtin id including the two strategy skills.
- `project_goal_state.active_strategy_id` defaults to `feature-pipeline`; invalid values
  are rejected atomically by `set_goal_state_with_strategy`/`set_active_strategy`. `GET /api/strategies?scopeId=`
  returns `{ strategies, activeStrategyId }` (without scopeId: builtins + default).
  `PUT /api/scopes/{id}/goal-state` accepts `activeStrategyId`.
  Tools `strategy.list`, `strategy.get`, `strategy.select` expose and switch it; select is
  mutating and denied in plan mode.

### Work links and guarded changes
- Tool `todo_write` and `TaskItem` gain optional `planId`, `patchId`, `goalRef` fields
  (persisted in `TasksUpdated` and shown in the active-task line). OpenCode todo
  conversions preserve links echoed by `fnscope_todo_write` observations.
- `annotation.note` accepts optional `planId`/`patchId`; annotations persist/load both
  links and `Annotation` JSON includes them when present.
- Change Blueprint preview HTTP input and the new tools `change.preview`, `change.list`,
  `change.get` accept/return `planId`, `patchId`, `strategyId`; `change.preview` validates
  hunks through the same `source_control::preview` helper as the HTTP route and never
  writes files. A linked `patchId` requires `planId` and both must exist in the stored
  plan. Apply/promote/resolve authority is unchanged (user route only). `change.preview`
  is mutating; its preview is not applied by agents.
- UI: `PlanTab` shows active implementation strategy selector, plan progress and goal
  coverage percentages, stale goal-revision state and per-patch quoted `goalRefs`;
  `GoalDialog` delegates to `PlanTab`; watcher UI hides delete for builtin profiles and
  understands `builtin`.

## 64. Watcher coordination and durable claims (2027-01-01, schema 38, additive)

- Store schema 38 adds `watcher_claims` (`project_scope_id`, `claim_id`, `intent_key`,
  `kind`, `target_id`, `plan_id`, `action`, `prompt`, `prompt_hash`, `source_watcher_id`,
  `state_fingerprint`, `priority`, `status`, `generation`, countdown/schedule/deadline/
  claim/heartbeat/expiry instants, `turn_id`, `outcome`, created/updated) with a unique
  partial index on active `(project_scope_id, intent_key)` and project/status indexes.
  Existing databases get the table via `schema.sql` `CREATE TABLE IF NOT EXISTS`.
- `fnscope_model` adds `WatcherIntent { key, kind, targetId, planId, action, prompt,
  observed, priority, sourceWatcherId }`, `WatcherFreshness { Fresh | Satisfied(String) |
  Stale(String) }`, `WatcherStateView::{from_context, fingerprint, freshness}`, and
  `watcher_intent(profile_id, finding_keys, next_prompt, context)`. Keys are
  `patch:<plan_id>:<patch_id>`, `goal-coverage:<goal_revision>:<area_id>`,
  `plan:<goal_revision>:<plan_id|finding_key>`, or `freeform:<fnv64(normalized prompt)>`.
  Target inference prefers finding-key suffixes, then prompt patch ids/titles/`patch N`
  ordinals; flow deterministic findings outrank planning suggestions.
- `Store` public methods (additive): `propose_watcher_claim` → `WatcherClaimProposal::
  Proposed | Duplicate`; `schedule_watcher_claim`; `claim_watcher_dispatch` (single
  `dispatching|running` project lease + scheduled/generation checks);
  `mark_watcher_claim_running`; `heartbeat_watcher_claim`; `complete_watcher_claim`
  (done/failed/cancelled/superseded/expired with generation fence);
  `finish_watcher_claim`; `finish_watcher_claims_for_source`;
  `finish_active_watcher_claims`; `expire_all_active_watcher_claims` (startup);
  `list_watcher_claims`; `active_watcher_claim_for_source`.
- Server behavior: after clean final wakes, proposals are ordered by priority; shared
  intents collapse to one claim/owner while sibling watcher receives visible stop
  `deduped`; pre-schedule freshness marks already-done/covered work `satisfied` or changed
  state `stale`; countdown dispatch revalidates freshness before and after the queued
  turn lease, claims the project lease, heartbeats every 5 s, and completes fenced
  outcomes. Halt, human turns/chat, countdown cancel/take-over, manual run, reset,
  disable and restart terminalize active claims; restart records `expired` stops.
  New stop reasons: `deduped`, `satisfied`, `stale`, `claim_lost`, `superseded`,
  `expired` (additive alongside existing reasons).
- `GET /api/scopes/{id}/watcher-board` returns `{ claims, activeCount }` with recent
  claim rows (camelCase). `GET /api/scopes/{id}/watchers` rows gain optional `claim`
  (active claim owned by that watcher). Existing `nextPrompt`, countdown controls,
  manual check/chat, halt veto and turn caps are unchanged.

## 65. OpenCode sidecar idle shutdown (2027-01-01, additive)

Sidecars remain lazily spawned per project scope and per watcher key
(`watcher_scope_key(project_scope_id, watcher_id)` = `{project}#watcher:{watcher}`), but an
unused sidecar is now shut down on an idle timeout. Routes, events, engine-session keys and
`FnGraph`/`InvokeRequest`/`Assistant*` schemas are unchanged.

- Setting: `FNSCOPE_OPENCODE_IDLE_SHUTDOWN_SECS` is a startup-only integer-seconds value
  read once when the manager is built. Default `120`. Value `0` disables idle shutdown
  (sidecars stay alive for the app lifetime as before). Parseable values above `86400`
  clamp to `86400`. Unset, blank, negative, non-numeric and overflowing values fall back
  to the default `120`.
- Leases: every OpenCode turn (main, watcher or subagent) holds an RAII `SidecarLease` for
  the whole sidecar turn; dropping the last lease marks the sidecar idle and arms one
  cancellable timer for the configured timeout. Any active lease blocks shutdown.
- Fencing: each pooled entry carries a monotonic sidecar generation and an idle epoch. A
  timer callback re-locks the pool and shuts down only when the timeout is enabled, no
  lease is active, generation and epoch still match and the idle duration has elapsed.
  Re-acquiring cancels the timer and bumps the epoch; respawning or replacing assigns a new
  generation, so stale timers are no-ops. Config/provider/tool-policy changes still
  replace old sidecars immediately on the next ensure.
- Shutdown effect: terminate the sidecar process tree (on Windows `taskkill /PID <pid> /T
  /F` covers the `.cmd` wrapper and its Node/Bun descendants) and remove the per-key temp
  directory (`<temp>/fnscope-opencode/<sanitized-key>/` with `opencode.json`,
  `opencode.log` and trace log). The next use lazily respawns a sidecar and reuses the
  existing durable engine-session mapping; pending watcher countdowns/wakes need no
  sidecar until their next turn.
- Lifecycle ownership: `cleanup_project(project_scope_id)` removes the main key and all
  `{project_scope_id}#watcher:*` sidecars, cancels their timers, terminates processes and
  removes their temp directory/state. `shutdown_all()` drains every sidecar and timer,
  joins timer threads and removes the temp root; dropping the manager/pool does the same
  cleanly. `prune_stale` keeps its existing age-based stale-directory sweep. A sidecar
  whose process exited is replaced on the next ensure; terminating/dropping is idempotent.
- Internal black-box module `fnscope_server::agent::opencode_lifecycle` (crate-private;
  callers use only the facade):

```rust
pub(crate) const IDLE_SHUTDOWN_ENV: &str = "FNSCOPE_OPENCODE_IDLE_SHUTDOWN_SECS";
pub(crate) const DEFAULT_IDLE_SHUTDOWN_SECS: u64 = 120;
pub(crate) const MAX_IDLE_SHUTDOWN_SECS: u64 = 86_400;
pub(crate) struct IdleShutdownPolicy { /* timeout: Option<Duration> */ }
impl IdleShutdownPolicy {
    pub(crate) const fn disabled() -> Self;
    pub(crate) fn from_secs(secs: u64) -> Self;
    pub(crate) fn from_raw(raw: Option<&str>) -> Self;
    pub(crate) fn from_env() -> Self;
    pub(crate) fn timeout(&self) -> Option<Duration>;
    pub(crate) fn is_enabled(&self) -> bool;
}
pub(crate) struct IdleObservation { /* timeout, idle_for, active_leases, generations, epochs */ }
pub(crate) enum IdleDecision { KeepWaiting, Reap }
pub(crate) fn idle_reap_decision(&IdleObservation) -> IdleDecision;
pub(crate) trait IdleSidecar {
    fn shutdown_idle(&self);
    fn release_temp_ownership(&self) {}
}
pub(crate) struct SidecarPool<S: IdleSidecar> { /* private pool state */ }
impl<S: IdleSidecar> SidecarPool<S> {
    pub(crate) fn from_env() -> Self;
    pub(crate) fn with_policy(policy: IdleShutdownPolicy) -> Self;
    pub(crate) fn disabled() -> Self;
    pub(crate) fn with_parts(
        policy: IdleShutdownPolicy,
        clock: Arc<dyn SidecarClock>,
        scheduler: Box<dyn TimerScheduler>,
    ) -> Self;
    pub(crate) fn ensure<E>(
        &self,
        key: &str,
        accept: impl FnOnce(&S) -> bool,
        before_replace: impl FnOnce(&S),
        spawn: impl FnOnce() -> Result<S, E>,
    ) -> Result<SidecarLease<S>, E>;
    pub(crate) fn remove_project(&self, project_scope_id: &str) -> bool;
    pub(crate) fn shutdown(&self);
}
pub(crate) struct SidecarLease<S: IdleSidecar> { /* Deref<Target = S> */ }
impl<S: IdleSidecar> SidecarLease<S> {
    pub(crate) fn reused(&self) -> bool;
}
```

## 66. Detachable implementation strategy manifests, bundled skills and archival (2027-01-01, schema 38, additive)

This section is additive to §46 and §63. Store schema 38 adds `skills.archived INTEGER NOT
NULL DEFAULT 0` and `project_goal_state.active_strategy_explicit INTEGER NOT NULL DEFAULT 0`
(both additive `ALTER`s on older databases). `FnGraph`, `schemaVersion: "1.0.0"`, the
built-in `feature-pipeline` / `surgical-change` strategy ids, legacy `.agents/strategies/*.json`
manifests and all existing routes/fields stay compatible.

### Manifest schema (`.agents/strategy.yaml`)

```rust
pub const STRATEGY_FILE_PATH: &str = ".agents/strategy.yaml";
pub const STRATEGY_SCHEMA_VERSION: u32 = 1;
pub const DEFAULT_STRATEGY_MANIFEST_ID: &str = "default-feature-pipeline";
pub const ROUTE_NEW_FEATURE: &str = "new_feature";
pub const ROUTE_BUG_OR_GAP: &str = "bug_or_gap";
pub const STRATEGY_REQUIRED_DOCS: [&str; 3] = ["GRILL", "PRD-TRD", "IMPL"];

#[serde(deny_unknown_fields)]
pub struct StrategyManifest {
    pub schema_version: u32,            // serde "schemaVersion", must be 1
    pub id: String,                     // safe lowercase slug, not reserved
    pub name: String,                   // non-empty
    pub description: String,            // optional
    pub routes: StrategyRoutes,         // both routes required
    pub supporting_skills: Vec<String>, // unique safe skill slugs
}
pub struct StrategyRoutes { new_feature: StrategyRoute, bug_or_gap: StrategyRoute }
pub struct StrategyRoute {
    pub skill: String,           // required safe skill slug
    pub required_docs: Vec<String>, // only GRILL / PRD-TRD / IMPL, unique
    pub sync_docs: bool,         // serde "sync_docs", default false
}
pub struct StrategyManifestStatus {
    pub source: String,        // "default" | "project"
    pub present: bool,         // `.agents/strategy.yaml` exists
    pub path: Option<String>,  // ".agents/strategy.yaml"
    pub valid: bool,
    pub error: Option<String>,
    pub manifest: Option<StrategyManifest>,
    pub resolved_skills: Vec<StrategySkillBinding>, // {slug,skillId,name,source,available}
    pub missing_skills: Vec<String>,
}
pub struct StrategySaveOutcome { manifest, state, archived_skills, replaced }
pub struct StrategyDetachOutcome { detached, manifest, state, archived_skills }
```

YAML keys are exactly `schemaVersion`, `id`, `name`, `description`, `routes`,
`routes.new_feature`, `routes.bug_or_gap`, `skill`, `required_docs`, `sync_docs`,
`supporting_skills`. Unknown fields, wrong types, missing fields, an unsupported
`schemaVersion`, an unsafe id/slug, invalid/duplicate docs, duplicate supporting skills,
reserved builtin ids (`feature-pipeline`, `surgical-change`, `default-feature-pipeline`) or
route/supporting skills that do not resolve to an active non-archived builtin/project skill
are rejected with a clear validation message. `parse_strategy_manifest`,
`render_strategy_manifest`, `default_strategy_manifest`,
`default_strategy_manifest_status` and `strategy_from_manifest` live in `fnscope-model`
alongside the pure validators.

Selection precedence (effective `GoalState.activeStrategyId`, returned by `goal_state`):
1. Absent manifest: stored strategy id (`feature-pipeline` by default) when known, else the
   default `feature-pipeline`; the built-in default manifest routes apply.
2. Valid project manifest and no explicit user choice: manifest id is auto-active.
3. Valid project manifest and explicit stored choice (via `set_active_strategy` or
   `PUT goal-state {activeStrategyId}`): the explicit builtin/legacy/manifest strategy wins.
4. Invalid project manifest: status reports `valid:false` + `error` (never silently
   disappears); the stored known strategy or default `feature-pipeline` applies, and the
   manifest is never listed as selectable.
5. Saving a manifest activates its id unless another known strategy is explicitly selected;
   detaching removes `.agents/strategy.yaml` and resets active strategy to `feature-pipeline`.

`ExecutionStrategy` gains additive `routes: StrategyRoutes` (omitted when empty),
`supportingSkills: Vec<String>` (omitted when empty) and `source: String`
(`builtin` | `project` | `legacy`). Builtins expose the default manifest routes so default
planning works with zero files. Legacy `.agents/strategies/*.json` entries stay selectable
with `source:"legacy"`; strategies without routes keep the old plan-skill allowance.

### Bundled built-in skills and materialization

`crates/fnscope-model/src/skills/<slug>/` bundles the local anchor content verbatim:
`feature-pipeline/SKILL.md` + `PRD-TRD-FORMAT.md` + `IMPL-FORMAT.md`,
`surgical-change/SKILL.md`, plus every existing local dependency referenced by them:
`agent-notify` (+ `references/*`), `caveman`, `cline-one`, `drift`, `execute-pack`,
`feature-pipeline-review`, `grill-with-docs` (+ `ADR-FORMAT.md`, `CONTEXT-FORMAT.md`),
`handoff`, `opensrc`, `plain-english-first` (+ `QUICK-REFERENCE.md`), `say`,
`situation-awareness`, `speechspark`, `tdd` (+ its five sibling Markdown files). Missing
external skills (`interconnected-simulation`, `git-flow`, `typecheck`, `update-backlog`)
are not invented. `builtin_skills()` returns 20 records (default + 3 tool cookbooks + 16
bundled local skills); `builtin_skill`, `is_builtin_skill_id`, `skill_folder_slug` and
`skill.get` resolve those slugs and stay read-only/protected. `list_skills` / `get_skill`
never materialize builtins: they resolve in memory and leave the project filesystem
untouched. Explicit `materialize_skill(root, skill_id)` writes only the selected skill
(`SKILL.md` plus exact companion files for bundled skills); bundled
`SkillRecord.instructions` equals the exact local Markdown body after frontmatter.
`cleanup_materialized_builtin_skills(root)` removes only files in fnscope-owned builtin
folders whose `.fnscope-owner` digest matches, preserving user-edited, unmarked and
user-added files.

### Archived custom skills

`SkillRecord` gains `archived: bool` (default false). Replacing/detaching a strategy never
hard-deletes custom skills: affected project custom skills referenced by the old manifest
and not referenced by the new manifest (or the default manifest on detach) get a hidden
`.agents/skills/<slug>/.fnscope-archived` marker and `archived=1` in SQLite; files and rows
are preserved. Archived skills are hidden from `list_skills`, `skill.list`, manifest route
validation, `set_goal_state`/goal-state active-skill resolution and `save_plan`; they remain
inspectable through `list_archived_skills`, `get_skill` (id or slug, returns `archived:
true`) and `/api/strategies`/`/api/scopes/{id}/strategy` `archivedSkills`, and can be
explicitly deleted through `delete_skill` / `DELETE /api/scopes/{id}/skills/{skill_id}`
(removing folder/marker/row). Builtin skills can never be archived, edited or deleted.
Archiving the active skill resets `activeSkillId` to `builtin-default`. Removing the marker
on disk unarchives on the next reconcile; editing an archived skill is rejected.

### Plan skill validation

`save_plan` (HTTP `POST /api/scopes/{id}/plans` and tool `plan.upsert`) validates against the
effective active strategy:
- When the active strategy exposes routes or supporting skills (default manifest, builtin
  strategies, valid project manifest), an omitted `skillId` resolves to the `new_feature`
  route skill; an explicit `skillId` must resolve (id or slug) to an active skill listed by
  a route or `supporting_skills`. Errors name the active strategy, allowed skills, routes
  and the `supporting_skills` remedy. No `builtin-default` exemption is granted while rules
  exist.
- Legacy JSON strategies with no routes/supporting skills keep the old behavior (active
  non-archived skill or `builtin-default`).

### Store API (inherent `Store` methods)

`strategy_manifest_status(root)`, `validate_strategy_manifest_yaml(root, yaml)`,
`save_strategy_manifest(root, yaml) -> StrategySaveOutcome`,
`detach_strategy_manifest(root) -> StrategyDetachOutcome`,
`list_archived_skills(root) -> Vec<SkillRecord>`, plus the existing
`list_execution_strategies`, `get_execution_strategy`, `strategy_known`,
`set_active_strategy`, `list_skills`, `get_skill`, `materialize_skill`,
`cleanup_materialized_builtin_skills`, `create_skill`, `update_skill`,
`delete_skill`, `set_goal_state`, `set_goal_state_with_strategy`, `save_plan`,
`goal_state`, `goal_context`. `goal_context` gains optional `strategy` and
`strategy_manifest` and its rendered pointer names `.agents/strategy.yaml`, active routes
(or default fallback / invalid-manifest error), required docs and supporting skills.
`save_strategy_manifest` accepts raw YAML; JSON manifest objects are rendered to
canonical YAML by the HTTP route before calling it.

### HTTP routes (scoped, additive)

- `GET /api/strategies?scopeId=` → `{ strategies, activeStrategyId, manifest, archivedSkills }`
  (without scopeId: builtins with default manifest status, `archivedSkills: []`).
- `GET /api/scopes/{id}/strategy` → `{ manifest, state, archivedSkills }`.
- `PUT /api/scopes/{id}/strategy` accepts raw YAML (`text/yaml`), `{ "yaml": "..." }` or a
  JSON `StrategyManifest` object; validates strictly, writes LF YAML, archives displaced
  custom skills and returns `200 { ok, manifest, state, archivedSkills, replaced }`; invalid
  manifests are `400 { error }` and never written.
- `POST /api/scopes/{id}/strategy/validate` same body; never writes; returns
  `200 { ok:true, manifest: <status> }` (with `valid:false` + `error` for invalid input).
- `DELETE /api/scopes/{id}/strategy` → `200 { ok, detached, manifest, state, archivedSkills }`;
  removes the manifest, archives displaced custom skills and falls back to `feature-pipeline`.
- `GET /api/scopes/{id}/skills/archived` → `{ ok:true, archivedSkills }`.
- Existing `GET /api/scopes/{id}/skills` returns only active skills; `DELETE
  /api/scopes/{id}/skills/{skill_id}` now also explicitly deletes archived custom skills.
- `PUT /api/scopes/{id}/goal-state` accepts builtin ids, manifest ids, legacy JSON ids or
  custom skill ids/slugs for `activeSkillId`; archived skills are rejected.

### Tools, watchers and UI

- `strategy.list` returns `{ strategies, activeStrategyId, manifest, archivedSkills }`;
  `strategy.get` returns `{ strategy, manifest }` (routes/supportingSkills/source on the
  strategy); `strategy.select` returns `{ state, strategy, manifest }`. `skill.get` accepts
  custom slugs; `skill.list`/plan-mode policy hide archived skills from active listing
  while `skill.get` can inspect them.
- Shared guidance and goal context name `.agents/strategy.yaml`, active routes, required
  docs (GRILL/PRD-TRD/IMPL) and supporting skills. Flow watcher instructions/errors reference
  `.agents/strategy.yaml` and the default routes; manifest strategies use `kind:"pipeline"`
  so existing flow checks keep working.
- UI: `PlanTab` shows route requirements (`new_feature`/`bug_or_gap`, required docs, sync
  docs), hosts the focused `StrategyPanel`, and its "Ask assistant to plan" action selects the
  `new_feature` route skill via `PUT goal-state {activeSkillId}` before opening the assistant.
  `StrategyPanel` exposes active strategy selection, manifest id/name/description/routes/
  validation errors, supporting-skill availability, detach, and archived-skill inspect/delete.
  The old in-app manifest form was removed (2027-01-02, D-153): when `.agents/strategy.yaml`
  is absent, **Add manifest** auto-creates a valid starter manifest through
  `PUT /api/scopes/{id}/strategy` (`saveStrategyManifest`) and opens `.agents/strategy.yaml`
  in the file editor via `openFileAt`; when present, **Edit manifest** opens that same file
  directly. Pure normalizers/helpers live in `ui/src/goals/strategies.ts` + `strategyApi.ts`.

### Verification note

The feature pack is `docs/features/detachable-implementation-strategy/` and drift entry
D-145 records this additive contract. Orchestrator gates (fmt, Rust workspace tests, UI
build/tests, modularity, culture, three-surface check) run after implementation; see
`VERIFY-detachable-implementation-strategy.md`.

## 67. Detached window menus, shared status bar and global shortcuts (2027-01-01, additive)

- Desktop menu lifecycle (supersedes the app-wide attachment detail in §56): on Windows/Linux
  `native_menu::build` is attached to the `main` window only (`window.set_menu(menu)`), so
  detached panel/API windows never inherit File/Edit/View; `create_panel_window` also calls
  `remove_menu` on non-macOS. macOS keeps the conventional global NSApp menu via
  `app.set_menu(menu)` shared by every window (Tauri cannot attach/remove menus per window there;
  documented caveat). `MENU_COMMAND_IDS` / frontend `NATIVE_MENU_COMMAND_IDS` add
  `toggle-source-control`, `toggle-live-operator`, `open-api-workspace`, `open-workspace`,
  `toggle-theme` (26 ids total), mapped to real events/actions; View accelerators are
  `CmdOrCtrl+Shift+G/H/W/P/T` (`H` for Live Operator; `O` stays Open File).
- Destroying any `fnscope-panel-*` native window emits `fnscope-panel-closed` with the suffix
  after the prefix (`assistant`, `inspector`, `terminal`, `api-workbench`) so both panel docking
  and detached switcher tabs clear immediately. `list_panel_windows` and `focus_panel_window`
  remain the native list/focus contract.
- Workspace BroadcastChannel message union adds `{ type: 'detached-windows', open: string[] }`
  normalized to catalog order (`assistant`, `inspector`, `api-workbench`, `terminal`); invalid
  arrays or non-string entries are dropped by `normalizeWorkspaceMessage`. The main shell still
  ignores this message for snapshot state.
- Detached window catalog (UI): ids `assistant | inspector | api-workbench | terminal`, labels
  `fnscope-panel-{assistant,inspector,terminal}` and `fnscope-panel-api-workbench`, titles
  `Assistant`, `Inspector`, `API Workspace`, `Terminal`. `DetachedWindowStatusBar` renders the
  shared minimal footer in every detached window (`data-detached-status-bar`,
  `data-detached-window`, `data-detached-workspace`, `data-detached-window-title`,
  `data-detached-window-switcher`, `data-detached-window-tab`, `data-shortcut-keys`): compact
  Local-only/workspace identity, optional API request/verdict detail, and clickable focus tabs
  for every other open detached window (current excluded). Main keeps the full `ProvenanceStrip`.
  Browser lanes have no native windows and show no tabs without failing.
- Shortcut catalog additions (`SHORTCUT_CATALOG`, group `Windows` for the last four):
  `source-control` `Mod+Shift+G`, `live-operator` `Mod+Shift+H`, `api-workspace` `Mod+Shift+W`,
  `workspace` `Mod+Shift+P`, `theme` `Mod+Shift+T`, `window-assistant` `Mod+Alt+1`,
  `window-inspector` `Mod+Alt+2`, `window-api-workspace` `Mod+Alt+3`, `window-terminal`
  `Mod+Alt+4`. `GlobalShortcutHost` is mounted in `ThemeProvider` (main, panel and API windows),
  uses a capture-phase keydown listener, dispatches action events/theme/live-operator/focus via
  `focus_panel_window`, and suppresses typing targets and `role="dialog" aria-modal="true"`
  modals. Focus shortcuts are no-ops when the target is closed or current; they never create
  windows. Hints use `shortcutTitle`/`shortcutLabel` (Cmd/Option/Shift on macOS).

## 68. Wave 1 orchestrator contracts: Project Conductor naming, recovery, clock ledger and engine parity (2027-01-02, schema 39, additive)

### Naming and mode lock

- **Global Orchestrator** is reserved for the system-wide coordinator (not implemented yet).
  The per-project main assistant conversation is **Project Conductor** (also "Main Assistant");
  legacy internal identifiers (`orchestrator_tools`, `OrchestratorCards`, etc.) remain code names
  only. Main `agent_sessions` rows use label `Project Conductor`.
- Turn modes are `plan | build` only. `agent/mode.rs` normalizes anything else to `build`;
  legacy archived `agent_scopes.mode = "orchestrator"` is read as `build` by the compaction event
  scaffold. Shared guidance names the per-project conductor rules as
  `Project Conductor rules`.

### Recovery: no automatic resume on startup (schema 39 unchanged for turns)

- Startup never auto-resumes suspended turns. `TurnController::new` still parks dangling
  queued/running turns as `suspended` with a `durability_journal` checkpoint, and
  `GET /api/scopes/{id}/turns/suspended` lists them with `checkpointSummary` and `resumeMode`.
  Resume and Discard remain explicit (`POST .../turns/{turn_id}/resume`,
  `POST .../turns/{turn_id}/discard` + UI recovery cards).
- Bounded in-process OpenCode sidecar retry remains for a live turn only
  (`MAX_SIDECAR_RETRY_ATTEMPTS = 3`, `RESUME_JOURNAL_KIND`); if the process exits before the
  retry finishes, the next startup leaves the turn `suspended` for explicit user action.

### Clock and work-receipt ledger (schema 39)

- `session_waits` and `ask_user_questions` gain `owner_key TEXT NOT NULL DEFAULT 'main'`
  (backfilled from the owning `assistant_sessions.owner_key`; unknown fixtures default `main`).
  Existing `assistant_session_id` remains the target session id. Wait/question tool payloads and
  list routes are additive with `sessionId` and `ownerKey`.
- New append-only `work_receipts` table:
  `id TEXT PRIMARY KEY, project_scope_id TEXT NOT NULL DEFAULT '', kind TEXT NOT NULL,
  actor TEXT, summary TEXT NOT NULL DEFAULT '', payload_json TEXT NOT NULL DEFAULT '{}',
  created_at TEXT NOT NULL`, indexed by `(project_scope_id, kind, created_at DESC)`.
  Accepted kinds: `last_edit`, `last_test_pass`, `last_watcher_nudge`, `last_user_input`,
  `last_worker_run`; empty `project_scope_id` (`GLOBAL_SCOPE_KEY`) means global.
- New `cadence_counters(scope_key TEXT NOT NULL, counter_key TEXT NOT NULL, value INTEGER NOT
  NULL DEFAULT 0, updated_at TEXT NOT NULL, PRIMARY KEY(scope_key, counter_key))`.
  `append_work_receipt` increments `receipts.total` and `receipts.<kind>` for the scope and
  globally; `increment_cadence_counter`/`get_cadence_counter`/`list_cadence_counters` expose
  general budget counters.
- Store API (additive):
  - constants `GLOBAL_SCOPE_KEY`, `RECEIPT_LAST_EDIT`, `RECEIPT_LAST_TEST_PASS`,
    `RECEIPT_LAST_WATCHER_NUDGE`, `RECEIPT_LAST_USER_INPUT`, `RECEIPT_LAST_WORKER_RUN`,
    `WORK_RECEIPT_KINDS`;
  - structs `WorkReceipt`, `CadenceCounter`, `ReceiptDelta`, `ClockSnapshot` (camelCase JSON);
  - `append_work_receipt(project_scope_id, kind, actor, summary, payload)`;
  - `list_work_receipts(project_scope_id: Option<&str>, kind: Option<&str>, limit)` (newest
    first, limit clamped 1..=500);
  - `clock_snapshot_at(project_scope_id, now)` / `clock_snapshot(project_scope_id)` (read-only):
    `now`, `localTime`, `timezoneOffset`, `scopeKey`, latest receipt per kind with
    `ageSeconds`, scope `counters` and global `globalCounters`.
- `Store::forget` deletes project `work_receipts` and `cadence_counters` for both canonical and
  derived scope keys; global rows remain.
- Hooks: human Project Conductor input writes `last_user_input`; `workspace.write_file` and
  `workspace.patch_file` write `last_edit`; watcher nudge/continue verdicts write
  `last_watcher_nudge`; durable worker runs write `last_worker_run`; passing test-like terminal
  commands (`cargo test`, `npm test`, `pytest`, etc.) write `last_test_pass`.
- Read-only prompt section: `assistant_context` adds a low-priority `clock` section with the
  local/UTC time, latest receipt ages/summaries and counters (no receipt payloads).
- Model tool `clock.get` (read-only; added to core discovery and plan-mode allowlist) returns the
  same snapshot for the active project; prompt assembly footer uses `Project Conductor rules`
  derived from the advertised tools, and static prompts include the shared runtime rules.

### Engine capability and image parity

- `EngineCapabilities.subagents` matches exposed tools: built-in and OpenCode are `true`;
  external adapters keep their manifest declaration. Built-in Project Conductor turns advertise
  `agent.spawn/send/inspect/compact/close`; OpenCode uses native `task`; external adapters that
  declare `subagents: true` use their own native delegation. fnscope does not expose durable
  `agent.spawn` through the MCP bridge to external engines; the parity contract is guidance and
  capability reporting only in Wave 1 (durable external child rows remain future work).
- `agent/guidance.rs` adds `SubagentMode::{None, FnscopeTools, Native}`,
  `conductor_rules(SubagentMode)`, `shared_rules()` and
  `native_guidance_for_engine(mode, subagent_mode, tool_mode)`. Built-in prompt assembly emits
  shared + conductor rules from the actual advertised tool set; OpenCode passes `Native`;
  external adapters pass `Native` only when the manifest declares `subagents`.
- Images are enforced against engine capability before archiving:
  `assistant_entry::image_engine_error` rejects an image with HTTP 400 when the active engine
  descriptor has `capabilities.images = false` (OpenCode rejects; external adapters must opt in
  through the manifest; built-in keeps its configured vision-model check). External NDJSON
  `fnscope-agent-v1` turn requests gain an `"image"` field (data URL or null) for adapters that
  declare `images: true`. Built-in remains the only engine with default vision support.

### Tests and verification

Feature pack: `docs/features/orchestrator-wave1/` (GRILL, PRD-TRD, IMPL). Drift entries D-150
through D-152 record the resolved conflicts; verification commands and outputs are recorded in
`docs/features/orchestrator-wave1/VERIFY-orchestrator-wave1.md` after the local gates run.

## 69. Persistent daemon, token auth and client attach (Wave 2)

Additive crate and HTTP surface; existing `WorkspaceConfig`, workspace routes and
schema 39 stay unchanged.

### `fnscope-daemon` public library API

- `DaemonConfig { db_path, bind, discovery_path, token_path, lock_path, log_path }` with
  `for_db(db: Option<&Path>, bind: SocketAddr) -> DaemonConfig` and
  `default_loopback() -> DaemonConfig`. The default store uses `daemon.json`,
  `daemon.token`, `daemon.lock`, `daemon.log` beside `fnscope_store::default_path()`;
  explicit stores use `<db-file>.daemon.json|token|lock|log`. Token files are 0600 on Unix.
- `DaemonDiscovery { port, pid, version, startedAt, schema, tokenFile, db, uiHash }`
  (camelCase JSON) written atomically beside the store. `probe_health(port)` parses the
  bounded `/api/health` probe.
- `DaemonRuntime::start(config) -> DaemonStart::{Running, AlreadyRunning}` validates an
  existing discovery record (version, schema, UI hash, pid and authenticated status), reuses
  a healthy instance, replaces stale discovery/lock state, runs
  `Store::interrupt_dangling_turns`, starts `WorkspaceServer` with the per-install token and
  publishes discovery. `shutdown()` stops the server/sidecars, removes discovery and releases
  the lock; `run_until_signal` waits for Ctrl+C/SIGTERM.
- `DaemonClient::{attach, ensure}` returns `AttachedDaemon { discovery, token }` with
  `base_url()`, `browser_url()` (`?token=<token>`), `bearer_header()`, `request_json` and
  `refresh_workspace()`. `discover_token_for_port(port, db)` lets CLI forwarding reuse the
  daemon token without changing `server.json`.
- `ServiceAction::{Install, Uninstall, Start, Stop, Restart, Status, Logs, Doctor}`,
  `ServiceSpec { config, program, prefix_args }` and `ServiceInstaller` with Linux/WSL
  systemd-user/XDG, Windows Task Scheduler and macOS LaunchAgent adapters.
- `DaemonSupervisor` tracks child process trees and exposes bounded restart backoff.

### HTTP and CLI surface

- `GET /api/health` gains additive `pid`, `schema` and `uptimeMs` fields.
- `GET /api/daemon/status` (authenticated) returns
  `{ ok, daemon, pid, version, schema, uptimeMs, bind, authRequired, activeTurns,
  watcherClaims, opencode: { available, runtime } }`.
- When a daemon token is active, `/api/health` and static shell assets stay readable;
  every other `/api/*` route requires `Authorization: Bearer <token>`, `X-Fnscope-Token`,
  the `fnscope_token` cookie or a matching `?token=` value. A matching token on `GET /`
  sets `fnscope_token=<token>; Path=/; HttpOnly; SameSite=Strict`. Host/Origin/site checks
  run before auth. Embedded servers start tokenless.
- `fnscope daemon run [--foreground] [--db FILE] [--host HOST] [--port PORT]` runs the
  daemon in-process. `fnscope service install|uninstall|start|stop|restart|status [--json]|
  logs [--lines N]|doctor [--json]` drives the service façade; each action accepts `--db`.
- `fnscope open` attaches/reuses the daemon by default, refreshes its scopes and opens the
  tokenized browser URL; `--foreground`/`FNSCOPE_EMBEDDED=1` keep the single-process server.
  The Tauri desktop attaches to a discoverable daemon with `?bridge=sse` (HTTP
  acknowledgement) unless `--embedded`/`FNSCOPE_EMBEDDED` is set.

## 70. Global vs workspace skill resolution (Wave 3, schema 40)

Additive store/HTTP/UI surface; project `.agents/skills/<slug>/SKILL.md` ownership and schema 39
fields stay unchanged.

### Store (schema 40)

- New `global_skills(id TEXT PRIMARY KEY, name TEXT NOT NULL, description TEXT NOT NULL DEFAULT '',
  instructions TEXT NOT NULL, source_project_root TEXT NOT NULL DEFAULT '',
  source_skill_id TEXT NOT NULL DEFAULT '', created_at TEXT NOT NULL, updated_at TEXT NOT NULL)`
  and `skill_promotions(id TEXT PRIMARY KEY, project_root TEXT NOT NULL,
  source_skill_id TEXT NOT NULL, name TEXT NOT NULL, description TEXT NOT NULL DEFAULT '',
  instructions TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'proposed', created_at TEXT NOT NULL,
  resolved_at TEXT, resolved_global_skill_id TEXT)`. `STORE_SCHEMA_VERSION = 40`.
- Global skill files materialize at `<store-parent>/skills/<slug>/SKILL.md`; disk edits/added
  folders reconcile into rows and deleted folders prune. `Store::{global_skills_dir,
  list_global_skills, get_global_skill, create_global_skill, update_global_skill,
  delete_global_skill, reconcile_global_skill_files}` expose CRUD; built-in and `fnscope-*` names
  are reserved; ids are `gskill_<hex>`.
- Store types (camelCase JSON): `EffectiveSkill { ...SkillRecord, source: "builtin"|"global"|
  "project", shadows: string[], sourceProjectRoot?, sourceSkillId? }`,
  `SkillConflict { slug, winnerSource, winnerId, shadowedSource, shadowedId }`,
  `EffectiveSkills { skills, conflicts }`, `SkillPromotion { id, projectRoot, sourceSkillId, name,
  description, instructions, status, createdAt, resolvedAt?, resolvedGlobalSkillId? }`.
- `Store::effective_skills(root)` merges by folder slug with precedence project > global >
  built-in; project shadows same-slug global and records a conflict, winner once. `list_skills`
  and `get_skill` include globals, active-skill resolution accepts a global id, and strategy
  manifest skill bindings resolve global slugs with `source: "global"`.
- Promotion gate: `propose_skill_promotion(root, skill_id)` snapshots an active project skill into
  a `proposed` row (idempotent while pending); `approve_skill_promotion(id)` creates/updates the
  global skill with `source_project_root`/`source_skill_id` provenance and rejects a different-
  source same-name/slug conflict; `reject_skill_promotion(id)` marks `rejected` without writes;
  `list_skill_promotions(status)`/`get_skill_promotion(id)` read proposals. No agent tool approves.

### HTTP and UI surface

- `GET/POST /api/skills/global`, `PUT/DELETE /api/skills/global/{id}` (global skill CRUD).
- `GET /api/skill-promotions?status=`, `POST /api/scopes/{id}/skills/{skill_id}/promote`,
  `POST /api/skill-promotions/{promotion_id}/approve|reject`.
- `GET /api/scopes/{id}/effective-skills` returns `{ skills: EffectiveSkill[], conflicts:
  SkillConflict[] }` and powers the Plan-tab `GlobalSkillsPanel` (source badges, conflict warnings,
  Promote on project skills, pending Approve/Reject).

## 71. Worker registry, concurrency leases and per-worker skill mix (Wave 4, schema 41)

Additive worker store/HTTP/tool surface; `agent_sessions` stays unchanged.

### Store (schema 41)

- `worker_profiles(id PK, name, description, instructions, subagent_type, model, thinking,
  skills_json, allowed_tools_json, max_concurrent, builtin, created_at, updated_at)`. Built-ins
  `builtin-review`, `builtin-implement`, `builtin-research` seed once; aliases `review`,
  `implement`, `research` resolve them; custom profiles use `wprof_<hex>` and `max_concurrent`
  clamps 1..16; built-ins are read-only/deletion-protected.
- `worker_assignments(session_id PK, project_scope_id, profile_id, profile_instructions,
  profile_allowed_tools_json, skills_json, lease_key, paused, status, turns_started,
  turns_completed, failures, last_error, last_run_at, created_at, updated_at)` snapshots the
  worker role, allowed tools and `WorkerSkillSnapshot { id, name, source, instructions }[]`.
- `worker_leases(session_id PK, project_scope_id, lease_key, acquired_at, expires_at, released_at)`
  enforces active worker concurrency (`acquire_worker_lease` refuses at max, releases on idle/exit/
  close/pause/startup; `release_all_worker_leases` on suspend).
- Store API: `WorkerProfile`/`WorkerAssignment`/`WorkerLease`/`WorkerSkillSnapshot`,
  `seed_builtin_worker_profiles`, `list/get/create/update/delete_worker_profile`,
  `create/get/list_worker_assignment`, `set_worker_paused`, `worker_is_paused`,
  `begin_worker_turn`, `finish_worker_turn`, `set_worker_assignment_status`,
  `acquire/active/release/release_all/count_active_worker_lease(s)`. Default cap
  `DEFAULT_MAX_CONCURRENT_WORKERS = 4`.

### Tools and HTTP

- `agent.spawn` adds optional `profile` and `skills` (ids/slugs). Profile supplies default
  subagentType/model/thinking/instructions/allowedTools/skills; call args override model/thinking/
  subagentType/skills. Skills resolve via Wave 3 `effective_skills` (builtin < global < project)
  and unknown refs fail before queueing. Response adds `profileId`, `skills`, `maxConcurrent`,
  `leaseKey`; the worker loop appends profile instructions + skill mix to context and passes the
  profile allowed-tools allowlist.
- `agent.inspect` adds `assignment` (assignment row with scorecard); new `agent.pause` and
  `agent.resume` control workers and leases. Supervised workers may spawn nested sub-agents (the
  child-scope dot guard is removed). Worker loop records turn start/finish/failure/error counters.
- HTTP: `GET/POST /api/worker-profiles`, `PUT/DELETE /api/worker-profiles/{id}`,
  `GET /api/scopes/{id}/workers` (assignment + session status + scorecard).

## 72. Watcher cadence and budget enforcement (Wave 5)

Uses the Wave 1 receipt/cadence ledger (no new schema table).

- `watchers::WatcherBudgetPolicy { max_runs_per_hour, min_interval_seconds,
  global_max_runs_per_hour }` defaults `20 / 30 / 60`, env overrides
  `FNSCOPE_WATCHER_MAX_RUNS_PER_HOUR`, `FNSCOPE_WATCHER_MIN_INTERVAL_SECS`,
  `FNSCOPE_WATCHER_GLOBAL_MAX_RUNS_PER_HOUR` clamped to valid bounds; `AppState.watcher_budget`
  captures the resolved policy once at startup.
- `check_watcher_budget(store, scope_key, watcher_id, policy, now)` counts rolling-hour
  `last_watcher_nudge` receipts per project root and globally and checks each watcher's latest
  receipt age; returns `Allowed` or `Denied { key: "watcher-budget", title, rationale }`.
- `run_watcher_wake` enforces the policy before acquiring a turn lease for automatic triggers;
  denial records a fail-closed `watcher-budget` blocked finding (no model call, no lease). Allowed
  wakes increment cadence counters `watcher.runs` (project root + global scope); blocked wakes
  increment `watcher.blocked` (project root + global). Manual `Run check now` bypasses caps but
  counts as allowed; human watcher chat is untouched.

## 73. Era B host-capability consent boundary (Wave 6, schema 42)

Policy/audit seam only; OS host execution remains `NOT PRESENT`.

- Schema 42 adds `host_capability_policy(id INTEGER PRIMARY KEY CHECK (id = 1), default_consent,
  allow_apps_json, deny_apps_json, screen_capture, input_injection, accessibility, kill_switch,
  updated_at)` and `host_capability_audit(id PK, capability, app_id, decision, reason, created_at)`.
- `HostCapabilityPolicy { defaultConsent: "deny"|"allow", allowApps, denyApps, screenCapture,
  inputInjection, accessibility, killSwitch, updatedAt }`: default deny, capabilities off, kill
  switch off; pattern lists normalized lower-case/trimmed/deduplicated (max 128 chars, 256 entries).
- `Store::{get_host_capability_policy, set_host_capability_policy, authorize_host_capability,
  list_host_capability_audit}`. Capability names accept `screen_capture|input_injection|
  accessibility` (plus camel/kebab/aliases). Matching precedence: kill switch > capability flag >
  deny list > allow list when non-empty > `defaultConsent`; exact or trailing `*` prefix match.
  Every authorization inserts an audit row and returns `HostCapabilityAuthorization { allowed,
  capability, appId, reason, auditId, hostExecution: "not_present" }`.
- HTTP: `GET /api/host/capabilities` (era B, capabilities false, `hostExecution: "not_present"`,
  policy), `GET/PUT /api/host/capabilities/policy`, `POST /api/host/capabilities/authorize`
  `{ appId, capability }`, `GET /api/host/capabilities/audit?limit=`. No OS capture, input
  injection or accessibility tool/route executes host actions.

## 74. Independent worker runtime and bounded wait (Wave 7)

Additive worker execution and tool surface; schema stays 42.

- Worker transcript history: each worker turn rebuilds its `history` from prior delivered
  `subagent_messages` rows (excluding the current prompt and queued messages): sender `parent`
  becomes a user `AssistantMessage`, sender `subagent` becomes an assistant `AssistantMessage`.
  Workers no longer start with an empty history or borrow the parent conductor transcript.
- `AssistantBackend::worker_backend(model: Option<&str>, thinking: Option<&str>) ->
  Option<Arc<dyn AssistantBackend>>` defaults to `None`. `OpenAiAssistant` implements an isolated
  retargeted copy applying normalized model/thinking overrides, a fresh session id and its own
  usage slot (preserving base URL/key/agent config); the worker loop calls it with the stored
  session `model`/`thinking` and falls back to `Arc::clone(runtime.backend)` when `None`.
  Non-retargeting/fake/external backends therefore keep sharing the parent backend and the
  override remains recorded on the session/assignment only.
- New sub-agent control tool `agent.wait { sessionId, timeoutSeconds? }` (registered beside
  `agent.spawn/send/inspect/compact/pause/resume/close`): polls until the worker session has left
  `running` and its worker thread is inactive, or until the timeout (default `30` seconds,
  clamped `0..=300`). It performs no model call, does not mutate the queue and writes no durable
  wait row. Payload: `{ sessionId, session, status, timedOut, active, latestReply, replyCount }`.
- Not present in Wave 7: git worktree/branch locks or automatic worktrees, durable worker wait
  rows, and cross-turn parent wake routing.

## 75. System OpenCode and v2 API adapter (2027-01-02, additive)

The OpenCode runtime uses one system-installed `opencode` binary and detects its API instead
of pinning a version. `FnGraph`, `InvokeRequest`, `InvokeResponse`, `Assistant*` HTTP schemas
and existing OpenCode `engine_sessions` keys are unchanged.

- Binary discovery order: `FNSCOPE_OPENCODE_BIN`; `opencode` (or `opencode.exe` /
  `opencode.cmd` on Windows) on `PATH`; then standard system locations (`~/.opencode/bin`,
  `~/.local/bin`, `/usr/local/bin`, `/usr/bin` on Unix; `%APPDATA%/npm` and
  `%LOCALAPPDATA%/Programs/opencode/bin` on Windows). No fnscope-managed pinned copy is
  downloaded, preferred or registered; `cleanup_manager_owned_engines(engines_dir)` removes
  only the legacy manager-owned `<engines_dir>/opencode` subtree. The routes
  `POST /api/agent/engines/opencode/install` and installer functions are removed.
- Spawn: every sidecar uses `opencode serve --stdio` with `OPENCODE_PASSWORD` set to a
  random per-sidecar password and stdin kept open. The server prints
  `{"url":"http://127.0.0.1:<port>"}` on stdout; the process tree is terminated on release
  or startup failure (closing stdin first for a clean exit, then bounded wait + tree kill)
  and the entire per-scope temp directory is removed on any spawn/health failure.
- Auth/API detection: `/api/info` is probed with HTTP Basic auth (username `opencode`,
  password from `OPENCODE_PASSWORD`). A 200 JSON `ServerInfo` selects v2 and records its
  actual `version`; `ApiVersion::V1` remains a legacy fallback via `/global/health`.
  Unsupported responses fail with an actionable compatibility message naming
  `FNSCOPE_OPENCODE_BIN`. `OpencodeStatus` gains `version: Option<String>`; engine
  descriptors expose that version and `/api/health` adds additive
  `assistant.opencodeVersion`.
- v2 endpoints: `POST/GET /api/session`, `GET /api/session/{id}`,
  `POST /api/session/{id}/agent|model`, `POST /api/session/{id}/prompt`,
  `GET /api/session/{id}/message` (cursor-paged), `GET /api/session/active`,
  `POST /api/session/{id}/interrupt`, `POST /api/session/{id}/permission/{requestID}/reply`
  (`{decision,message?}`), `GET /api/event`, `GET /api/provider` and `GET /api/model`.
  v2 `{info,parts}`-less messages and `{type,data}` events are normalized into the existing
  `TurnState` translator input; `prompt` has no `system` field so fnscope prepends its shared
  guidance to the text. Legacy v1 `/global/health`, `/session/...`, `/event` and
  `/permission/{id}/reply` paths remain supported as fallback.
- Generated config v2 schema: `automations: false`, `permissions` ruleset array
  (`{action,resource,effect}` with canonical actions `shell`/`edit`/`webfetch`/`subagent` and
  one `ask` rule per mutating catalog tool), `mcp.servers.fnscope` remote server (omitted in
  `cli` mode), and `providers.fnscope` with
  `package: "aisdk:@ai-sdk/openai-compatible"`, `settings.{baseURL,apiKey}` (env
  substitution) and `model: "fnscope/<model>"`.
- UI/status: AI Settings shows the detected system binary path and actual version (from the
  engine descriptor/`opencodeVersion`) and has no pinned-engine install action; the Agent
  catalog marks OpenCode `installKind: "system"`.
- Origin/drift: feature pack `docs/features/opencode-sidecar` updated; drift entry D-161
  records the resolution.
## 75. Terminal session lifecycle, auto-reap and explicit close (2027-01-02, additive)

This section extends sections 23, 26, 27 and 62 without renaming any existing route, tool or
field.

- `terminal::lifecycle::LifecyclePolicy { agent_exited_ttl, user_exited_ttl, sweep_interval }`
  defaults to 5 s, 300 s and 200 ms. `SessionRegistry::new()` uses the defaults;
  `SessionRegistry::with_policy(policy)` accepts custom timing. A background reaper plus lazy
  pruning on `create`/`list`/`get` removes exited sessions past their owner TTL; live shells are
  never TTL-reaped.
- `SessionRegistry::create` evicts the exited session with the earliest start time when the 32
  session cap is reached, kills it outside the registry lock and inserts the new session; if all
  sessions are live the existing `too many terminal sessions (limit 32); close one first` error is
  returned. One-off agent command sessions created by `terminal.run` set a 1.2 s post-exit grace
  (`Session::set_retire_grace`) so their result is delivered before retirement.
- `SessionRegistry` adds `remove_for_project(scope_id, root) -> usize` (matches bound scope id or
  canonical cwd at/under the project root), `shutdown_all() -> usize` (kills all sessions and
  clears the map), and a `Drop` fallback that calls `shutdown_all`. `WorkspaceServer::shutdown`
  calls `shutdown_all`; successful `DELETE /api/scopes/{id}` calls `remove_for_project`. Unix
  teardown kills the PTY process group and waits briefly; Windows runs `taskkill /PID <pid> /T /F`
  before killing and waiting the child.
- New server-owned mutating tool `terminal.close { sessionId: string }` (catalog, built-in/MCP/Code
  Mode registries; not in plan or annotation catalogs) kills and removes one session and returns
  `{ ok: true, sessionId, closed: true, owner, status }`. Missing/unknown ids fail. Build/limited
  policy asks and full access allows (destructive shell deny rules still apply to run/send); plan
  and read-only deny it; watcher mutating lists lock it; OpenCode derives an ask rule and guidance
  names `terminal.close`; Code Mode renders `fnscope.terminal.close({sessionId:str}) [mut]`. The
  section 23 allowlist extends to `terminal.close`. Code Mode's filesystem-mutation classifier
  does not treat `terminal.close` as a project file change.
- UI: `mergeTerminalSessions(current, incoming)` treats the server list as authoritative: server
  rows win, unseen incoming sessions append, and current sessions absent from the snapshot are
  dropped so tabs for reaped/evicted sessions disappear on the 1.5 s dock poll; existing 404/gone
  SSE handling still removes a reaped active tab.
## 75. Windows absolute spill paths and bounded spill/temp cleanup (2027-01-02, additive)

Additive containment and lifecycle guarantees; wire JSON, schema and tool names are unchanged.
This supersedes the 24-hour-only startup note in section 54 and the protected-scope exemption in
section 60.

- `contained(root, path)` uses an absolute `path` directly instead of joining it onto the
  canonical root, canonicalizes existing candidates, and compares paths after stripping Windows
  `\\?\` verbatim prefixes (with case-insensitive component comparison on Windows). The exact
  absolute `spillPath` returned by tools therefore works with `workspace.read_file`,
  `workspace.search_file` and `workspace.delete_temp_file`, and absolute project paths work with
  `workspace.list_dir`, `workspace.read_file`, `workspace.search_file` and
  `workspace.write_file`.
- `fnscope_agent::spill` adds:
  ```rust
  pub const SCOPE_CAP_BYTES: u64 = 8 * 1024 * 1024;
  pub const TURN_TTL: Duration = Duration::from_secs(30 * 60);
  pub struct TurnScopeGuard;
  impl TurnScopeGuard { pub fn new(scope_id: impl Into<String>) -> Self; }
  pub fn enforce_scope_cap_at(scope_dir: &Path, max_bytes: u64, protect_file: &Path) -> usize;
  pub fn cleanup_turn(scope_id: &str) -> bool;
  pub fn cleanup_expired(ttl: Duration) -> usize;
  pub fn cleanup_expired_at(root: &Path, now: SystemTime, ttl: Duration) -> usize;
  pub fn sweep_dead_instances() -> usize;
  pub fn sweep_dead_at(root: &Path, alive: impl Fn(u32) -> bool + Copy) -> usize;
  ```
  `write_file` writes a `.owner` pid marker, expires entries older than `TURN_TTL`, trims the
  active scope with `enforce_scope_cap_at` (protecting only the just-written file) and still
  enforces `ROOT_CAP_BYTES` globally. `TurnScopeGuard` removes the turn scope folder on drop in
  built-in, OpenCode and external turns; `cleanup_turn` also forgets the shutdown registry entry.
  `cleanup_stale`/`STALE_AFTER` remain as the legacy age fallback.
- `fnscope_agent::temp_owner` exposes `OWNER_MARKER = ".owner"`, `write_owner`,
  `read_owner_pid`, `process_alive` and `sweep_dead_at(root, max_depth, alive)`. Server startup
  sweeps dead-owner folders under `fnscope-spill`, `fnscope-opencode` and `fnscope-engines`
  before serving, keeping live owners and the age fallback for unmarked folders.
- OpenCode sidecar spawn wraps its per-scope temp directory in `DirCleanupGuard` and disarms it
  only after health succeeds, so every failed spawn/health path removes the whole directory.
  `agent::opencode::prune_stale`/`prune_stale_in` keep their names and delegate to
  `agent::temp_dirs`.
- `agent::trace::TRACE_LOG_CAP_BYTES = 1_048_576`; `Tracer::record` rotates a plain trace log to
  `<name>.1` before a line would push it past the cap. Runner caches `fnscope-rust-target` and
  `fnscope-go-cache` are pruned at startup and after Go/Rust invocations: files older than 7 days
  are removed and oldest remaining files are evicted until the combined cache fits 512 MiB
  (`runner::RUNNER_CACHE_CAP_BYTES`).
## 75. Durability journal redaction and terminal pruning (2027-01-02, additive)

No schema change (stays 42). The durability journal is explicit-recovery data only; prompt-only
fields documented as never archived are not persisted.

- Public `fnscope_server::agent::recovery::RecoveryCheckpoint` is the safe request projection:
  `question`, `fnId`, `mode`, `access`, `agentLoop`, `targetSessionId`, `origin`, `replyToSeq`,
  `replySnippet` (bounded 400 chars), `command`, and bounded `include` ids (max 64, 240 chars
  each; other metadata strings bounded 240). It exposes `RecoveryCheckpoint::from_request`.
  `image`, `activeContext`, `terminalDigest`, `screenSnapshot`, `workbenchContext`,
  `quotedRanges`, `contextRefs`, `focus` and full `history` have no representation.
- `checkpoint_request` writes `{ "schemaVersion": 1, "request": RecoveryCheckpoint,
  "origin": origin }` on the turn lease. `turn_recovery_summary` continues to derive a summary
  from the checkpoint question/origin for active/suspended turns.
- `Store::append_durability_journal` defensively strips prompt-only keys (camelCase and
  snake_case) recursively and replaces strings containing `data:image/` with
  `[redacted-image]`; terminal lifecycle rows are bounded (`DURABILITY_TERMINAL_SUMMARY_CHARS =
  400`, max 16 array items), gain a `summary`, and replace earlier rows for that turn.
- `Store::update_turn_status` and `Store::discard_turn` on terminal statuses (`completed`,
  `failed`, `cancelled`, `interrupted`) delete prior journal rows and write one bounded `status`
  summary row. `suspended` retains its redacted recovery checkpoint.
- Additive store API: `DURABILITY_TERMINAL_SUMMARY_CHARS`,
  `DURABILITY_TERMINAL_RETENTION_HOURS = 24`, `Store::prune_durability_journal()` and
  `Store::prune_durability_journal_before(cutoff_rfc3339)`. `Store::open` runs automatic pruning:
  orphan journal rows (no `turns` row) are deleted, legacy payloads are redacted, terminal turns
  are compacted to one bounded summary, and terminal summaries older than the retention window
  are removed.
## 75. Storage retention, complete cleanup, cancellable waits and page reclaim (issue #186)

Additive store/server behaviour; schema stays 42 with additive indexes only.

- `Store::apply_retention()` / `apply_retention_at(now)` / `apply_retention_with(policy, now)`
  (aliases `prune_storage`, `run_retention`) return `RetentionReport` (camelCase JSON) and bound
  `work_receipts`, terminal `watcher_claims`, terminal `session_waits`/`ask_user_questions`,
  delivered `subagent_messages`, closed `agent_sessions`, terminal `worker_assignments`, released
  `worker_leases`, `host_capability_audit`, stale unreferenced `enrich_cache` rows and old
  `agent_traces`/`agent_events`; oversized old event/trace payloads are replaced with a
  `{"truncated":true,...}` marker. `RetentionPolicy` exposes every age/count limit with bounded
  defaults (30 days/500 receipts per scope, 7 days/100 terminal claims and waits, 30 days/200
  terminal questions, 7 days/200 delivered messages per child, 30 days/200 closed sessions and
  terminal assignments, 30 days/1000 audit rows, 7 days/500 traces, 14 days/2000 events,
  1 day/8192-byte payload cap, 4096-page reclaim budget). `assistant_sessions` and
  `assistant_messages` are never pruned. `Store::open` runs a best-effort sweep after migration.
- `Store::forget` removes every listed project table including `watcher_claims`,
  `worker_assignments`, `worker_leases`, `skill_promotions`, `api_endpoints`, `api_scenarios`,
  `api_auth_profiles`, session bindings/permission rules and both canonical-root and derived
  `project-<hash>` aliases, then reclaims free pages. `DELETE /api/scopes/{id}` also clears
  `RescanCoordinator` scan/channel entries, terminal sessions owned by the scope, wait tasks,
  subagent workers, REPL workers and watcher wake slots.
- `Store::delete_assistant_session_for_owner(scope_id, owner_key)` (watcher reset) deletes all
  derived rows for that session/owner tree: assistant messages/compactions/scopes/events/traces/
  inbox/bindings/permission rules, waits/questions, turns/journal, subagent messages, worker
  assignments/leases, REPL snapshots (`session` or `engine:session` keys), owner/child receipts
  and descendant `agent_sessions`; the server cancels session waits/workers and evicts REPL
  workers. Main-session rows are untouched. Helpers: `assistant_session_ids_for_scope`,
  `repl_snapshot_keys_for_project`.
- Persistent waits: `agent::waits::{notify_wait_created, publish_event, spawn_engine}` keep their
  names; new `{cancel_wait_task, cancel_wait_tasks_for_project, cancel_wait_tasks_for_session,
  cancel_wait_tasks_for_owner}` cancel running wait tasks. Wait route/tool cancellation calls
  `cancel_wait_task`; project removal and watcher reset cancel matching tasks. Command waits
  default to 60s timeout (predicate `timeoutSeconds`/`timeoutMilliseconds` clamped to 10ms..300s)
  and 16 KiB bounded stdout/stderr with 2000-char previews, returning `timedOut`/`*Truncated`
  fields; event/file/timer waits accept a bounded predicate timeout and default to 7 days. Timed
  out waits finish as `expired`, invalid predicates fail closed.
- SQLite pages: new databases set `PRAGMA auto_vacuum=INCREMENTAL` before schema creation.
  `DatabaseSpace` (`pageSize`, `pageCount`, `freelistCount`, `autoVacuum`, `liveBytes`,
  `freeBytes`) is exposed by `Store::database_space()`/`storage_stats()`. `reclaim_pages(max)`
  and `reclaim_all_pages()` run incremental vacuum; `compact_database()`/`reclaim_database()` run
  an explicit one-time `auto_vacuum=INCREMENTAL` + `VACUUM`; `compact_if_needed(min_free_bytes)`
  compacts a legacy non-incremental DB only when free bytes meet the threshold and at least half
  the pages are free. `DEFAULT_COMPACT_MIN_FREE_BYTES = 64 MiB`; startup preflight invokes the
  guarded compaction and the server maintenance loop runs retention + bounded reclaim at startup
  and every 6 hours.

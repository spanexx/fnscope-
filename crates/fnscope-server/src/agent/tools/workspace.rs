//! Server-owned workspace tools: rescan, codegen and live invoke.
//!
//! These own real side effects. Each one goes through the same permission policy
//! as every other tool, so `plan` mode can deny them without special cases.

use crate::agent::process::hide_console;
use crate::agent::workspace_sync::WorkspaceSync;
use crate::runner::{self, RunLimits, RunTarget};
use crate::InvokeMode;
use fnscope_agent::{Tool, ToolCall, ToolResult, ToolSpec};
use fnscope_model::{FnGraph, InvokeRequest};
use fnscope_store::Store;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

/// Scans one project root from disk and replaces its stored graph.
pub(crate) struct ScanTool {
    root: PathBuf,
    store: Arc<Store>,
    cancel: fnscope_agent::CancelToken,
}

impl ScanTool {
    /// Builds the tool for one root and the turn's stop flag.
    pub fn new(
        root: impl Into<PathBuf>,
        store: Arc<Store>,
        cancel: fnscope_agent::CancelToken,
    ) -> Self {
        Self {
            root: root.into(),
            store,
            cancel,
        }
    }
}

impl Tool for ScanTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "workspace.scanProject",
            "Re-parse the project from disk, upsert the graph and schemas, and report the function count.",
            &[("path", "string", false)],
        )
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        if self.cancel.is_cancelled() {
            return ToolResult::failed("the turn was cancelled before the rescan wrote anything");
        }
        if let Some(path) = call.args.get("path").and_then(|value| value.as_str()) {
            let requested = PathBuf::from(path);
            if requested.canonicalize().ok() != self.root.canonicalize().ok() {
                return ToolResult::failed(format!(
                    "path must be the current project root: {}",
                    self.root.display()
                ));
            }
        }
        match crate::agent::tools::filesystem::rescan(&self.root, &self.store) {
            Ok(functions) => ToolResult::done(
                format!("rescanned the project ({functions} functions)"),
                json!({ "functions": functions, "rescan": true }),
            ),
            Err(error) => ToolResult::failed(format!("rescan failed: {error}")),
        }
    }
}

/// Generates files from the stored blueprint, optionally writing them.
pub(crate) struct GenerateTool {
    root: PathBuf,
    store: Arc<Store>,
    cancel: fnscope_agent::CancelToken,
    /// When set, the turn owns the scan and this tool only records the change.
    workspace_sync: Option<Arc<WorkspaceSync>>,
}

impl GenerateTool {
    /// Builds the tool for one root and the turn's stop flag.
    pub fn new(
        root: impl Into<PathBuf>,
        store: Arc<Store>,
        cancel: fnscope_agent::CancelToken,
    ) -> Self {
        Self {
            root: root.into(),
            store,
            cancel,
            workspace_sync: None,
        }
    }

    /// Defers the post-generation graph refresh to the turn's workspace gate.
    pub(crate) fn with_workspace_sync(mut self, sync: Option<Arc<WorkspaceSync>>) -> Self {
        self.workspace_sync = sync;
        self
    }
}

/// Why codegen refused: the neutral language means nothing is configured yet.
fn unsupported_language_message(language: &str) -> String {
    let language = language.trim();
    if language.is_empty() || language.eq_ignore_ascii_case("text") {
        "no project language set; set it in project settings (nothing was written)".to_owned()
    } else {
        format!(
            "codegen has no {language} template; set TypeScript, Python, Rust or Go in project settings (nothing was written)"
        )
    }
}

impl Tool for GenerateTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "workspace.generateCode",
            "Generate files from the blueprint. dryRun defaults to true; false writes and rescans.",
            &[
                ("dryRun", "boolean", false),
                ("overwrite", "boolean", false),
            ],
        )
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        if self.cancel.is_cancelled() {
            return ToolResult::failed("the turn was cancelled before codegen wrote anything");
        }
        let dry_run = call
            .args
            .get("dryRun")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let overwrite = call
            .args
            .get("overwrite")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let snapshot = match self.store.blueprint_snapshot(&self.root) {
            Ok(snapshot) => snapshot,
            Err(error) => {
                return ToolResult::failed(format!("could not load the blueprint: {error}"))
            }
        };
        let input = fnscope_core::GenerateInput {
            root: &self.root,
            blueprint: snapshot.blueprint.as_ref(),
            schemas: &snapshot.schemas,
            drafts: &snapshot.drafts,
            overwrite,
        };
        let mut plan = match fnscope_core::plan_generation(&input) {
            Ok(plan) => plan,
            Err(error) => return ToolResult::failed(format!("could not plan generation: {error}")),
        };
        // A language without a template only renders comments: the files would
        // look generated but still need a full manual rewrite. Refuse before
        // anything is written and name the setting that fixes it.
        if !plan.files.is_empty() && !fnscope_core::codegen::language_is_supported(&plan.language) {
            return ToolResult::failed(unsupported_language_message(&plan.language));
        }
        let blocked = !plan.files.is_empty()
            && plan.created == 0
            && plan.updated == 0
            && plan.blocked == plan.files.len();
        if dry_run || blocked {
            let files: Vec<String> = plan.files.iter().map(|file| file.path.clone()).collect();
            return ToolResult::done(
                format!(
                    "planned {} file(s): {} created, {} updated, {} blocked",
                    plan.files.len(),
                    plan.created,
                    plan.updated,
                    plan.blocked
                ),
                json!({
                    "dryRun": true,
                    "conflict": !dry_run && blocked,
                    "files": files,
                    "created": plan.created,
                    "updated": plan.updated,
                    "blocked": plan.blocked,
                }),
            );
        }
        if self.cancel.is_cancelled() {
            return ToolResult::failed("the turn was cancelled before codegen wrote anything");
        }
        if let Err(error) = fnscope_core::apply_generation(&input, &plan) {
            return ToolResult::failed(format!("could not write generated files: {error}"));
        }
        plan.applied = true;
        let (functions, rescanned) = match self.workspace_sync.as_ref() {
            // One turn-level scan covers every file this generation wrote.
            Some(sync) => {
                sync.note(plan.files.iter().map(|file| file.path.clone()));
                (None, false)
            }
            None => match crate::agent::tools::filesystem::rescan(&self.root, &self.store) {
                Ok(functions) => (Some(functions), true),
                Err(error) => {
                    return ToolResult::failed(format!("wrote files, but rescan failed: {error}"))
                }
            },
        };
        let changes: Vec<Value> = plan
            .files
            .iter()
            .map(|file| {
                let added = file
                    .diff
                    .lines()
                    .filter(|line| line.starts_with('+') && !line.starts_with("+++"))
                    .count();
                let removed = file
                    .diff
                    .lines()
                    .filter(|line| line.starts_with('-') && !line.starts_with("---"))
                    .count();
                json!({
                    "path": file.path,
                    "action": file.action,
                    "linesAdded": added,
                    "linesRemoved": removed,
                    "diff": file.diff,
                })
            })
            .collect();
        let summary = match functions {
            Some(count) => format!(
                "wrote {} file(s) and rescanned ({count} functions)",
                plan.files.len()
            ),
            None => format!(
                "wrote {} file(s) (graph refresh deferred)",
                plan.files.len()
            ),
        };
        ToolResult::done(
            summary,
            json!({
                "dryRun": false,
                "files": plan.files.len(),
                "created": plan.created,
                "updated": plan.updated,
                "functions": functions,
                "rescan": rescanned,
                "changes": changes,
            }),
        )
    }
}

/// Invokes one function, live when a runtime exists, simulated otherwise.
pub(crate) struct InvokeTool {
    root: PathBuf,
    /// When set, a live run's possible file side effects are recorded for the turn.
    workspace_sync: Option<Arc<WorkspaceSync>>,
}

impl InvokeTool {
    /// Builds the tool for one project root.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            workspace_sync: None,
        }
    }

    /// Records a live invoke on the turn's workspace gate.
    pub(crate) fn with_workspace_sync(mut self, sync: Option<Arc<WorkspaceSync>>) -> Self {
        self.workspace_sync = sync;
        self
    }
}

impl Tool for InvokeTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "workspace.invokeFn",
            "Invoke one function, or instantiate a class once and run a stateful method sequence. Uses the installed runtime when present; simulated runs are labelled.",
            &[
                ("fnId", "string", true),
                ("args", "object", false),
                ("className", "string", false),
                ("receiverArgs", "object", false),
                ("live", "boolean", false),
                ("calls", "array", false),
            ],
        )
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let fn_id = call
            .args
            .get("fnId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if fn_id.is_empty() {
            return ToolResult::failed("fnId is required");
        }
        let live_arg = call.args.get("live").and_then(Value::as_bool);
        let calls = match call.args.get("calls") {
            None | Some(Value::Null) => None,
            Some(value) => {
                match serde_json::from_value::<Vec<fnscope_model::InvokeCall>>(value.clone()) {
                    Ok(calls) if calls.is_empty() => {
                        return ToolResult::failed("calls must contain at least one method")
                    }
                    Ok(calls) => Some(calls),
                    Err(error) => return ToolResult::failed(format!("invalid calls: {error}")),
                }
            }
        };
        let graph = match scan_graph(&self.root) {
            Ok(graph) => graph,
            Err(error) => {
                return ToolResult::failed(format!("could not scan the project: {error}"))
            }
        };
        let request = InvokeRequest {
            fn_id: fn_id.to_owned(),
            args: call.args.get("args").cloned().unwrap_or_else(|| json!({})),
            class_name: call
                .args
                .get("className")
                .and_then(Value::as_str)
                .map(str::to_owned),
            receiver_args: call.args.get("receiverArgs").cloned(),
            live: live_arg,
            calls,
        };
        let type_script = is_typescript_target(&graph, fn_id);
        if live_arg == Some(false) {
            return simulated_result(&graph, &request, "SIMULATED (forced)");
        }
        let mode = match detect_mode(&graph, fn_id) {
            Some(mode) => mode,
            None if request.calls.is_some() => {
                return simulated_result(&graph, &request, "SIMULATED (no runtime for sequence)")
            }
            None if live_arg == Some(true) && type_script => {
                return simulated_result(
                    &graph,
                    &request,
                    "SIMULATED (Node without TypeScript type stripping)",
                )
            }
            None if live_arg == Some(true) => {
                return ToolResult::failed(
                    "live execution was requested, but no supported runtime (node, python, go, cargo) is installed",
                )
            }
            None => return simulated_result(&graph, &request, "SIMULATED"),
        };
        if request.calls.is_some() && !matches!(mode, InvokeMode::Node | InvokeMode::Python) {
            return ToolResult::failed(
                "stateful call sequences require a TypeScript, JavaScript or Python class target",
            );
        }
        if type_script && live_arg != Some(false) {
            if let Some(errors) = typescript_errors(&self.root) {
                return ToolResult::failed_with(
                    "npx tsc --noEmit reported errors",
                    json!({
                        "simulated": false,
                        "command": "npx tsc --noEmit",
                        "errors": errors,
                        "checked": ["tsconfig.json"],
                    }),
                );
            }
        }
        let target = match RunTarget::from_graph(&graph, &request, &self.root) {
            Ok(target) => target,
            Err(error) => return ToolResult::failed(error),
        };
        // A live function can touch files as a side effect (even when it later
        // fails), so the turn-level gate owns the refresh instead of this tool.
        if let Some(sync) = self.workspace_sync.as_ref() {
            sync.mark_dirty();
        }
        match runner::invoke(mode, &target, &RunLimits::default(), &self.root) {
            Ok(envelope) => {
                let response = fnscope_model::InvokeResponse::from(envelope);
                let mut value = serde_json::to_value(response).unwrap_or_else(|_| json!({}));
                if let Value::Object(map) = &mut value {
                    map.insert("simulated".to_owned(), Value::Bool(false));
                    map.insert("mode".to_owned(), Value::String(mode_word(mode).to_owned()));
                }
                let output = value
                    .get("data")
                    .cloned()
                    .unwrap_or(Value::Null)
                    .to_string();
                let output = if output.chars().count() > 400 {
                    output.chars().take(400).collect::<String>() + "..."
                } else {
                    output
                };
                let label = request
                    .calls
                    .as_ref()
                    .map(|calls| {
                        calls
                            .iter()
                            .map(|call| call.method.clone())
                            .collect::<Vec<_>>()
                            .join(",")
                    })
                    .unwrap_or_else(|| fn_id.to_owned());
                ToolResult::done(
                    format!("LIVE {} ({}) returned {}", label, mode_word(mode), output),
                    value,
                )
            }
            Err(failure) => {
                let reason = runner::failure_message(mode, &failure);
                if live_arg == Some(true) {
                    return ToolResult::failed(reason);
                }
                simulated_result(&graph, &request, &format!("SIMULATED after {reason}"))
            }
        }
    }
}

/// True when the target file is a TypeScript or JavaScript module.
fn is_typescript_target(graph: &FnGraph, fn_id: &str) -> bool {
    graph
        .functions
        .iter()
        .find(|function| function.id == fn_id)
        .and_then(|function| {
            Path::new(&function.file_path)
                .extension()
                .and_then(|value| value.to_str())
        })
        .is_some_and(|extension| matches!(extension, "ts" | "tsx" | "js" | "jsx"))
}

/// Runs a single call or a stateful sequence in deterministic simulation.
fn simulated_result(graph: &FnGraph, request: &InvokeRequest, label: &str) -> ToolResult {
    let value = match request.calls.as_ref() {
        Some(calls) => simulate_sequence(graph, request, calls),
        None => with_simulated(crate::simulate(graph, request), true),
    };
    ToolResult::simulated(label.to_owned(), value)
}

/// Simulates each method against the same logical receiver.
fn simulate_sequence(
    graph: &FnGraph,
    request: &InvokeRequest,
    calls: &[fnscope_model::InvokeCall],
) -> Value {
    let mut steps = Vec::new();
    for call in calls {
        let function = graph.functions.iter().find(|function| {
            function.name.eq_ignore_ascii_case(&call.method)
                && request
                    .class_name
                    .as_deref()
                    .is_none_or(|class| function.class_name.as_deref() == Some(class))
        });
        match function {
            Some(function) => {
                let step_request = InvokeRequest {
                    fn_id: function.id.clone(),
                    args: call.args.clone(),
                    class_name: request.class_name.clone(),
                    receiver_args: request.receiver_args.clone(),
                    live: None,
                    calls: None,
                };
                let response = crate::simulate(graph, &step_request);
                steps.push(json!({
                    "method": call.method,
                    "ok": response.ok,
                    "data": response.data,
                    "error": response.error,
                }));
            }
            None => steps.push(json!({
                "method": call.method,
                "ok": false,
                "data": Value::Null,
                "error": "method is not present in the scanned graph",
            })),
        }
    }
    let ok = steps
        .iter()
        .all(|step| step.get("ok").and_then(Value::as_bool).unwrap_or(false));
    json!({
        "ok": ok,
        "data": { "steps": steps, "finalState": {} },
        "error": if ok { Value::Null } else { Value::String("one simulated step failed".to_owned()) },
        "trace": {},
        "simulated": true,
    })
}

/// Attaches the `simulated` flag to a simulated response.
fn with_simulated(response: fnscope_model::InvokeResponse, simulated: bool) -> Value {
    let mut value = serde_json::to_value(response).unwrap_or_else(|_| json!({}));
    if let Value::Object(map) = &mut value {
        map.insert("simulated".to_owned(), Value::Bool(simulated));
    }
    value
}

/// Scans without touching the store, used by live invoke.
fn scan_graph(root: &Path) -> Result<FnGraph, String> {
    let options = fnscope_core::ScanOptions {
        target_dir: root.to_path_buf(),
        ..Default::default()
    };
    let (graph, _report) =
        fnscope_core::scan(&options, Path::new("."), chrono::Utc::now().to_rfc3339())
            .map_err(|error| error.to_string())?;
    Ok(graph)
}

/// Runs `tsc --noEmit` when the TypeScript project can typecheck itself.
fn typescript_errors(root: &Path) -> Option<Vec<String>> {
    if !root.join("tsconfig.json").is_file()
        || !root.join("node_modules/.bin/tsc").is_file()
        || !which("npx")
    {
        return None;
    }
    let mut command = Command::new("npx");
    command
        .args(["--no-install", "tsc", "--noEmit"])
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    hide_console(&mut command);
    let limits = RunLimits {
        timeout: Duration::from_secs(60),
        ..RunLimits::default()
    };
    let output = match runner::execute_bounded(command, &limits) {
        Ok(output) => output,
        Err(error) => return Some(vec![error]),
    };
    if output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let text = if stderr.trim().is_empty() {
        stdout.into_owned()
    } else {
        stderr.into_owned()
    };
    let mut errors: Vec<String> = text
        .lines()
        .map(str::trim_end)
        .filter(|line| {
            let lower = line.to_ascii_lowercase();
            lower.contains("error") || line.starts_with(' ')
        })
        .map(str::to_owned)
        .collect();
    if errors.is_empty() {
        errors = text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(str::to_owned)
            .collect();
    }
    errors.truncate(40);
    Some(errors)
}

/// Picks a runtime that is actually installed for this function's file.
fn detect_mode(graph: &FnGraph, fn_id: &str) -> Option<InvokeMode> {
    let function = graph
        .functions
        .iter()
        .find(|function| function.id == fn_id)?;
    let extension = Path::new(&function.file_path)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("");
    let candidate = match extension {
        "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" => InvokeMode::Node,
        "py" => InvokeMode::Python,
        "go" => InvokeMode::Go,
        "rs" => InvokeMode::Rust,
        _ => return None,
    };
    if runtime_available(candidate) {
        Some(candidate)
    } else {
        None
    }
}

fn runtime_available(mode: InvokeMode) -> bool {
    if mode == InvokeMode::Node {
        return crate::runner::node::node_available();
    }
    let binary = match mode {
        InvokeMode::Node => "node",
        InvokeMode::Python => "python3",
        InvokeMode::Go => "go",
        InvokeMode::Rust => "cargo",
        InvokeMode::Simulate => return false,
    };
    if which(binary) {
        return true;
    }
    mode == InvokeMode::Python && which("python")
}

fn which(binary: &str) -> bool {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect())
        .unwrap_or_default();
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        dirs.push(home.join(".cargo/bin"));
        dirs.push(home.join(".local/bin"));
    }
    dirs.into_iter().any(|dir| {
        let candidate = dir.join(binary);
        candidate.is_file()
            || dir.join(format!("{binary}.exe")).is_file()
            || dir.join(format!("{binary}.cmd")).is_file()
    })
}

fn mode_word(mode: InvokeMode) -> &'static str {
    match mode {
        InvokeMode::Node => "node",
        InvokeMode::Python => "python",
        InvokeMode::Go => "go",
        InvokeMode::Rust => "rust",
        InvokeMode::Simulate => "simulate",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(label: &str) -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("fnscope-{label}-{stamp}"));
        std::fs::create_dir_all(&root).expect("root");
        root
    }

    #[test]
    fn runtime_detection_never_claims_simulate() {
        assert!(!runtime_available(InvokeMode::Simulate));
    }

    fn registered_store(root: &Path, language: &str) -> Arc<Store> {
        let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
        store
            .create_project(
                root,
                &fnscope_model::ProjectBlueprint {
                    name: "demo".to_owned(),
                    language: language.to_owned(),
                    framework: None,
                    database: None,
                    notes: None,
                },
            )
            .expect("project");
        store
    }

    fn signup_draft() -> fnscope_model::DraftFnRecord {
        fnscope_model::DraftFnRecord {
            id: "dfn_signup".to_owned(),
            kind: "function".to_owned(),
            name: "signup".to_owned(),
            module: None,
            description: None,
            inputs: Vec::new(),
            steps: vec![fnscope_model::DraftFnStep {
                id: "step_1".to_owned(),
                title: "Create the account".to_owned(),
                ..Default::default()
            }],
            returns: String::new(),
            errors: Vec::new(),
            edges: Vec::new(),
        }
    }

    fn files_under(root: &Path) -> Vec<PathBuf> {
        let mut files = Vec::new();
        let mut pending = vec![root.to_path_buf()];
        while let Some(dir) = pending.pop() {
            for entry in std::fs::read_dir(&dir).expect("read dir") {
                let path = entry.expect("entry").path();
                if path.is_dir() {
                    pending.push(path);
                } else {
                    files.push(path);
                }
            }
        }
        files
    }

    #[test]
    fn a_project_without_a_language_writes_no_comment_stubs() {
        let root = temp_root("generate-no-language");
        // `text` is the neutral language the planner uses when no blueprint
        // language is set, so this is the no-language project case.
        let store = registered_store(&root, "text");
        store.upsert_draft(&root, &signup_draft()).expect("draft");
        let tool = GenerateTool::new(
            root.clone(),
            Arc::clone(&store),
            fnscope_agent::CancelToken::new(),
        );
        for args in [json!({}), json!({ "dryRun": false })] {
            let result = tool.execute(&ToolCall {
                id: "call-generate".to_owned(),
                name: "workspace.generateCode".to_owned(),
                args,
            });
            assert!(!result.ok, "{}", result.summary);
            assert!(
                result.summary.contains("no project language set"),
                "{}",
                result.summary
            );
        }
        let written = files_under(&root);
        assert!(
            written
                .iter()
                .all(|path| path.extension().and_then(|ext| ext.to_str()) != Some("txt")),
            "no comment-stub file may be written: {written:?}"
        );
        assert!(
            !root.join("core").exists(),
            "the draft directory must not be created"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_stateful_typescript_sequence_runs_live_when_node_supports_stripping() {
        if !crate::runner::node::node_available() {
            eprintln!("SKIP: no Node 22+ candidate for type stripping");
            return;
        }
        let root = temp_root("ts-sequence");
        std::fs::write(
            root.join("service.ts"),
            "export class UserService {\n  private users = new Map<string, string>();\n  createUser(id: string, name: string): string {\n    this.users.set(id, name);\n    return id;\n  }\n  getUser(id: string): string | null {\n    return this.users.get(id) ?? null;\n  }\n}\n",
        )
        .expect("service");
        let graph = scan_graph(&root).expect("scan");
        let create = graph
            .functions
            .iter()
            .find(|function| function.name == "createUser")
            .expect("createUser");
        let tool = InvokeTool::new(root.clone());
        let result = tool.execute(&ToolCall {
            id: "call-1".to_owned(),
            name: "workspace.invokeFn".to_owned(),
            args: json!({
                "fnId": create.id,
                "className": "UserService",
                "live": true,
                "calls": [
                    { "method": "createUser", "args": { "id": "u1", "name": "Ada" } },
                    { "method": "getUser", "args": { "id": "u1" } }
                ]
            }),
        });
        assert!(result.ok, "{}", result.summary);
        assert_eq!(result.data["simulated"], false);
        assert_eq!(result.data["data"]["steps"][0]["data"], "u1");
        assert_eq!(result.data["data"]["steps"][1]["data"], "Ada");
        assert_eq!(result.data["data"]["finalState"]["users"]["u1"], "Ada");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_stateful_python_sequence_runs_live_when_python_available() {
        if !runtime_available(InvokeMode::Python) {
            eprintln!("SKIP: no Python 3 runtime for stateful sequence");
            return;
        }
        let root = temp_root("py-sequence");
        std::fs::write(
            root.join("counter.py"),
            "class Counter:\n    def __init__(self, start=0):\n        self.value = start\n\n    def add(self, amount):\n        self.value += amount\n        return self.value\n\n    def read(self):\n        return self.value\n",
        )
        .expect("counter");
        let graph = scan_graph(&root).expect("scan");
        let add = graph
            .functions
            .iter()
            .find(|function| function.name == "add")
            .expect("add method");
        let tool = InvokeTool::new(root.clone());
        let result = tool.execute(&ToolCall {
            id: "call-py-1".to_owned(),
            name: "workspace.invokeFn".to_owned(),
            args: json!({
                "fnId": add.id,
                "className": "Counter",
                "receiverArgs": { "start": 10 },
                "live": true,
                "calls": [
                    { "method": "add", "args": { "amount": 5 } },
                    { "method": "read", "args": {} }
                ]
            }),
        });
        assert!(result.ok, "{}", result.summary);
        assert_eq!(result.data["simulated"], false);
        assert_eq!(result.data["data"]["steps"][0]["data"], 15);
        assert_eq!(result.data["data"]["steps"][1]["data"], 15);
        assert_eq!(result.data["data"]["finalState"]["value"], 15);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_dry_run_generation_does_not_mark_the_workspace_dirty() {
        let root = temp_root("generate-dry");
        let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
        store
            .create_project(
                &root,
                &fnscope_model::ProjectBlueprint {
                    name: "demo".to_owned(),
                    language: "TypeScript".to_owned(),
                    framework: None,
                    database: None,
                    notes: None,
                },
            )
            .expect("project");
        let sync = Arc::new(WorkspaceSync::new(None, "project-test"));
        let tool = GenerateTool::new(
            root.clone(),
            Arc::clone(&store),
            fnscope_agent::CancelToken::new(),
        )
        .with_workspace_sync(Some(Arc::clone(&sync)));
        let result = tool.execute(&ToolCall {
            id: "call-dry".to_owned(),
            name: "workspace.generateCode".to_owned(),
            args: json!({ "dryRun": true }),
        });
        assert!(result.ok, "{}", result.summary);
        assert_eq!(result.data["dryRun"], true);
        assert!(!sync.is_dirty());
        let _ = std::fs::remove_dir_all(root);
    }
}

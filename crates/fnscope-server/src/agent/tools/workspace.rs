//! Server-owned workspace tools: rescan, codegen and live invoke.
//!
//! These own real side effects. Each one goes through the same permission policy
//! as every other tool, so `plan` mode can deny them without special cases.

use crate::runner::{self, RunLimits, RunTarget};
use crate::InvokeMode;
use fnscope_agent::{Tool, ToolCall, ToolResult, ToolSpec};
use fnscope_model::{FnGraph, InvokeRequest};
use fnscope_store::Store;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Scans one project root from disk and replaces its stored graph.
pub(crate) struct ScanTool {
    root: PathBuf,
    store: Arc<Store>,
}

impl ScanTool {
    /// Builds the tool for one root and its store.
    pub fn new(root: impl Into<PathBuf>, store: Arc<Store>) -> Self {
        Self {
            root: root.into(),
            store,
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
}

impl GenerateTool {
    /// Builds the tool for one root and its store.
    pub fn new(root: impl Into<PathBuf>, store: Arc<Store>) -> Self {
        Self {
            root: root.into(),
            store,
        }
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
        if let Err(error) = fnscope_core::apply_generation(&input, &plan) {
            return ToolResult::failed(format!("could not write generated files: {error}"));
        }
        plan.applied = true;
        let functions = match crate::agent::tools::filesystem::rescan(&self.root, &self.store) {
            Ok(functions) => functions,
            Err(error) => {
                return ToolResult::failed(format!("wrote files, but rescan failed: {error}"))
            }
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
        ToolResult::done(
            format!(
                "wrote {} file(s) and rescanned ({functions} functions)",
                plan.files.len()
            ),
            json!({
                "dryRun": false,
                "files": plan.files.len(),
                "created": plan.created,
                "updated": plan.updated,
                "functions": functions,
                "rescan": true,
                "changes": changes,
            }),
        )
    }
}

/// Invokes one function, live when a runtime exists, simulated otherwise.
pub(crate) struct InvokeTool {
    root: PathBuf,
}

impl InvokeTool {
    /// Builds the tool for one project root.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
}

impl Tool for InvokeTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "workspace.invokeFn",
            "Invoke one function. Uses the installed runtime when present; simulated runs are labelled.",
            &[
                ("fnId", "string", true),
                ("args", "object", false),
                ("className", "string", false),
                ("receiverArgs", "object", false),
                ("live", "boolean", false),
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
        let live_requested = call
            .args
            .get("live")
            .and_then(Value::as_bool)
            .unwrap_or(false);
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
            live: None,
        };
        let mode = match detect_mode(&graph, fn_id) {
            Some(mode) => mode,
            None if live_requested => {
                return ToolResult::failed(
                    "live execution was requested, but no supported runtime (node, python, go, cargo) is installed",
                )
            }
            None => {
                let simulated = crate::simulate(&graph, &request);
                return ToolResult::simulated(
                    format!("SIMULATED {}", simulated_label(&simulated)),
                    with_simulated(simulated, true),
                );
            }
        };
        let target = match RunTarget::from_graph(&graph, &request, &self.root) {
            Ok(target) => target,
            Err(error) => return ToolResult::failed(error),
        };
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
                ToolResult::done(
                    format!("LIVE {} ({}) returned {}", fn_id, mode_word(mode), output),
                    value,
                )
            }
            Err(failure) => {
                let reason = runner::failure_message(mode, &failure);
                if live_requested {
                    return ToolResult::failed(reason);
                }
                let simulated = crate::simulate(&graph, &request);
                ToolResult::simulated(
                    format!("SIMULATED after {reason}"),
                    with_simulated(simulated, true),
                )
            }
        }
    }
}

/// Attaches the `simulated` flag to a simulated response.
fn with_simulated(response: fnscope_model::InvokeResponse, simulated: bool) -> Value {
    let mut value = serde_json::to_value(response).unwrap_or_else(|_| json!({}));
    if let Value::Object(map) = &mut value {
        map.insert("simulated".to_owned(), Value::Bool(simulated));
    }
    value
}

fn simulated_label(response: &fnscope_model::InvokeResponse) -> String {
    match response.data.as_ref() {
        Some(data) => data.to_string(),
        None => response
            .error
            .clone()
            .unwrap_or_else(|| "no runtime installed".to_owned()),
    }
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
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path).any(|dir| {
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

    #[test]
    fn runtime_detection_never_claims_simulate() {
        assert!(!runtime_available(InvokeMode::Simulate));
    }
}

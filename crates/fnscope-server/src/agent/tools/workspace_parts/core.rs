use crate::agent::process::hide_console;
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

use super::helpers::*;

/// Scans one project root from disk and replaces its stored graph.
pub(crate) struct ScanTool {
    pub(super) root: PathBuf,
    pub(super) store: Arc<Store>,
    pub(super) cancel: fnscope_agent::CancelToken,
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
    pub(super) root: PathBuf,
    pub(super) store: Arc<Store>,
    pub(super) cancel: fnscope_agent::CancelToken,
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
        let functions = match crate::agent::tools::filesystem::rescan(&self.root, &self.store) {
            Ok(functions) => functions,
            Err(error) => {
                return ToolResult::failed(format!("wrote files, but rescan failed: {error}"))
            }
        };
        // Only real writes belong in the UI edit card; unchanged/blocked files
        // have no diff and would otherwise pad the card with empty rows.
        let changes: Vec<Value> = plan
            .files
            .iter()
            .filter(|file| file.action == "created" || file.action == "updated")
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
                    "created": file.action == "created",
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
    pub(super) root: PathBuf,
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
pub(super) fn is_typescript_target(graph: &FnGraph, fn_id: &str) -> bool {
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
pub(super) fn simulated_result(
    graph: &FnGraph,
    request: &InvokeRequest,
    label: &str,
) -> ToolResult {
    let value = match request.calls.as_ref() {
        Some(calls) => simulate_sequence(graph, request, calls),
        None => with_simulated(crate::simulate(graph, request), true),
    };
    ToolResult::simulated(label.to_owned(), value)
}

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

use super::core::*;

/// Simulates each method against the same logical receiver.
pub(super) fn simulate_sequence(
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
pub(super) fn with_simulated(response: fnscope_model::InvokeResponse, simulated: bool) -> Value {
    let mut value = serde_json::to_value(response).unwrap_or_else(|_| json!({}));
    if let Value::Object(map) = &mut value {
        map.insert("simulated".to_owned(), Value::Bool(simulated));
    }
    value
}

/// Scans without touching the store, used by live invoke.
pub(super) fn scan_graph(root: &Path) -> Result<FnGraph, String> {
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
pub(super) fn typescript_errors(root: &Path) -> Option<Vec<String>> {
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
pub(super) fn detect_mode(graph: &FnGraph, fn_id: &str) -> Option<InvokeMode> {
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

pub(super) fn runtime_available(mode: InvokeMode) -> bool {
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

pub(super) fn which(binary: &str) -> bool {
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

pub(super) fn mode_word(mode: InvokeMode) -> &'static str {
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
    use super::super::*;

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
}

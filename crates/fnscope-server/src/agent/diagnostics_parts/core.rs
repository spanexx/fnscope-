use fnscope_agent::{Diagnostics, DiagnosticsReport, ToolCall};
use fnscope_store::Store;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use super::helpers::*;

/// Longest a diagnostic command may run.
pub(super) const DIAGNOSTICS_TIMEOUT: Duration = Duration::from_secs(60);
/// Error lines kept for the model.
pub(super) const MAX_ERROR_LINES: usize = 40;

/// Runs the blueprint stack's check after a write.
pub struct CommandDiagnostics {
    pub(super) root: PathBuf,
    pub(super) store: Arc<Store>,
}

impl CommandDiagnostics {
    /// Builds the hook for one root and its store.
    pub fn new(root: impl Into<PathBuf>, store: Arc<Store>) -> Self {
        Self {
            root: root.into(),
            store,
        }
    }

    /// The stack language, from the blueprint, falling back to file detection.
    pub(super) fn language(&self) -> String {
        if let Ok(snapshot) = self.store.blueprint_snapshot(&self.root) {
            if let Some(blueprint) = snapshot.blueprint {
                if !blueprint.language.trim().is_empty() {
                    return blueprint.language;
                }
            }
        }
        detect_language(&self.root).unwrap_or_default()
    }

    /// Picks a command whose binary and target both exist.
    pub(super) fn command(
        &self,
        call: &ToolCall,
        data: &Value,
        checked: &[String],
    ) -> Option<(Vec<String>, String)> {
        let language = self.language().to_ascii_lowercase();
        let changed = changed_files(call, data);
        match language.as_str() {
            "python" | "py" => {
                let python = python_binary();
                if which("pytest") && has_python_tests(&self.root) {
                    return Some((
                        vec![
                            python,
                            "-m".to_owned(),
                            "pytest".to_owned(),
                            "-q".to_owned(),
                        ],
                        "python -m pytest -q".to_owned(),
                    ));
                }
                let mut files: Vec<String> = changed
                    .iter()
                    .cloned()
                    .chain(checked.iter().map(|entry| entry.replace(" [test]", "")))
                    .filter(|path| path.ends_with(".py") && self.root.join(path).is_file())
                    .collect();
                files.sort();
                files.dedup();
                if files.is_empty() || !which(&python) {
                    return None;
                }
                let mut argv = vec![python, "-m".to_owned(), "py_compile".to_owned()];
                argv.extend(files);
                Some((argv, "python -m py_compile".to_owned()))
            }
            "typescript" | "ts" => {
                if self.root.join("tsconfig.json").is_file()
                    && self.root.join("node_modules/.bin/tsc").is_file()
                    && which("npx")
                {
                    return Some((
                        vec![
                            "npx".to_owned(),
                            "--no-install".to_owned(),
                            "tsc".to_owned(),
                            "--noEmit".to_owned(),
                        ],
                        "npx tsc --noEmit".to_owned(),
                    ));
                }
                js_check(&changed, &self.root)
            }
            "javascript" | "js" => js_check(&changed, &self.root),
            "go" | "golang" => {
                if self.root.join("go.mod").is_file() && which("go") {
                    Some((
                        vec!["go".to_owned(), "vet".to_owned(), "./...".to_owned()],
                        "go vet ./...".to_owned(),
                    ))
                } else {
                    None
                }
            }
            "rust" => {
                if self.root.join("Cargo.toml").is_file() && which("cargo") {
                    Some((
                        vec![
                            "cargo".to_owned(),
                            "check".to_owned(),
                            "--quiet".to_owned(),
                            "--all-targets".to_owned(),
                            "--message-format=short".to_owned(),
                            "--color=never".to_owned(),
                        ],
                        "cargo check --quiet --all-targets --message-format=short".to_owned(),
                    ))
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    /// External callers and tests that reference symbols defined in a changed file.
    pub(super) fn impact_checked(&self, changed: &[String]) -> Vec<String> {
        let mut checked: Vec<String> = Vec::new();
        let root_key = self.root.to_string_lossy().replace('\\', "/");
        for file in changed {
            let Ok(rows) = self.store.inbound_breadcrumbs(file) else {
                continue;
            };
            for row in rows {
                if !row.root.replace('\\', "/").eq_ignore_ascii_case(&root_key) {
                    continue;
                }
                let Some(caller_file) = row.caller_file.as_deref() else {
                    continue;
                };
                if caller_file == file || caller_file.trim().is_empty() {
                    continue;
                }
                let same_root = row
                    .caller_root
                    .as_deref()
                    .map(|root| root.replace('\\', "/").eq_ignore_ascii_case(&root_key))
                    .unwrap_or(false);
                if !same_root {
                    continue;
                }
                let label = if row.kind == "test" {
                    format!("{caller_file} [test]")
                } else {
                    caller_file.to_owned()
                };
                checked.push(label);
            }
        }
        checked.sort();
        checked.dedup();
        checked
    }
}

impl Diagnostics for CommandDiagnostics {
    fn after_mutation(&mut self, call: &ToolCall, data: &Value) -> Option<DiagnosticsReport> {
        let changed = changed_files(call, data);
        let checked = self.impact_checked(&changed);
        let (argv, label) = self.command(call, data, &checked)?;
        let mut command = Command::new(&argv[0]);
        command
            .args(&argv[1..])
            .current_dir(&self.root)
            .env("PATH", search_path())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let limits = crate::runner::RunLimits {
            timeout: DIAGNOSTICS_TIMEOUT,
            ..Default::default()
        };
        let output = match crate::runner::execute_bounded(command, &limits) {
            Ok(output) => output,
            Err(error) => {
                return Some(DiagnosticsReport {
                    command: label,
                    ok: false,
                    errors: vec![error],
                    checked,
                })
            }
        };
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let mut text = if stderr.trim().is_empty() {
            stdout.into_owned()
        } else {
            stderr.into_owned()
        };
        let ok = output.status.success();
        let mut errors = collect_errors(&text);
        if !ok && errors.is_empty() {
            errors = tail_lines(&text);
        }
        if !ok && errors.is_empty() {
            errors.push(format!(
                "{} exited with status {}",
                label,
                output.status.code().unwrap_or(-1)
            ));
        }
        text.clear();
        Some(DiagnosticsReport {
            command: label,
            ok,
            errors,
            checked,
        })
    }
}

/// Changed project-relative files from tool data or its arguments.
pub(super) fn changed_files(call: &ToolCall, data: &Value) -> Vec<String> {
    let mut files = Vec::new();
    if let Some(path) = data.get("path").and_then(Value::as_str) {
        files.push(path.to_owned());
    }
    if let Some(changes) = data.get("changes").and_then(Value::as_array) {
        files.extend(
            changes
                .iter()
                .filter_map(|change| change.get("path").and_then(Value::as_str))
                .map(str::to_owned),
        );
    }
    if files.is_empty() {
        if let Some(path) = call.args.get("path").and_then(Value::as_str) {
            files.push(path.to_owned());
        }
    }
    files.sort();
    files.dedup();
    files
}

/// `node --check` against the first changed JavaScript file.
pub(super) fn js_check(changed: &[String], root: &Path) -> Option<(Vec<String>, String)> {
    let file = changed.iter().find(|path| {
        (path.ends_with(".js") || path.ends_with(".mjs") || path.ends_with(".cjs"))
            && root.join(path).is_file()
    })?;
    which("node").then(|| {
        (
            vec!["node".to_owned(), "--check".to_owned(), file.clone()],
            format!("node --check {file}"),
        )
    })
}

/// Keeps the readable error lines and drops progress noise.
pub(super) fn collect_errors(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = text
        .lines()
        .map(str::trim_end)
        .filter(|line| {
            let lower = line.to_ascii_lowercase();
            lower.contains("error")
                || lower.contains("failed")
                || lower.contains("exception")
                || lower.contains("syntax")
                || line.starts_with(' ')
        })
        .map(str::to_owned)
        .collect();
    if lines.is_empty() {
        lines = text
            .lines()
            .map(str::trim_end)
            .filter(|line| !line.trim().is_empty())
            .map(str::to_owned)
            .collect();
    }
    lines.truncate(MAX_ERROR_LINES);
    lines
}

/// Last non-empty lines, used when a failed command printed no error keyword.
pub(super) fn tail_lines(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = text
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.trim().is_empty())
        .map(str::to_owned)
        .collect();
    if lines.len() > MAX_ERROR_LINES {
        lines = lines.split_off(lines.len() - MAX_ERROR_LINES);
    }
    lines
}

/// True when the project has a conventional Python test file.
pub(super) fn has_python_tests(root: &Path) -> bool {
    fn walk(dir: &Path, depth: usize) -> bool {
        if depth > 2 {
            return false;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return false;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if path.file_name().and_then(|name| name.to_str()) == Some("node_modules") {
                    continue;
                }
                if walk(&path, depth + 1) {
                    return true;
                }
                continue;
            }
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            if (name.starts_with("test_") && name.ends_with(".py"))
                || name.ends_with("_test.py")
                || name == "tests.py"
            {
                return true;
            }
        }
        false
    }
    walk(root, 0) || root.join("tests").is_dir()
}

/// Best-effort language detection from project markers, then file extensions.
pub(super) fn detect_language(root: &Path) -> Option<String> {
    if root.join("Cargo.toml").is_file() {
        return Some("rust".to_owned());
    }
    if root.join("go.mod").is_file() {
        return Some("go".to_owned());
    }
    if root.join("tsconfig.json").is_file() {
        return Some("typescript".to_owned());
    }
    if root.join("pyproject.toml").is_file()
        || root.join("requirements.txt").is_file()
        || root.join("setup.py").is_file()
    {
        return Some("python".to_owned());
    }
    if root.join("package.json").is_file() {
        return Some("typescript".to_owned());
    }
    for entry in std::fs::read_dir(root).ok()?.flatten() {
        let path = entry.path();
        match path.extension().and_then(|value| value.to_str()) {
            Some("ts") | Some("tsx") => return Some("typescript".to_owned()),
            Some("py") => return Some("python".to_owned()),
            Some("go") => return Some("go".to_owned()),
            Some("rs") => return Some("rust".to_owned()),
            Some("js") | Some("mjs") | Some("cjs") => return Some("javascript".to_owned()),
            _ => {}
        }
    }
    None
}

pub(super) fn python_binary() -> String {
    if which("python3") {
        "python3".to_owned()
    } else {
        "python".to_owned()
    }
}

pub(super) fn which(binary: &str) -> bool {
    std::env::split_paths(&search_path()).any(|dir| {
        dir.join(binary).is_file()
            || dir.join(format!("{binary}.exe")).is_file()
            || dir.join(format!("{binary}.cmd")).is_file()
    })
}

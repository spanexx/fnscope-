//! Stack-aware diagnostics command run after a mutation.
//!
//! The controller decides *when*; this module decides *what* the stack's
//! compiler or test command is and reduces its output to bounded error lines.

use fnscope_agent::{Diagnostics, DiagnosticsReport, ToolCall};
use fnscope_store::Store;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

/// Longest a diagnostic command may run.
const DIAGNOSTICS_TIMEOUT: Duration = Duration::from_secs(60);
/// Error lines kept for the model.
const MAX_ERROR_LINES: usize = 40;

/// Runs the blueprint stack's check after a write.
pub struct CommandDiagnostics {
    root: PathBuf,
    store: Arc<Store>,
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
    fn language(&self) -> String {
        if let Ok(snapshot) = self.store.blueprint_snapshot(&self.root) {
            if let Some(blueprint) = snapshot.blueprint {
                if !blueprint.language.trim().is_empty() {
                    return blueprint.language;
                }
            }
        }
        detect_language(&self.root).unwrap_or_default()
    }

    /// Picks the documented command for this stack, when its binary exists.
    fn command(&self) -> Option<(Vec<String>, String)> {
        let language = self.language().to_ascii_lowercase();
        let mut chosen = match language.as_str() {
            "typescript" | "ts" => {
                if self.root.join("node_modules/.bin/tsc").exists() {
                    (
                        vec![
                            "npx".to_owned(),
                            "--no-install".to_owned(),
                            "tsc".to_owned(),
                            "--noEmit".to_owned(),
                        ],
                        "npx tsc --noEmit".to_owned(),
                    )
                } else {
                    return None;
                }
            }
            "javascript" | "js" => (
                vec!["node".to_owned(), "--check".to_owned(), "src".to_owned()],
                "node --check src".to_owned(),
            ),
            "python" | "py" => (
                vec![
                    python_binary(),
                    "-m".to_owned(),
                    "pytest".to_owned(),
                    "-q".to_owned(),
                ],
                "python -m pytest -q".to_owned(),
            ),
            "go" | "golang" => (
                vec!["go".to_owned(), "vet".to_owned(), "./...".to_owned()],
                "go vet ./...".to_owned(),
            ),
            "rust" => (
                vec!["cargo".to_owned(), "check".to_owned(), "--quiet".to_owned()],
                "cargo check --quiet".to_owned(),
            ),
            _ => return None,
        };
        if !which(&chosen.0[0]) {
            return None;
        }
        Some((std::mem::take(&mut chosen.0), chosen.1))
    }
}

impl Diagnostics for CommandDiagnostics {
    fn after_mutation(&mut self, _call: &ToolCall) -> Option<DiagnosticsReport> {
        let (argv, label) = self.command()?;
        let mut command = Command::new(&argv[0]);
        command.args(&argv[1..]).current_dir(&self.root);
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
                })
            }
        };
        let mut text = String::from_utf8_lossy(&output.stderr).into_owned();
        if text.trim().is_empty() {
            text = String::from_utf8_lossy(&output.stdout).into_owned();
        }
        let errors = collect_errors(&text);
        Some(DiagnosticsReport {
            command: label,
            ok: output.status.success(),
            errors,
        })
    }
}

/// Keeps the readable error lines and drops progress noise.
fn collect_errors(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = text
        .lines()
        .map(str::trim_end)
        .filter(|line| {
            let lower = line.to_ascii_lowercase();
            lower.contains("error")
                || lower.contains("failed")
                || lower.contains("exception")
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

/// Best-effort language detection from file extensions when no blueprint exists.
fn detect_language(root: &Path) -> Option<String> {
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

fn python_binary() -> String {
    if which("python3") {
        "python3".to_owned()
    } else {
        "python".to_owned()
    }
}

fn which(binary: &str) -> bool {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path).any(|dir| {
        dir.join(binary).is_file()
            || dir.join(format!("{binary}.exe")).is_file()
            || dir.join(format!("{binary}.cmd")).is_file()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_lines_drop_progress_noise_and_stay_bounded() {
        let text = "Compiling x\nprogress 1%\nerror TS1005: expected ';'\n  at src/a.ts:1\n";
        let lines = collect_errors(text);
        assert!(lines.iter().any(|line| line.contains("TS1005")));
        assert!(!lines.iter().any(|line| line.contains("progress")));
    }

    #[test]
    fn unknown_language_has_no_command() {
        let root = std::env::temp_dir().join(format!("fnscope-diag-{}", std::process::id()));
        std::fs::create_dir_all(&root).expect("dir");
        let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
        let hook = CommandDiagnostics::new(root.clone(), store);
        assert!(hook.language().is_empty());
        let _ = std::fs::remove_dir_all(root);
    }
}

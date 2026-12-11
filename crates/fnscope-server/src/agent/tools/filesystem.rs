//! Workspace-root-contained filesystem tools.
//!
//! `read_file` and `list_dir` are read-only and safe in every mode. Paths are
//! canonicalized and must stay under the scope's scan root.

use fnscope_agent::{Tool, ToolCall, ToolResult, ToolSpec};
use serde_json::json;
use std::path::{Path, PathBuf};

/// Most bytes read from one file.
const MAX_READ_BYTES: u64 = 96 * 1024;
/// Most lines kept in a read result.
const MAX_READ_LINES: usize = 600;

/// Reads one UTF-8 file with line numbers.
pub struct ReadFileTool {
    root: PathBuf,
}

impl ReadFileTool {
    /// Builds the tool for one scanned root.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
}

impl Tool for ReadFileTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "workspace.read_file",
            "Read a UTF-8 text file inside the project, with line numbers.",
            &[("path", "string", true)],
        )
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let Some(raw) = call.args.get("path").and_then(|value| value.as_str()) else {
            return ToolResult::failed("path is required");
        };
        let path = raw.trim();
        if path.is_empty() {
            return ToolResult::failed("path is required");
        }
        let Some(target) = contained(&self.root, path) else {
            return ToolResult::failed(format!("path is outside the project: {path}"));
        };
        if !target.is_file() {
            return ToolResult::failed(format!("not a file: {path}"));
        }
        let metadata = match std::fs::metadata(&target) {
            Ok(metadata) => metadata,
            Err(error) => return ToolResult::failed(format!("could not stat {path}: {error}")),
        };
        if metadata.len() > MAX_READ_BYTES {
            return ToolResult::failed(format!(
                "{path} is larger than {} KB",
                MAX_READ_BYTES / 1024
            ));
        }
        let text = match std::fs::read_to_string(&target) {
            Ok(text) => text,
            Err(error) => return ToolResult::failed(format!("could not read {path}: {error}")),
        };
        let mut rendered = String::new();
        let mut lines = 0usize;
        for (index, line) in text.lines().enumerate() {
            if lines >= MAX_READ_LINES {
                rendered.push_str("… more lines omitted\n");
                break;
            }
            rendered.push_str(&format!("{:>4}  {}\n", index + 1, line));
            lines += 1;
        }
        ToolResult::done(
            format!("read {path} ({lines} lines)"),
            json!({ "path": path, "lines": lines, "text": rendered }),
        )
    }
}

/// Lists one directory inside the project.
pub struct ListDirTool {
    root: PathBuf,
}

impl ListDirTool {
    /// Builds the tool for one scanned root.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
}

impl Tool for ListDirTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "workspace.list_dir",
            "List entries in one project directory. A trailing slash marks a directory.",
            &[("path", "string", true)],
        )
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let raw = call
            .args
            .get("path")
            .and_then(|value| value.as_str())
            .unwrap_or(".");
        let path = if raw.trim().is_empty() {
            "."
        } else {
            raw.trim()
        };
        let Some(target) = contained(&self.root, path) else {
            return ToolResult::failed(format!("path is outside the project: {path}"));
        };
        if !target.is_dir() {
            return ToolResult::failed(format!("not a directory: {path}"));
        }
        let mut entries = Vec::new();
        let reader = match std::fs::read_dir(&target) {
            Ok(reader) => reader,
            Err(error) => return ToolResult::failed(format!("could not list {path}: {error}")),
        };
        for entry in reader.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let suffix = if entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
                "/"
            } else {
                ""
            };
            entries.push(format!("{name}{suffix}"));
        }
        entries.sort();
        entries.truncate(400);
        ToolResult::done(
            format!("listed {path} ({} entries)", entries.len()),
            json!({ "path": path, "entries": entries }),
        )
    }
}

/// Resolves `relative` under `root`, rejecting `..`, absolute escapes and symlink escapes.
fn contained(root: &Path, relative: &str) -> Option<PathBuf> {
    let canonical_root = root.canonicalize().ok()?;
    let candidate = canonical_root.join(relative);
    let normalized = normalize_lexically(&candidate);
    if !normalized.starts_with(&canonical_root) {
        return None;
    }
    if candidate.exists() {
        let canonical = candidate.canonicalize().ok()?;
        return canonical.starts_with(&canonical_root).then_some(canonical);
    }
    Some(normalized)
}

/// Collapses `.` and `..` without touching the filesystem.
fn normalize_lexically(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_root() -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("fnscope-agent-tools-{stamp}"));
        fs::create_dir_all(root.join("src")).expect("temp root");
        fs::write(root.join("src/greet.ts"), "export function greet() {}\n").expect("file");
        root
    }

    #[test]
    fn read_file_numbers_lines_and_stays_inside_the_root() {
        let root = temp_root();
        let tool = ReadFileTool::new(&root);
        let result = tool.execute(&ToolCall {
            id: "call-1".to_owned(),
            name: "workspace.read_file".to_owned(),
            args: json!({ "path": "src/greet.ts" }),
        });
        assert!(result.ok, "{}", result.summary);
        assert!(result.data["text"]
            .as_str()
            .unwrap_or_default()
            .contains("1  export function greet"));
        let escaped = tool.execute(&ToolCall {
            id: "call-2".to_owned(),
            name: "workspace.read_file".to_owned(),
            args: json!({ "path": "../outside.txt" }),
        });
        assert!(!escaped.ok);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn list_dir_marks_directories_and_rejects_escape() {
        let root = temp_root();
        let tool = ListDirTool::new(&root);
        let result = tool.execute(&ToolCall {
            id: "call-1".to_owned(),
            name: "workspace.list_dir".to_owned(),
            args: json!({ "path": "." }),
        });
        assert!(result.ok, "{}", result.summary);
        let entries = result.data["entries"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert!(entries.iter().any(|entry| entry == "src/"));
        let escaped = tool.execute(&ToolCall {
            id: "call-2".to_owned(),
            name: "workspace.list_dir".to_owned(),
            args: json!({ "path": "../" }),
        });
        assert!(!escaped.ok);
        let _ = fs::remove_dir_all(root);
    }
}

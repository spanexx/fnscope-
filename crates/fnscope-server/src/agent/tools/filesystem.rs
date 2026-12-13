//! Workspace-root-contained filesystem tools.
//!
//! `read_file` and `list_dir` are read-only and safe in every mode. Paths are
//! canonicalized and must stay under the scope's scan root.

use fnscope_agent::{Tool, ToolCall, ToolResult, ToolSpec};
use fnscope_store::Store;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Most bytes read from one file.
const MAX_READ_BYTES: u64 = 96 * 1024;
/// Most lines kept in a read result.
const MAX_READ_LINES: usize = 600;

/// Reads one UTF-8 file with line numbers.
pub struct ReadFileTool {
    root: PathBuf,
    store: Option<Arc<Store>>,
}

impl ReadFileTool {
    /// Builds the tool for one scanned root.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            store: None,
        }
    }

    /// Allows reads from any root registered in the shared store.
    pub fn with_store(mut self, store: Arc<Store>) -> Self {
        self.store = Some(store);
        self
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
        if let Some(target) = contained(&self.root, path).filter(|target| target.is_file()) {
            return read_target(&target, path, None);
        }
        // The active scope is only one root. The agent may need to read the
        // external caller a breadcrumb pointed at, so try every registered
        // project root before refusing.
        let Some(store) = self.store.as_ref() else {
            return ToolResult::failed(format!("not a file: {path}"));
        };
        let roots = store.list_projects().unwrap_or_default();
        for project in &roots {
            if let Some(candidate) =
                contained(Path::new(&project.root), path).filter(|target| target.is_file())
            {
                return read_target(&candidate, path, Some(&project.root));
            }
        }
        ToolResult::failed(format!(
            "path is outside every registered workspace root or not a file: {path}"
        ))
    }
}

/// Reads a resolved file and renders its line-numbered body.
fn read_target(target: &Path, path: &str, root: Option<&str>) -> ToolResult {
    if !target.is_file() {
        return ToolResult::failed(format!("not a file: {path}"));
    }
    let metadata = match std::fs::metadata(target) {
        Ok(metadata) => metadata,
        Err(error) => return ToolResult::failed(format!("could not stat {path}: {error}")),
    };
    if metadata.len() > MAX_READ_BYTES {
        return ToolResult::failed(format!(
            "{path} is larger than {} KB",
            MAX_READ_BYTES / 1024
        ));
    }
    let text = match std::fs::read_to_string(target) {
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
        json!({
            "path": path,
            "lines": lines,
            "text": rendered,
            "root": root,
        }),
    )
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

/// Writes one UTF-8 file and rescans the project graph.
pub struct WriteFileTool {
    root: PathBuf,
    store: Arc<Store>,
}

impl WriteFileTool {
    /// Builds the tool for one root and its store.
    pub fn new(root: impl Into<PathBuf>, store: Arc<Store>) -> Self {
        Self {
            root: root.into(),
            store,
        }
    }
}

impl Tool for WriteFileTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "workspace.write_file",
            "Write a UTF-8 file inside the project, then rescan the graph. Requires approval.",
            &[("path", "string", true), ("content", "string", true)],
        )
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let path = call
            .args
            .get("path")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .trim();
        let content = call
            .args
            .get("content")
            .and_then(|value| value.as_str())
            .unwrap_or("");
        if path.is_empty() {
            return ToolResult::failed("path is required");
        }
        let Some(target) = contained(&self.root, path) else {
            return ToolResult::failed(format!("path is outside the project: {path}"));
        };
        if let Some(parent) = target.parent() {
            if let Err(error) = std::fs::create_dir_all(parent) {
                return ToolResult::failed(format!("could not create {path}: {error}"));
            }
        }
        let previous = std::fs::read_to_string(&target).unwrap_or_default();
        if let Err(error) = std::fs::write(&target, content) {
            return ToolResult::failed(format!("could not write {path}: {error}"));
        }
        let change = diff_summary(&previous, content);
        let functions = match rescan(&self.root, &self.store) {
            Ok(count) => count,
            Err(error) => {
                return ToolResult::failed(format!("wrote {path}, but rescan failed: {error}"))
            }
        };
        ToolResult::done(
            format!("wrote {path} and rescanned ({functions} functions)"),
            json!({
                "path": path,
                "bytes": content.len(),
                "functions": functions,
                "rescan": true,
                "linesAdded": change.added,
                "linesRemoved": change.removed,
                "diff": change.preview,
            }),
        )
    }
}

/// Replaces one exact fragment in a file, then rescans the graph.
pub struct PatchFileTool {
    root: PathBuf,
    store: Arc<Store>,
}

impl PatchFileTool {
    /// Builds the tool for one root and its store.
    pub fn new(root: impl Into<PathBuf>, store: Arc<Store>) -> Self {
        Self {
            root: root.into(),
            store,
        }
    }
}

impl Tool for PatchFileTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "workspace.patch_file",
            "Replace one exact fragment in a UTF-8 file, then rescan. Requires approval.",
            &[
                ("path", "string", true),
                ("find", "string", true),
                ("replace", "string", true),
            ],
        )
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let path = call
            .args
            .get("path")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .trim();
        let find = call
            .args
            .get("find")
            .and_then(|value| value.as_str())
            .unwrap_or("");
        let replace = call
            .args
            .get("replace")
            .and_then(|value| value.as_str())
            .unwrap_or("");
        if path.is_empty() || find.is_empty() {
            return ToolResult::failed("path and find are required");
        }
        let Some(target) = contained(&self.root, path) else {
            return ToolResult::failed(format!("path is outside the project: {path}"));
        };
        let current = match std::fs::read_to_string(&target) {
            Ok(text) => text,
            Err(error) => return ToolResult::failed(format!("could not read {path}: {error}")),
        };
        if !current.contains(find) {
            return ToolResult::failed(format!("fragment not found in {path}"));
        }
        let next = current.replacen(find, replace, 1);
        let change = diff_summary(&current, &next);
        if let Err(error) = std::fs::write(&target, &next) {
            return ToolResult::failed(format!("could not write {path}: {error}"));
        }
        let functions = match rescan(&self.root, &self.store) {
            Ok(count) => count,
            Err(error) => {
                return ToolResult::failed(format!("patched {path}, but rescan failed: {error}"))
            }
        };
        ToolResult::done(
            format!("patched {path} and rescanned ({functions} functions)"),
            json!({
                "path": path,
                "functions": functions,
                "rescan": true,
                "linesAdded": change.added,
                "linesRemoved": change.removed,
                "diff": change.preview,
            }),
        )
    }
}

/// One file change summary used by the UI diff pill.
struct DiffSummary {
    added: usize,
    removed: usize,
    preview: String,
}

/// Counts changed lines and builds a bounded unified-style preview.
fn diff_summary(before: &str, after: &str) -> DiffSummary {
    use std::collections::BTreeMap;
    let mut balance: BTreeMap<&str, i64> = BTreeMap::new();
    for line in before.lines() {
        *balance.entry(line).or_default() -= 1;
    }
    for line in after.lines() {
        *balance.entry(line).or_default() += 1;
    }
    let mut removed = 0usize;
    let mut added = 0usize;
    let mut preview = String::from("--- before\n+++ after\n");
    let mut removed_lines = Vec::new();
    let mut added_lines = Vec::new();
    for (line, delta) in &balance {
        if *delta < 0 {
            removed += (-delta) as usize;
            if removed_lines.len() < 20 {
                removed_lines.push(*line);
            }
        } else if *delta > 0 {
            added += *delta as usize;
            if added_lines.len() < 20 {
                added_lines.push(*line);
            }
        }
    }
    for line in removed_lines {
        preview.push('-');
        preview.push_str(line);
        preview.push('\n');
    }
    for line in added_lines {
        preview.push('+');
        preview.push_str(line);
        preview.push('\n');
    }
    DiffSummary {
        added,
        removed,
        preview,
    }
}

/// Scans one project from disk and replaces its stored graph.
pub fn rescan(root: &Path, store: &Store) -> Result<usize, String> {
    let options = fnscope_core::ScanOptions {
        target_dir: root.to_path_buf(),
        ..Default::default()
    };
    let (graph, report) =
        fnscope_core::scan(&options, Path::new("."), chrono::Utc::now().to_rfc3339())
            .map_err(|error| error.to_string())?;
    let display_root = root
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or(".");
    store
        .upsert_graph(root, display_root, "", "", &graph)
        .map_err(|error| error.to_string())?;
    store
        .upsert_scanned_schemas(root, &report.schemas, &report.schema_links)
        .map_err(|error| error.to_string())?;
    Ok(graph.functions.len())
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
    fn write_and_patch_return_a_diff_summary_for_the_ui() {
        let root = temp_root();
        let store = std::sync::Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
        let writer = WriteFileTool::new(root.clone(), std::sync::Arc::clone(&store));
        let result = writer.execute(&ToolCall {
            id: "call-1".to_owned(),
            name: "workspace.write_file".to_owned(),
            args: json!({
                "path": "src/greet.py",
                "content": "def greet(name):\n    return f\"Hello, {name}!\"\n"
            }),
        });
        assert!(result.ok, "{}", result.summary);
        assert_eq!(result.data["linesAdded"], 2);
        assert_eq!(result.data["linesRemoved"], 0);
        assert!(result.data["diff"]
            .as_str()
            .unwrap_or_default()
            .contains("+def greet"));

        let patcher = PatchFileTool::new(root.clone(), std::sync::Arc::clone(&store));
        let result = patcher.execute(&ToolCall {
            id: "call-2".to_owned(),
            name: "workspace.patch_file".to_owned(),
            args: json!({
                "path": "src/greet.py",
                "find": "Hello,",
                "replace": "Hi,"
            }),
        });
        assert!(result.ok, "{}", result.summary);
        assert_eq!(result.data["linesAdded"], 1);
        assert_eq!(result.data["linesRemoved"], 1);
        assert!(result.data["diff"]
            .as_str()
            .unwrap_or_default()
            .contains("+    return f\"Hi, {name}!\""));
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

    #[test]
    fn read_file_reaches_another_registered_root() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let active = std::env::temp_dir().join(format!("fnscope-read-active-{stamp}"));
        let other = std::env::temp_dir().join(format!("fnscope-read-other-{stamp}"));
        fs::create_dir_all(&active).expect("active root");
        fs::create_dir_all(&other).expect("other root");
        fs::write(other.join("caller.rs"), "fn caller() {}\n").expect("caller file");
        let store = Arc::new(Store::open(active.join("fnscope.db")).expect("store"));
        store
            .create_project(
                &other,
                &fnscope_model::ProjectBlueprint {
                    name: "other".to_owned(),
                    language: "Rust".to_owned(),
                    framework: None,
                    database: None,
                    notes: None,
                },
            )
            .expect("register other root");
        let tool = ReadFileTool::new(active.clone()).with_store(Arc::clone(&store));
        let result = tool.execute(&ToolCall {
            id: "call-1".to_owned(),
            name: "workspace.read_file".to_owned(),
            args: json!({ "path": "caller.rs" }),
        });
        assert!(result.ok, "{}", result.summary);
        assert!(result.data["text"]
            .as_str()
            .unwrap_or_default()
            .contains("fn caller"));
        assert!(result.data["root"].as_str().is_some());
        let _ = fs::remove_dir_all(active);
        let _ = fs::remove_dir_all(other);
    }
}

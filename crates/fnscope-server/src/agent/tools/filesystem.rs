//! Workspace-root-contained filesystem tools.
//!
//! `read_file` and `list_dir` are read-only and safe in every mode. Paths are
//! canonicalized and must stay under the scope's scan root.

use fnscope_agent::{spill, Tool, ToolCall, ToolResult, ToolSpec};
use fnscope_store::Store;
use serde_json::{json, Value};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::agent::workspace_sync::WorkspaceSync;

/// Most bytes read from one unpaged file.
const MAX_READ_BYTES: u64 = 96 * 1024;
/// Lines returned when `limit` is omitted.
const DEFAULT_READ_LINES: usize = 400;
/// Largest `limit` a caller may request.
const MAX_READ_LINES: usize = 1_000;
/// Context lines before and after each `workspace.search_file` match.
const SEARCH_CONTEXT_LINES: usize = 2;
/// Matches returned when `maxMatches` is omitted.
const DEFAULT_MAX_MATCHES: usize = 50;
/// Upper bound for one search call.
const MAX_SEARCH_MATCHES: usize = 500;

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
            "Read a UTF-8 text file inside the project or the fnscope-spill temp folder, with line numbers. Use offset and limit to page through large or spilled files.",
            &[
                ("path", "string", true),
                ("offset", "number", false),
                ("limit", "number", false),
            ],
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
        let offset = call
            .args
            .get("offset")
            .and_then(Value::as_u64)
            .map(|value| (value.max(1)) as usize)
            .unwrap_or(1);
        let paged = call.args.get("offset").is_some() || call.args.get("limit").is_some();
        let limit = call
            .args
            .get("limit")
            .and_then(Value::as_u64)
            .map(|value| value.max(1) as usize)
            .unwrap_or(DEFAULT_READ_LINES)
            .min(MAX_READ_LINES);
        let (target, root) = match resolve_file_target(&self.root, self.store.as_ref(), path) {
            Ok(found) => found,
            Err(message) => return ToolResult::failed(message),
        };
        let metadata = match std::fs::metadata(&target) {
            Ok(metadata) => metadata,
            Err(error) => return ToolResult::failed(format!("could not stat {path}: {error}")),
        };
        if metadata.len() > MAX_READ_BYTES && !paged {
            return ToolResult::failed(format!(
                "{path} is larger than {} KB; pass offset and limit to page through it",
                MAX_READ_BYTES / 1024
            ));
        }
        read_target(&target, path, root.as_deref(), offset, limit)
    }
}

/// Resolves a file in the active root, another registered project, or the spill root.
fn resolve_file_target(
    root: &Path,
    store: Option<&Arc<Store>>,
    path: &str,
) -> Result<(PathBuf, Option<String>), String> {
    if let Some(target) = contained(root, path).filter(|target| target.is_file()) {
        return Ok((target, None));
    }
    // The active scope is only one root. The agent may need to read the
    // external caller a breadcrumb pointed at, so try every registered project root.
    if let Some(store) = store {
        let roots = store.list_projects().unwrap_or_default();
        for project in &roots {
            if let Some(candidate) =
                contained(Path::new(&project.root), path).filter(|target| target.is_file())
            {
                return Ok((candidate, Some(project.root.clone())));
            }
        }
    }
    if let Some(target) = contained(&spill::spill_root(), path).filter(|target| target.is_file()) {
        return Ok((target, None));
    }
    Err(format!(
        "path is outside every registered workspace root and the spill directory, or not a file: {path}"
    ))
}

/// Reads a resolved file and renders its line-numbered body.
fn read_target(
    target: &Path,
    path: &str,
    root: Option<&str>,
    offset: usize,
    limit: usize,
) -> ToolResult {
    if !target.is_file() {
        return ToolResult::failed(format!("not a file: {path}"));
    }
    let file = match File::open(target) {
        Ok(file) => file,
        Err(error) => return ToolResult::failed(format!("could not read {path}: {error}")),
    };
    let reader = BufReader::new(file);
    let mut rendered = String::new();
    let mut lines = 0usize;
    let mut line_number = 0usize;
    let mut truncated = false;
    for line in reader.lines() {
        let line = match line {
            Ok(line) => line,
            Err(error) => return ToolResult::failed(format!("could not read {path}: {error}")),
        };
        line_number += 1;
        if line_number < offset {
            continue;
        }
        if lines >= limit {
            truncated = true;
            break;
        }
        rendered.push_str(&format!("{:>4}  {}\n", line_number, line));
        lines += 1;
    }
    if truncated {
        rendered.push_str("… more lines omitted\n");
    }
    ToolResult::done(
        format!("read {path} ({lines} lines)"),
        json!({
            "path": path,
            "lines": lines,
            "offset": offset,
            "limit": limit,
            "truncated": truncated,
            "text": rendered,
            "root": root,
        }),
    )
}

/// Searches one project or spill file for a literal pattern with context lines.
pub struct SearchFileTool {
    root: PathBuf,
    store: Option<Arc<Store>>,
}

impl SearchFileTool {
    /// Builds the tool for one scanned root.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            store: None,
        }
    }

    /// Allows searching files under any registered project root.
    pub fn with_store(mut self, store: Arc<Store>) -> Self {
        self.store = Some(store);
        self
    }
}

impl Tool for SearchFileTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "workspace.search_file",
            "Search one project or fnscope-spill file for a literal pattern and return matching line numbers with surrounding context lines.",
            &[
                ("path", "string", true),
                ("pattern", "string", true),
                ("caseSensitive", "boolean", false),
                ("maxMatches", "number", false),
            ],
        )
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let path = call
            .args
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if path.is_empty() {
            return ToolResult::failed("path is required");
        }
        let pattern = call
            .args
            .get("pattern")
            .and_then(Value::as_str)
            .unwrap_or("");
        if pattern.is_empty() {
            return ToolResult::failed("pattern is required");
        }
        let case_sensitive = call
            .args
            .get("caseSensitive")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let max_matches = call
            .args
            .get("maxMatches")
            .and_then(Value::as_u64)
            .map(|value| value.max(1) as usize)
            .unwrap_or(DEFAULT_MAX_MATCHES)
            .min(MAX_SEARCH_MATCHES);
        let (target, root) = match resolve_file_target(&self.root, self.store.as_ref(), path) {
            Ok(found) => found,
            Err(message) => return ToolResult::failed(message),
        };
        if !target.is_file() {
            return ToolResult::failed(format!("not a file: {path}"));
        }
        let file = match File::open(&target) {
            Ok(file) => file,
            Err(error) => return ToolResult::failed(format!("could not read {path}: {error}")),
        };
        let mut lines = Vec::new();
        for line in BufReader::new(file).lines() {
            match line {
                Ok(line) => lines.push(line),
                Err(error) => return ToolResult::failed(format!("could not read {path}: {error}")),
            }
        }
        let needle = if case_sensitive {
            pattern.to_owned()
        } else {
            pattern.to_lowercase()
        };
        let mut matches = Vec::new();
        let mut total = 0usize;
        for (index, line) in lines.iter().enumerate() {
            let haystack = if case_sensitive {
                line.clone()
            } else {
                line.to_lowercase()
            };
            if !haystack.contains(&needle) {
                continue;
            }
            total += 1;
            if matches.len() >= max_matches {
                continue;
            }
            let start = index.saturating_sub(SEARCH_CONTEXT_LINES);
            let end = (index + SEARCH_CONTEXT_LINES + 1).min(lines.len());
            let mut before = Vec::new();
            for prior in start..index {
                before.push(json!({ "line": prior + 1, "text": lines[prior] }));
            }
            let mut after = Vec::new();
            for next in (index + 1)..end {
                after.push(json!({ "line": next + 1, "text": lines[next] }));
            }
            matches.push(json!({
                "line": index + 1,
                "text": line,
                "before": before,
                "after": after,
            }));
        }
        ToolResult::done(
            format!("{total} match(es) in {path}"),
            json!({
                "path": path,
                "pattern": pattern,
                "caseSensitive": case_sensitive,
                "matches": matches,
                "matchCount": matches.len(),
                "totalMatches": total,
                "truncated": total > matches.len(),
                "root": root,
            }),
        )
    }
}

/// Deletes one spill file strictly inside `<temp_dir>/fnscope-spill/`.
pub struct DeleteTempFileTool;

impl DeleteTempFileTool {
    /// Builds the cleanup tool; it never touches project files.
    pub fn new() -> Self {
        Self
    }
}

impl Default for DeleteTempFileTool {
    fn default() -> Self {
        Self::new()
    }
}

impl Tool for DeleteTempFileTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "workspace.delete_temp_file",
            "Delete one temporary spill file inside the fnscope-spill directory after inspecting it.",
            &[("path", "string", true)],
        )
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let path = call
            .args
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if path.is_empty() {
            return ToolResult::failed("path is required");
        }
        let spill_root = spill::spill_root();
        let Some(target) = contained(&spill_root, path) else {
            return ToolResult::failed(format!(
                "path is not inside the fnscope-spill temp directory: {path}"
            ));
        };
        if !target.is_file() {
            return ToolResult::failed(format!("not a spill file: {path}"));
        }
        if let Err(error) = std::fs::remove_file(&target) {
            return ToolResult::failed(format!("could not delete spill file {path}: {error}"));
        }
        if let Some(parent) = target.parent() {
            let _ = std::fs::remove_dir(parent);
        }
        ToolResult::done(
            format!("deleted temp file {path}"),
            json!({
                "path": path,
                "deleted": true,
                "spillRoot": spill_root.to_string_lossy(),
            }),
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

/// Writes one UTF-8 file and rescans the project graph.
pub struct WriteFileTool {
    root: PathBuf,
    store: Arc<Store>,
    /// When set, the turn owns the scan and this tool only records the change.
    workspace_sync: Option<Arc<WorkspaceSync>>,
}

impl WriteFileTool {
    /// Builds the tool for one root and its store.
    pub fn new(root: impl Into<PathBuf>, store: Arc<Store>) -> Self {
        Self {
            root: root.into(),
            store,
            workspace_sync: None,
        }
    }

    /// Defers the post-write graph refresh to the turn's workspace gate.
    pub(crate) fn with_workspace_sync(mut self, sync: Option<Arc<WorkspaceSync>>) -> Self {
        self.workspace_sync = sync;
        self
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
        let (functions, rescanned) = match self.workspace_sync.as_ref() {
            // The turn-level gate owns the scan now: record the path and let it
            // flush once per batch instead of walking the tree per write.
            Some(sync) => {
                sync.note(std::iter::once(path.to_owned()));
                (None, false)
            }
            None => match rescan(&self.root, &self.store) {
                Ok(count) => (Some(count), true),
                Err(error) => {
                    return ToolResult::failed(format!("wrote {path}, but rescan failed: {error}"))
                }
            },
        };
        let summary = match functions {
            Some(count) => format!("wrote {path} and rescanned ({count} functions)"),
            None => format!("wrote {path} (graph refresh deferred)"),
        };
        ToolResult::done(
            summary,
            json!({
                "path": path,
                "bytes": content.len(),
                "functions": functions,
                "rescan": rescanned,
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
    /// When set, the turn owns the scan and this tool only records the change.
    workspace_sync: Option<Arc<WorkspaceSync>>,
}

impl PatchFileTool {
    /// Builds the tool for one root and its store.
    pub fn new(root: impl Into<PathBuf>, store: Arc<Store>) -> Self {
        Self {
            root: root.into(),
            store,
            workspace_sync: None,
        }
    }

    /// Defers the post-patch graph refresh to the turn's workspace gate.
    pub(crate) fn with_workspace_sync(mut self, sync: Option<Arc<WorkspaceSync>>) -> Self {
        self.workspace_sync = sync;
        self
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
        let (functions, rescanned) = match self.workspace_sync.as_ref() {
            // Same batching rule as write_file: one turn-level scan per batch.
            Some(sync) => {
                sync.note(std::iter::once(path.to_owned()));
                (None, false)
            }
            None => match rescan(&self.root, &self.store) {
                Ok(count) => (Some(count), true),
                Err(error) => {
                    return ToolResult::failed(format!(
                        "patched {path}, but rescan failed: {error}"
                    ))
                }
            },
        };
        let summary = match functions {
            Some(count) => format!("patched {path} and rescanned ({count} functions)"),
            None => format!("patched {path} (graph refresh deferred)"),
        };
        ToolResult::done(
            summary,
            json!({
                "path": path,
                "functions": functions,
                "rescan": rescanned,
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

    fn unique_spill_scope(tag: &str) -> String {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        format!("fs-test-{tag}-{}-{stamp}", std::process::id())
    }

    #[test]
    fn read_file_pages_large_files_only_with_offset_and_limit() {
        let root = temp_root();
        let body: String = (1..=1500)
            .map(|index| format!("line-{index:04} {}\n", "a".repeat(80)))
            .collect();
        fs::write(root.join("src/large.txt"), &body).expect("large file");
        let tool = ReadFileTool::new(&root);
        let refused = tool.execute(&ToolCall {
            id: "call-big".to_owned(),
            name: "workspace.read_file".to_owned(),
            args: json!({ "path": "src/large.txt" }),
        });
        assert!(!refused.ok);
        assert!(
            refused.summary.contains("offset and limit"),
            "{}",
            refused.summary
        );
        let paged = tool.execute(&ToolCall {
            id: "call-page".to_owned(),
            name: "workspace.read_file".to_owned(),
            args: json!({ "path": "src/large.txt", "offset": 10, "limit": 5 }),
        });
        assert!(paged.ok, "{}", paged.summary);
        let text = paged.data["text"].as_str().unwrap_or_default();
        assert!(text.contains("10  line-0010"));
        assert!(text.contains("14  line-0014"));
        assert!(!text.contains("line-0015"));
        assert_eq!(paged.data["lines"], 5);
        assert_eq!(paged.data["offset"], 10);
        assert_eq!(paged.data["truncated"], true);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn read_file_can_page_and_search_a_spill_file_but_not_escape_it() {
        let root = temp_root();
        let scope = unique_spill_scope("read");
        let content: String = (1..=200)
            .map(|index| format!("spill line {index} NEEDLE {index}\n"))
            .collect();
        let spill_path = spill::write_file(&scope, "call.json", &content).expect("spill");
        let spill_text = spill_path.to_string_lossy().into_owned();
        let reader = ReadFileTool::new(&root);
        let read = reader.execute(&ToolCall {
            id: "call-read-spill".to_owned(),
            name: "workspace.read_file".to_owned(),
            args: json!({ "path": spill_text, "offset": 50, "limit": 3 }),
        });
        assert!(read.ok, "{}", read.summary);
        assert!(read.data["text"]
            .as_str()
            .unwrap_or_default()
            .contains("spill line 50"));

        let searcher = SearchFileTool::new(&root);
        let found = searcher.execute(&ToolCall {
            id: "call-search".to_owned(),
            name: "workspace.search_file".to_owned(),
            args: json!({ "path": spill_text, "pattern": "needle 51", "maxMatches": 2 }),
        });
        assert!(found.ok, "{}", found.summary);
        let matches = found.data["matches"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0]["line"], 51);
        assert_eq!(matches[0]["before"].as_array().map(Vec::len), Some(2));
        assert_eq!(matches[0]["after"].as_array().map(Vec::len), Some(2));
        assert_eq!(found.data["totalMatches"], 1);
        assert_eq!(found.data["truncated"], false);

        let outside =
            std::env::temp_dir().join(format!("fnscope-outside-{}.txt", std::process::id()));
        fs::write(&outside, "secret").expect("outside file");
        let escaped = reader.execute(&ToolCall {
            id: "call-escape".to_owned(),
            name: "workspace.read_file".to_owned(),
            args: json!({ "path": outside.to_string_lossy() }),
        });
        assert!(!escaped.ok);
        let _ = fs::remove_file(outside);
        let _ = spill::remove_scope_dir(&scope);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn search_file_reports_case_sensitivity_and_truncates_matches() {
        let root = temp_root();
        fs::write(root.join("src/notes.txt"), "Alpha\nalpha one\nbeta ALPHA\n").expect("notes");
        let tool = SearchFileTool::new(&root);
        let insensitive = tool.execute(&ToolCall {
            id: "call-1".to_owned(),
            name: "workspace.search_file".to_owned(),
            args: json!({ "path": "src/notes.txt", "pattern": "alpha" }),
        });
        assert!(insensitive.ok, "{}", insensitive.summary);
        assert_eq!(insensitive.data["totalMatches"], 3);
        let sensitive = tool.execute(&ToolCall {
            id: "call-2".to_owned(),
            name: "workspace.search_file".to_owned(),
            args: json!({ "path": "src/notes.txt", "pattern": "alpha", "caseSensitive": true }),
        });
        assert!(sensitive.ok);
        assert_eq!(sensitive.data["totalMatches"], 1);
        assert_eq!(sensitive.data["matches"][0]["line"], 2);
        let limited = tool.execute(&ToolCall {
            id: "call-3".to_owned(),
            name: "workspace.search_file".to_owned(),
            args: json!({ "path": "src/notes.txt", "pattern": "a", "maxMatches": 1 }),
        });
        assert_eq!(limited.data["matches"].as_array().map(Vec::len), Some(1));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_write_with_a_workspace_gate_defers_the_rescan_to_the_turn() {
        let root = temp_root();
        let store = std::sync::Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
        let sync = std::sync::Arc::new(crate::agent::workspace_sync::WorkspaceSync::new(
            None,
            "project-test",
        ));
        let writer = WriteFileTool::new(root.clone(), std::sync::Arc::clone(&store))
            .with_workspace_sync(Some(std::sync::Arc::clone(&sync)));
        let result = writer.execute(&ToolCall {
            id: "call-1".to_owned(),
            name: "workspace.write_file".to_owned(),
            args: json!({
                "path": "src/greet.py",
                "content": "def greet(name):\n    return name\n"
            }),
        });
        assert!(result.ok, "{}", result.summary);
        assert_eq!(result.data["rescan"], false);
        assert!(result.data["functions"].is_null());
        assert!(sync.is_dirty());
        // No graph was written: the turn owns the scan now.
        let stored = store.load_graph(&root).expect("graph");
        assert!(stored
            .map(|graph| !graph
                .functions
                .iter()
                .any(|function| function.name == "greet"))
            .unwrap_or(true));
        // One flush clears the batch even without a coordinator attached.
        assert!(sync.flush("tool").is_none());
        assert!(!sync.is_dirty());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn delete_temp_file_only_removes_spill_files() {
        let root = temp_root();
        fs::write(root.join("src/keep.ts"), "export {};\n").expect("keep file");
        let scope = unique_spill_scope("delete");
        let spill_path = spill::write_file(&scope, "call.json", "{}").expect("spill");
        let spill_text = spill_path.to_string_lossy().into_owned();
        let tool = DeleteTempFileTool::new();
        let project_attempt = tool.execute(&ToolCall {
            id: "call-project".to_owned(),
            name: "workspace.delete_temp_file".to_owned(),
            args: json!({ "path": root.join("src/keep.ts").to_string_lossy() }),
        });
        assert!(!project_attempt.ok);
        assert!(root.join("src/keep.ts").is_file());
        let traversal = tool.execute(&ToolCall {
            id: "call-traversal".to_owned(),
            name: "workspace.delete_temp_file".to_owned(),
            args: json!({ "path": format!("{spill_text}/../../keep.txt") }),
        });
        assert!(!traversal.ok);
        let deleted = tool.execute(&ToolCall {
            id: "call-spill".to_owned(),
            name: "workspace.delete_temp_file".to_owned(),
            args: json!({ "path": spill_text }),
        });
        assert!(deleted.ok, "{}", deleted.summary);
        assert!(!spill_path.exists());
        let _ = spill::remove_scope_dir(&scope);
        let _ = fs::remove_dir_all(root);
    }
}

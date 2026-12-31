use fnscope_agent::{spill, Tool, ToolCall, ToolResult, ToolSpec};
use fnscope_store::Store;
use serde_json::{json, Value};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::helpers::*;
use super::runtime::*;

/// Most bytes read from one unpaged file.
pub(super) const MAX_READ_BYTES: u64 = 96 * 1024;
/// Lines returned when `limit` is omitted.
pub(super) const DEFAULT_READ_LINES: usize = 400;
/// Largest `limit` a caller may request.
pub(super) const MAX_READ_LINES: usize = 1_000;
/// Context lines before and after each `workspace.search_file` match.
pub(super) const SEARCH_CONTEXT_LINES: usize = 2;
/// Matches returned when `maxMatches` is omitted.
pub(super) const DEFAULT_MAX_MATCHES: usize = 50;
/// Upper bound for one search call.
pub(super) const MAX_SEARCH_MATCHES: usize = 500;

/// Reads one UTF-8 file with line numbers.
pub struct ReadFileTool {
    pub(super) root: PathBuf,
    pub(super) store: Option<Arc<Store>>,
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
            "Read a targeted range of a UTF-8 text file with line numbers. Prefer startLine/endLine (or offset/limit) and read only the lines you need instead of dumping a whole file.",
            &[
                ("path", "string", true),
                ("offset", "number", false),
                ("limit", "number", false),
                ("startLine", "number", false),
                ("endLine", "number", false),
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
        let start_alias = call
            .args
            .get("startLine")
            .or_else(|| call.args.get("start"))
            .and_then(Value::as_u64)
            .map(|value| value.max(1) as usize);
        let end_alias = call
            .args
            .get("endLine")
            .or_else(|| call.args.get("end"))
            .and_then(Value::as_u64)
            .map(|value| value.max(1) as usize);
        if let (Some(start), Some(end)) = (start_alias, end_alias) {
            if end < start {
                return ToolResult::failed("endLine must be greater than or equal to startLine");
            }
        }
        let offset = start_alias
            .or_else(|| {
                call.args
                    .get("offset")
                    .and_then(Value::as_u64)
                    .map(|value| (value.max(1)) as usize)
            })
            .unwrap_or(1);
        let paged = call.args.get("offset").is_some()
            || call.args.get("limit").is_some()
            || start_alias.is_some()
            || end_alias.is_some();
        let limit = end_alias
            .map(|end| end.saturating_sub(offset) + 1)
            .or_else(|| {
                call.args
                    .get("limit")
                    .and_then(Value::as_u64)
                    .map(|value| value.max(1) as usize)
            })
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
pub(super) fn resolve_file_target(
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
pub(super) fn read_target(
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
    pub(super) root: PathBuf,
    pub(super) store: Option<Arc<Store>>,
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
    pub(super) root: PathBuf,
}

impl ListDirTool {
    /// Builds the tool for one scanned root.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
}

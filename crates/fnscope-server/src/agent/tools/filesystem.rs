#![allow(unused_imports, dead_code)]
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

#[path = "filesystem_parts/core.rs"]
mod core;
#[path = "filesystem_parts/helpers.rs"]
mod helpers;
#[path = "filesystem_parts/runtime.rs"]
mod runtime;
use core::read_target;
use core::resolve_file_target;
pub use core::DeleteTempFileTool;
pub use core::ListDirTool;
pub use core::ReadFileTool;
pub use core::SearchFileTool;
use core::DEFAULT_MAX_MATCHES;
use core::DEFAULT_READ_LINES;
use core::MAX_READ_BYTES;
use core::MAX_READ_LINES;
use core::MAX_SEARCH_MATCHES;
use core::SEARCH_CONTEXT_LINES;
pub(crate) use helpers::contained;
use helpers::diff_summary;
pub use helpers::rescan;
use helpers::DiffSummary;
pub use helpers::PatchFileTool;
pub use helpers::WriteFileTool;
use runtime::normalize_lexically;

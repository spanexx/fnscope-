#![allow(unused_imports, dead_code)]
//! Stack-aware diagnostics command run after a mutation.
//!
//! A command is chosen only when its binary and target exist. Python falls back
//! to `py_compile` when pytest is absent, and a failure never returns an empty
//! error list.

use fnscope_agent::{Diagnostics, DiagnosticsReport, ToolCall};
use fnscope_store::Store;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

#[path = "diagnostics_parts/core.rs"]
mod core;
#[path = "diagnostics_parts/helpers.rs"]
mod helpers;
use core::changed_files;
use core::collect_errors;
use core::detect_language;
use core::has_python_tests;
use core::js_check;
use core::python_binary;
use core::tail_lines;
use core::which;
pub use core::CommandDiagnostics;
use core::DIAGNOSTICS_TIMEOUT;
use core::MAX_ERROR_LINES;
use helpers::search_path;

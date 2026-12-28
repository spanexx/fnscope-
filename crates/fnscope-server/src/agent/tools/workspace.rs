#![allow(unused_imports, dead_code)]
//! Server-owned workspace tools: rescan, codegen and live invoke.
//!
//! These own real side effects. Each one goes through the same permission policy
//! as every other tool, so `plan` mode can deny them without special cases.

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

#[path = "workspace_parts/core.rs"]
mod core;
#[path = "workspace_parts/helpers.rs"]
mod helpers;
use core::is_typescript_target;
use core::simulated_result;
pub(crate) use core::GenerateTool;
pub(crate) use core::InvokeTool;
pub(crate) use core::ScanTool;
use helpers::detect_mode;
use helpers::mode_word;
use helpers::runtime_available;
use helpers::scan_graph;
use helpers::simulate_sequence;
use helpers::typescript_errors;
use helpers::which;
use helpers::with_simulated;

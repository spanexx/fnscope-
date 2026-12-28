#![allow(unused_imports, dead_code)]
//! Rust harness for public, synchronous, non-generic functions with simple arguments.
//!
//! A temporary crate depends on the target crate by path, generates typed JSON
//! decoding, catches panics, captures stdout through Unix file descriptors and
//! emits the shared one-object envelope. The harness is built with a fixed
//! compile budget, then run under the caller's wall-clock limit.

use std::ffi::OsString;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::sandbox;
use super::{apply_clean_env, execute_bounded, Envelope, Preflight, RunLimits, RunTarget, Runner};
use crate::InvokeMode;

#[path = "rust_parts/core.rs"]
mod core;
#[path = "rust_parts/helpers.rs"]
mod helpers;
#[path = "rust_parts/runtime.rs"]
mod runtime;
use core::analyze;
use core::apply_rust_env;
use core::cargo_executable;
use core::find_crate_root;
use core::has_package_table;
use core::host_home;
use core::library_name;
use core::module_path;
use core::package_name;
use core::rust_target_dir;
use core::rustc_executable;
use core::tool_version;
use core::unique_package;
use core::RustAnalysis;
use core::RustParam;
pub(crate) use core::RustRunner;
use helpers::harness_main;
use helpers::harness_manifest;
use helpers::identifier;
use helpers::matching_paren;
use helpers::parse_function;
use helpers::parse_params;
use helpers::rust_string;
use helpers::skip_ws;
use helpers::split_top_level;
use helpers::strict_envelope;
use helpers::workspace_lock;
use runtime::first_lines;

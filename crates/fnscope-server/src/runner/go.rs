#![allow(unused_imports, dead_code)]
//! Go harness for exported, synchronous functions with simple primitive parameters.
//!
//! A temporary module imports the target package by path, generates typed JSON
//! decoding for each parameter, and emits the shared one-object envelope. The
//! harness is built once with a compile budget, then run under the caller's
//! wall-clock limit so a slow build cannot disguise a slow function.

use std::ffi::OsString;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use super::sandbox;
use super::{apply_clean_env, execute_bounded, Envelope, Preflight, RunLimits, RunTarget, Runner};
use crate::InvokeMode;

#[path = "go_parts/core.rs"]
mod core;
#[path = "go_parts/helpers.rs"]
mod helpers;
#[path = "go_parts/runtime.rs"]
mod runtime;
use core::analyze;
use core::apply_go_env;
use core::find_go_mod;
use core::go_env;
use core::go_executable;
use core::go_version;
use core::module_go_version;
use core::module_name;
use core::package_name;
use core::GoAnalysis;
use core::GoEnv;
use core::GoParam;
use core::GoReceiver;
pub(crate) use core::GoRunner;
use helpers::harness_go_mod;
use helpers::identifier;
use helpers::is_supported_param_type;
use helpers::matching_paren;
use helpers::parse_function;
use helpers::parse_params;
use helpers::parse_return;
use helpers::parse_signature;
use helpers::receiver_type_name;
use helpers::skip_ws;
use helpers::split_top_level;
use runtime::first_lines;
use runtime::go_string;
use runtime::harness_main;
use runtime::strict_envelope;

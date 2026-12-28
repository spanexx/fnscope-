#![allow(unused_imports, dead_code)]
//! Optional Docker/Podman containment around the language harnesses.
//!
//! The host builds the same command as the process lane, then `run_bounded`
//! rewrites its program, paths, working directory and environment into one
//! `docker run` invocation. Project files are read-only; only the private
//! scratch directory and a small `/tmp` are writable. The container is removed
//! even when the Rust deadline kills the CLI.

use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crate::InvokeMode;

use super::{execute_bounded, RunLimits, RunTarget};

#[path = "sandbox_parts/core.rs"]
mod core;
#[path = "sandbox_parts/helpers.rs"]
mod helpers;
pub(crate) use core::active;
use core::cleanup;
use core::command_for;
use core::container_name;
use core::default_image;
use core::detect;
use core::ensure_image;
#[cfg(unix)]
use core::host_gid;
#[cfg(unix)]
use core::host_uid;
#[cfg(not(unix))]
use core::host_uid;
use core::image;
pub(crate) use core::image_available;
use core::join_container;
use core::map_arg;
use core::map_path;
use core::map_program;
pub(crate) use core::project_path;
pub(crate) use core::run_bounded;
pub(crate) use core::SandboxKind;
use core::PROJECT;
use core::WORK;
#[cfg(not(unix))]
use helpers::host_gid;

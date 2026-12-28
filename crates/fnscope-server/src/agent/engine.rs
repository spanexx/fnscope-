#![allow(unused_imports, dead_code)]
//! Agent engine kernel: a detachable registry of agent runtimes.
//!
//! fnscope owns the workspace, policy, event log and UI ("the machine"). The
//! active engine is the executive that plans and calls tools ("the OS").
//! Built-in, OpenCode and external NDJSON adapters all plug in through this
//! module so removing one never breaks fnscope.

use crate::agent::opencode::OpencodeManager;
use crate::agent::process::hide_console;
use crate::agent::run::AgentTurnResult;
use crate::agent::trace::Tracer;
use fnscope_agent::AgentEvent;
use fnscope_store::Store;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

#[path = "engine_parts/core.rs"]
mod core;
#[path = "engine_parts/details.rs"]
mod details;
#[path = "engine_parts/extras.rs"]
mod extras;
#[path = "engine_parts/helpers.rs"]
mod helpers;
#[path = "engine_parts/runtime.rs"]
mod runtime;
pub use core::normalize_preference;
use core::resolve_command;
pub use core::valid_engine_id;
pub use core::EngineCapabilities;
pub use core::EngineDescriptor;
pub use core::EngineListResponse;
pub use core::EngineManifest;
pub use core::EngineRegistry;
pub use core::ExternalEngine;
use core::ADAPTER_EXIT_GRACE;
pub use core::EXTERNAL_PROTOCOL;
use core::EXTERNAL_TURN_TIMEOUT;
use core::RESERVED_ENGINE_IDS;
use details::drive_external_adapter;
pub use details::BuiltinDriver;
pub use details::EngineDriver;
pub use extras::event_payload;
use helpers::emit_raw;
use helpers::external_trace_path;
pub use helpers::prune_stale_engines;
use helpers::sanitize_engine_component;
pub use helpers::ExternalTurnInput;
use runtime::clip;
use runtime::kill_adapter;
pub use runtime::run_external_turn;

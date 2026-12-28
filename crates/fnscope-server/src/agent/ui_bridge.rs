#![allow(unused_imports, dead_code)]
//! Server-owned UI command bridge.
//!
//! A frontend tool arms one command, the browser executes it and posts an
//! acknowledgement with its refreshed screen snapshot, and the tool returns that
//! snapshot as its observation. Transport is a trait so SSE/HTTP can be replaced
//! with Tauri IPC or a headless mock without touching the agent loop.

use crate::agent::stream;
use async_trait::async_trait;
use fnscope_agent::AgentEvent;
use fnscope_store::Store;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[path = "ui_bridge_parts/core.rs"]
mod core;
#[path = "ui_bridge_parts/helpers.rs"]
mod helpers;
#[path = "ui_bridge_parts/runtime.rs"]
mod runtime;
use core::command_id_or_new;
use core::pending;
pub use core::reply;
pub use core::reply_ack;
pub use core::BridgeError;
pub use core::MockBridge;
pub use core::MockResponse;
pub use core::SseUiBridge;
pub use core::UiAck;
pub use core::UiBridge;
pub use core::UiBridgeTransport;
pub use core::UiCommand;
pub use core::UiCommandResult;
pub use core::UiImage;
pub use core::ACK_TIMEOUT;
pub use core::TAURI_UI_ACK_EVENT;
pub use core::TAURI_UI_COMMAND_EVENT;
use helpers::TauriAckPayload;
use helpers::TauriCommandPayload;
pub use helpers::TauriIpcBridge;
pub use helpers::TauriIpcRuntime;
use helpers::TauriPending;

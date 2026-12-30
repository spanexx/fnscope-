#![allow(unused_imports, dead_code)]
//! Server-owned assistant turns: one active turn per conversation and a FIFO queue.
//!
//! The controller is the single owner of conversation execution. Human requests
//! preempt watcher auto-continue turns; watcher auto-continue prompts queue behind
//! a busy conversation and are revalidated by the caller after they win a slot.
//! Every turn carries a stable `trn_<hex>` id that is persisted and streamed.

use fnscope_agent::CancelToken;
use fnscope_store::{Store, TurnRecord};
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::oneshot;

#[path = "turns_parts/core.rs"]
mod core;
#[path = "turns_parts/helpers.rs"]
mod helpers;
#[path = "turns_parts/lease.rs"]
mod lease;
#[path = "turns_parts/runtime.rs"]
mod runtime;
pub use core::conversation_key;
use core::fallback_turn_id;
use core::now_rfc3339;
use core::watcher_id_from_origin;
use core::ActiveTurn;
use core::ControllerState;
pub use core::ConversationStatus;
use core::HumanStart;
pub use core::OwnerKind;
use core::QueuedTurn;
pub use core::TurnBusy;
pub use core::TurnCancelReason;
pub use core::TurnController;
pub use core::TurnInfo;
use core::FALLBACK_TURN_COUNTER;
pub use lease::TurnLease;

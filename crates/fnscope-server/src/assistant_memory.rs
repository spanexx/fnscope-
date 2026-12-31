#![allow(unused_imports, dead_code)]
//! Cache-ordered prompt layers and the deterministic session-memory index.
//!
//! The stable system prefix comes first, then the newest verbatim turns, then the
//! recall slot, and only the volatile workspace tail changes every request. The
//! builder is pure so budgets and trims can be tested without a model or a socket.

use std::collections::HashSet;

use fnscope_store::{AssistantMessage as StoredMessage, AssistantSession};
use serde::{Deserialize, Serialize};

use crate::assistant::{self, AssistantBackend, AssistantMessage};

#[cfg(test)]
#[path = "assistant_memory_parts/checkpoint_tests.rs"]
mod checkpoint_tests;
#[path = "assistant_memory_parts/core.rs"]
mod core;
#[path = "assistant_memory_parts/details.rs"]
mod details;
#[path = "assistant_memory_parts/helpers.rs"]
mod helpers;
#[path = "assistant_memory_parts/runtime.rs"]
mod runtime;
#[path = "assistant_memory_parts/window.rs"]
mod window;
pub use core::build_layers;
pub use core::build_layers_with_checkpoint;
pub use core::estimate_tokens;
pub use core::Checkpoint;
pub use core::CultureNotes;
pub use core::LayerBudget;
pub use core::PromptLayers;
pub use core::PromptStats;
pub use core::TurnNote;
pub use core::CHECKPOINT_TOKEN_CAP;
pub use core::CULTURE_TOKEN_CAP;
pub use core::DEFAULT_TOKEN_CEILING;
pub use core::HOT_WINDOW_TOKEN_CAP;
pub use core::MAX_CULTURE_CHARS;
pub use core::MAX_CULTURE_ENTRIES;
use core::MAX_DIRECTIVE_CHARS;
pub use core::MAX_HINTS;
use core::MAX_HINT_CHARS;
use core::MAX_RENDERED_TURNS;
use core::MAX_TURN_SUMMARY_CHARS;
pub use core::RECALL_TOKEN_CAP;
pub use core::STATIC_TOKEN_CAP;
pub use details::compact_culture;
use helpers::cap_culture;
use helpers::clip_chars;
use helpers::compose_prompt;
use helpers::extract_directive;
use helpers::extract_errors;
use helpers::extract_identifiers;
use helpers::first_sentence;
use helpers::history_tokens;
use helpers::looks_like_identifier;
use helpers::push_unique;
use helpers::render_culture;
pub use helpers::render_culture_notes;
use helpers::serialize_capped;
pub use helpers::update_culture;
pub use runtime::scan_memory_hints;

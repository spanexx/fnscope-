#![allow(unused_imports, dead_code)]
//! Curated agent catalog and model/thinking options for the unified settings screen.
//!
//! The catalog is intentionally honest: OpenCode is the one managed engine with
//! a pinned one-click installer; Codex, Claude Code and Kimi are curated external
//! targets whose CLI/adapters must be present before selection. Models are read
//! from the configured OpenAI-compatible `/models` endpoint and OpenCode's cached
//! `/provider` catalog; thinking levels are only shown when advertised.

use super::engine::{EngineCapabilities, EngineRegistry};
use crate::ai_settings::{is_vision_model, AiSettings};
use serde::Serialize;
use serde_json::{json, Value};
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[path = "curated_parts/core.rs"]
mod core;
#[path = "curated_parts/helpers.rs"]
mod helpers;
#[path = "curated_parts/runtime.rs"]
mod runtime;
pub use core::catalog;
use core::external_defaults;
pub use core::parse_opencode_models;
use core::provider_host;
pub use core::provider_label;
pub use core::run_opencode_models;
use core::sort_variants;
use core::variant_rank;
pub use core::AgentCatalogResponse;
pub use core::CatalogCurrent;
use core::CatalogSpec;
pub use core::CuratedEngine;
pub use core::ModelOption;
use core::CURATED;
use core::OPENCODE_MODELS_TIMEOUT;
pub use helpers::fetch_provider_models;
pub use helpers::model_options;
pub use helpers::normalize_thinking;
pub use helpers::opencode_variants;
use helpers::parse_provider_models;
pub use helpers::response;
use helpers::variants_from;
pub use runtime::summary;

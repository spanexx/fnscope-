#![allow(unused_imports, dead_code)]
//! Server-owned blueprint mutations and schema listing.
//!
//! These tools remove the last UI-chip dependency from the agent: schemas,
//! drafts and their links are written through the same store the UI reads.

use fnscope_agent::{Tool, ToolCall, ToolResult, ToolSpec};
use fnscope_model::{DraftFnRecord, FnSchemaEdge, SchemaRecord};
use fnscope_store::Store;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

#[path = "blueprint_parts/core.rs"]
mod core;
#[path = "blueprint_parts/helpers.rs"]
mod helpers;
#[path = "blueprint_parts/runtime.rs"]
mod runtime;
pub use core::DeleteDraftTool;
pub use core::DeleteSchemaTool;
pub use core::EdgeTool;
pub use core::UpsertDraftTool;
pub use core::UpsertSchemaTool;
use helpers::draft_id_hint;
use helpers::edge_target;
use helpers::schema_id_hint;
pub use helpers::CheckBlueprintTool;
pub use helpers::GetDraftTool;
pub use helpers::GetSchemaTool;
pub use helpers::InspectBlueprintTool;
pub use helpers::ListDraftsTool;
pub use helpers::ListSchemasTool;
#[cfg(test)]
pub(crate) use runtime::test_store;

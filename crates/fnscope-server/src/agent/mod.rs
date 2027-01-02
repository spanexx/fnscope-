//! Agent harness transport, persistence and workspace adapters.
//!
//! P0 ships the durable scope/event projection. Later waves add the pure
//! controller, native tool-call adapter, read-only filesystem tools and the
//! live stream.

pub mod ab;
pub mod catalog;
mod catalog_examples;
#[cfg(test)]
mod catalog_goalref_tests;
mod catalog_plan;
mod catalog_shapes;
mod catalog_strategy;
mod catalog_terminal;
pub(crate) mod clock_hooks;
mod clock_tool;
pub(crate) mod code_manifest;
mod code_manifest_hints;
pub mod code_mode;
pub mod code_repl;
pub mod curated;
pub mod diagnostics;
pub mod engine;
pub mod goal_context;
pub mod guidance;
pub(crate) mod maintenance;
pub mod mcp;
pub mod mcp_bridge;
mod mcp_bridge_registry;
pub(crate) mod mode;
pub mod model;
mod model_prompt;
pub mod opencode;
mod opencode_errors;
mod opencode_lifecycle;
mod opencode_tasks;
mod opencode_text;
pub mod orchestrator_tools;
pub mod permission;
#[cfg(test)]
mod plan_traceability_tests;
pub mod process;
pub mod prompt_assembler;
pub(crate) mod question_payload;
mod question_tool;
pub mod recovery;
pub mod run;
pub mod runs;
pub(crate) mod sidecar_errors;
pub mod step_guard;
pub mod store;
pub mod stream;
pub mod subagents;
pub(crate) mod temp_dirs;
pub mod tools;
pub mod trace;
pub mod turns;
pub mod ui_bridge;
pub mod waits;

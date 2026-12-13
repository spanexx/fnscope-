//! Agent harness transport, persistence and workspace adapters.
//!
//! P0 ships the durable scope/event projection. P1 adds the pure controller,
//! the fenced-model adapter, read-only filesystem tools and the live stream.

pub mod catalog;
pub mod diagnostics;
pub mod mcp;
pub mod model;
pub mod permission;
pub mod run;
pub mod runs;
pub mod store;
pub mod stream;
pub mod tools;
pub mod ui_bridge;

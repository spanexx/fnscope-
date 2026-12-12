//! Pure ReAct engine: bounded controller, typed events, validated tool registry.
//!
//! No Axum, SQLite, UI or provider dependency lives here. The server supplies the
//! model, tools, event sink and persistence; tests supply fakes.

pub mod controller;
pub mod events;
pub mod tools;

pub use controller::{
    run, AgentModel, ControllerConfig, ControllerOutcome, EventSink, ModelReply, SealingReason,
    TranscriptMessage,
};
pub use events::AgentEvent;
pub use tools::{Tool, ToolCall, ToolRegistry, ToolResult, ToolSpec};

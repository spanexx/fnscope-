//! Pure ReAct engine: bounded controller, typed events, validated tool registry.
//!
//! No Axum, SQLite, UI or provider dependency lives here. The server supplies the
//! model, tools, event sink and persistence; tests supply fakes.

pub mod controller;
pub mod delegation;
pub mod diagnostics;
pub mod events;
pub mod permission;
pub mod tools;

pub use controller::{
    run, AgentModel, CancelToken, ControllerConfig, ControllerOutcome, EventSink, ModelReply,
    SealingReason, TranscriptMessage,
};
pub use delegation::{
    register_mcp_tools, ExternalHarness, McpClient, McpToolDescriptor, TaskOutcome, TaskRequest,
    TaskTool,
};
pub use diagnostics::{Diagnostics, DiagnosticsReport, NoDiagnostics};
pub use events::{AgentEvent, TaskItem};
pub use permission::{AllowAll, Effect, PermissionGate, PermissionReply, Policy, Rule};
pub use tools::{Tool, ToolCall, ToolRegistry, ToolResult, ToolSpec};

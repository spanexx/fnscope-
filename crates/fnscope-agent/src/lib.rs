//! Pure ReAct engine: bounded controller, typed events, validated tool registry.
//!
//! No Axum, SQLite, UI or provider dependency lives here. The server supplies the
//! model, tools, event sink and persistence; tests supply fakes.

pub mod controller;
pub mod delegation;
pub mod diagnostics;
pub mod events;
pub mod flow;
pub mod permission;
pub mod spill;
pub mod temp_owner;
pub mod todo_types;
pub mod tool;
pub mod tool_names;
pub mod tools;

pub use controller::{
    looks_like_raw_tool_trace, run, AgentModel, CancelToken, ControllerConfig, ControllerOutcome,
    EventSink, ModelReply, SealingReason, TranscriptMessage,
};
pub use delegation::{
    register_mcp_tools, ExternalHarness, McpClient, McpToolDescriptor, TaskOutcome, TaskRequest,
    TaskTool,
};
pub use diagnostics::{Diagnostics, DiagnosticsReport, NoDiagnostics};
pub use events::{AgentEvent, ProviderRetryUpdate, TaskItem};
pub use flow::{flow_run_spec, FlowRunArgs, FLOW_TOOL_NAME};
pub use permission::{
    destructive_shell, AllowAll, Effect, PermissionGate, PermissionReply, Policy, Rule,
};
pub use tool::{
    invoke_fn_spec, todo_write_spec, upsert_draft_spec, upsert_schema_spec, DiscoverHandler,
    DispatchObserver, NoopObserver, TodoWriteHandler, ToolContent, ToolDispatcher, ToolError,
    ToolHandler, ToolObservation, ToolOrigin, ToolRegistry,
};
pub use tools::{Tool, ToolCall, ToolResult, ToolSpec};

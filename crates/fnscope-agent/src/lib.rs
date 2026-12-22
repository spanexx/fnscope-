//! Pure ReAct engine: bounded controller, typed events, validated tool registry.
//!
//! No Axum, SQLite, UI or provider dependency lives here. The server supplies the
//! model, tools, event sink and persistence; tests supply fakes.

pub mod controller;
pub mod delegation;
pub mod diagnostics;
pub mod events;
pub mod flow;
pub mod mutation;
pub mod permission;
pub mod spill;
pub mod tool;
pub mod tool_names;
pub mod tools;

pub use controller::{
    run, AgentModel, CancelToken, ControllerConfig, ControllerOutcome, EventSink, ModelReply,
    SealingReason, TranscriptMessage, WorkspaceFlush,
};
pub use delegation::{
    register_mcp_tools, ExternalHarness, McpClient, McpToolDescriptor, TaskOutcome, TaskRequest,
    TaskTool,
};
pub use diagnostics::{Diagnostics, DiagnosticsReport, NoDiagnostics};
pub use events::{AgentEvent, TaskItem};
pub use flow::{flow_run_spec, FlowRunArgs, FLOW_TOOL_NAME};
pub use permission::{
    destructive_shell, AllowAll, Effect, PermissionGate, PermissionReply, Policy, Rule,
};
pub use tool::{
    expected_shape, invoke_fn_spec, todo_write_spec, upsert_draft_spec, upsert_schema_spec,
    DiscoverHandler, DispatchObserver, NoopObserver, TodoWriteHandler, ToolContent, ToolDispatcher,
    ToolError, ToolHandler, ToolObservation, ToolOrigin, ToolRegistry,
};
pub use tools::{Tool, ToolCall, ToolResult, ToolSpec};

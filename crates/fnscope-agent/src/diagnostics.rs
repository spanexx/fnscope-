//! Post-mutation diagnostics hook.
//!
//! The controller stays language-agnostic: the server supplies the command for
//! the current stack and the controller only decides when to run it.

use crate::tools::ToolCall;
use serde_json::Value;

/// One diagnostic run, already reduced to readable lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagnosticsReport {
    /// Command that produced the report, shown in the `Diagnostics` event.
    pub command: String,
    /// True when the command exited successfully.
    pub ok: bool,
    /// Bounded error lines fed back to the model.
    pub errors: Vec<String>,
    /// External caller and test files this mutation could affect.
    pub checked: Vec<String>,
}

/// Runs the stack's check after a mutating tool succeeds.
pub trait Diagnostics {
    /// Returns `None` when this stack has no check to run.
    fn after_mutation(&mut self, call: &ToolCall, data: &Value) -> Option<DiagnosticsReport>;
}

/// Default hook: mutations seal without a command check.
#[derive(Default)]
pub struct NoDiagnostics;

impl Diagnostics for NoDiagnostics {
    fn after_mutation(&mut self, _call: &ToolCall, _data: &Value) -> Option<DiagnosticsReport> {
        None
    }
}

/// True for tools that change files on disk and therefore need a check.
///
/// Deliberately narrower than [`crate::mutation::is_mutating_tool`]: blueprint,
/// plan and goal mutations change the database, not the files a stack check reads.
pub fn is_mutation(tool: &str) -> bool {
    matches!(
        tool,
        "workspace.write_file" | "workspace.patch_file" | "workspace.generateCode"
    )
}

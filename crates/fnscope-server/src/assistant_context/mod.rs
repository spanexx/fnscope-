//! Bounded prompt context for the workspace assistant.
//!
//! This module owns the prompt text the model sees for a selected function or
//! for a whole scope: the limits, the context summary and the renderer. Callers
//! use this facade; the private modules own the details.

use serde::Serialize;

mod function;
mod refs;
mod render;
mod scope;
#[cfg(test)]
mod tests;

/// Source is always included, but a very large function is trimmed from the middle.
pub const MAX_SOURCE_CHARS: usize = 12_000;
/// Most callers described in one prompt.
pub const MAX_CALLERS: usize = 12;
/// Most distinct callees described in one prompt.
pub const MAX_CALLEES: usize = 12;
/// Most steps described in one prompt.
pub const MAX_STEPS: usize = 40;
/// Most extra neighbour records requested with one question.
pub const MAX_INCLUDED: usize = 3;

/// Context disclosure returned with every answer, so the UI can show what was sent.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssistantContextSummary {
    /// Selected function id; empty on a scope-level turn.
    pub fn_id: String,
    /// Selected function name, or the project label on a scope-level turn.
    pub name: String,
    /// True when no function was selected.
    pub scope_only: bool,
    /// Whether the selected source was part of the prompt.
    pub source_included: bool,
    /// Whether a large source was trimmed.
    pub source_truncated: bool,
    /// Number of callers included.
    pub callers: usize,
    /// Number of callees included.
    pub callees: usize,
    /// Number of steps included.
    pub steps: usize,
    /// Number of extra neighbour records included.
    pub included: usize,
}

pub use function::build_context;
pub use refs::{resolve_context_refs, CONTEXT_REF_BUDGET, MAX_CONTEXT_REFS};
pub(crate) use render::clip;
pub use scope::build_scope_context;

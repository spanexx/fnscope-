//! Bounded prompt context for the workspace assistant.
//!
//! One typed assembler owns the prompt text the model sees: sections carry
//! provenance and line claims, one pass dedupes overlapping content, and one
//! inline budget moves overflow into a temporary spill file.

use serde::Serialize;

mod assemble;
#[cfg(test)]
mod assemble_tests;
mod breadcrumbs;
mod budget;
mod clock;
#[cfg(test)]
mod fixtures;
mod function;
mod goal_pointer;
#[cfg(test)]
mod quote_comment_tests;
mod quotes;
mod ref_sections;
mod refs;
mod render;
mod scope;
mod screen;
mod sections;
#[cfg(test)]
mod store_tests;
#[cfg(test)]
mod tests;
mod workbench;

/// Longest inline context prompt. Overflow is written to a spill file.
pub const MAX_INLINE_CONTEXT_CHARS: usize = 40_000;
/// Most extra neighbour records requested with one question.
pub const MAX_INCLUDED: usize = 3;

/// Context disclosure returned with every answer, so the UI can show what was sent.
#[derive(Clone, Debug, Default, Serialize)]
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
    /// Whether any part of the selected function source was left out inline.
    pub source_truncated: bool,
    /// Number of callers included.
    pub callers: usize,
    /// Number of callees included.
    pub callees: usize,
    /// Number of steps included.
    pub steps: usize,
    /// Number of extra neighbour records included.
    pub included: usize,
    /// Context parts suppressed as duplicates of another part.
    #[serde(default)]
    pub deduped: Vec<String>,
    /// Context parts not fully inlined, in priority order.
    #[serde(default)]
    pub omitted_inline: Vec<String>,
    /// Spill file written for the overflow; absent when everything fit inline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spilled: Option<ContextSpill>,
}

/// Spill file summary returned when context overflowed the inline budget.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextSpill {
    /// Absolute path of the complete assembled context file.
    pub path: String,
    /// Characters in the spill file.
    pub chars: usize,
    /// Lines in the spill file.
    pub lines: usize,
}

pub use assemble::{
    assemble_context, prepare, Assembled, FinishInput, PrepareInput, Prepared, QuotedFileRange,
};
pub use function::build_context;
pub use refs::{resolve_context_refs, MAX_CONTEXT_REFS};
pub use scope::build_scope_context;

/// Saved API workbench summary used by both the prompt assembler and tool tests.
pub fn saved_workbench_summary(
    store: &std::sync::Arc<fnscope_store::Store>,
    root: &std::path::Path,
) -> Option<String> {
    workbench::saved_summary(store, root)
}

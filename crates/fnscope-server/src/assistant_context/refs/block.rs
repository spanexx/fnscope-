//! Typed explicit-target blocks handed to the assembler.

use super::super::sections::Claim;

/// One resolved `@` target block before dedupe and budget.
#[derive(Clone, Debug)]
pub(crate) struct RefBlock {
    pub kind: String,
    pub id: String,
    /// Display name used in the summary label.
    pub name: String,
    /// Complete body (empty for file targets, rendered by [`super::file`]).
    pub body: String,
    /// Verbatim source lines included in `body`.
    pub claims: Vec<Claim>,
    /// Resolved goal id for `goal` targets.
    pub goal_id: Option<String>,
    /// Resolved skill id for `skill` targets.
    pub skill_id: Option<String>,
    /// True for the `project` scope-index block.
    pub is_scope: bool,
    /// True for the `view` one-line block.
    pub is_view: bool,
    /// File target payload.
    pub file: Option<FileTarget>,
}

/// A `file` target: scanned functions and the complete file text when readable.
#[derive(Clone, Debug)]
pub(crate) struct FileTarget {
    pub functions: Vec<FileFunction>,
    pub text: Result<String, String>,
}

/// One scanned function in a file target.
#[derive(Clone, Debug)]
pub(crate) struct FileFunction {
    pub id: String,
    pub name: String,
    pub module: String,
    pub line: usize,
}

//! Scope-level context used before a function is selected.

use std::collections::HashSet;

use fnscope_model::FnGraph;

use super::AssistantContextSummary;

/// Builds the scope-level context used before a function is selected.
///
/// The operator creates the first schema on an empty project, so requiring a
/// function keeps the shared store reachable exactly when it is needed.
pub fn build_scope_context(
    graph: &FnGraph,
    scope_label: &str,
) -> (String, AssistantContextSummary) {
    let file_count = graph
        .functions
        .iter()
        .map(|function| function.file_path.as_str())
        .collect::<HashSet<_>>()
        .len();
    let mut prompt = format!(
        "Scope: {scope_label} ({} functions, {file_count} files)\n\n\
         No function is selected. The user may ask for an operator action.\n",
        graph.functions.len()
    );
    if graph.functions.is_empty() {
        prompt.push_str(
            "The project has no scanned functions yet; schemas and drafts may still be authored.\n",
        );
    } else {
        prompt.push_str(&scope_index_block(graph));
    }
    let summary = AssistantContextSummary {
        name: scope_label.to_owned(),
        scope_only: true,
        ..AssistantContextSummary::default()
    };
    (prompt, summary)
}

/// The complete function index shared by the scope context and project targets.
pub(crate) fn scope_index_block(graph: &FnGraph) -> String {
    if graph.functions.is_empty() {
        return "The project has no scanned functions yet.\n".to_owned();
    }
    let mut out = String::from("Function index:\n");
    for function in &graph.functions {
        out.push_str(&format!(
            "- {}() \u{b7} module {} \u{b7} id {}\n",
            function.name, function.module, function.id
        ));
    }
    out
}

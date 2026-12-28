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
        prompt.push_str("Function index (first 60):\n");
        for function in graph.functions.iter().take(60) {
            prompt.push_str(&format!(
                "- {}() \u{b7} module {} \u{b7} id {}\n",
                function.name, function.module, function.id
            ));
        }
        if graph.functions.len() > 60 {
            prompt.push_str("…more functions omitted\n");
        }
    }
    let summary = AssistantContextSummary {
        fn_id: String::new(),
        name: scope_label.to_owned(),
        scope_only: true,
        source_included: false,
        source_truncated: false,
        callers: 0,
        callees: 0,
        steps: 0,
        included: 0,
    };
    (prompt, summary)
}

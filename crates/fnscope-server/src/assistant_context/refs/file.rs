//! File target block with line-level coverage against already-shown sources.

use std::collections::HashSet;

use super::super::sections::{split_chunks, Chunk, Coverage};
use super::block::FileTarget;

/// Rendered file block plus duplicate notes for the summary.
pub(crate) struct FileRendered {
    pub body: String,
    pub deduped: Vec<String>,
}

/// Renders a file target: already-included functions and already-shown source
/// lines are suppressed with explicit markers.
pub(crate) fn render_file_block(
    id: &str,
    target: &FileTarget,
    coverage: &Coverage,
    scope_index_present: bool,
    included_functions: &HashSet<String>,
) -> FileRendered {
    let mut out = format!("Context target: file `{id}`\n");
    let mut deduped = Vec::new();
    if target.functions.is_empty() {
        out.push_str("No scanned functions in this file.\n");
    } else if scope_index_present {
        out.push_str("Functions in file: already listed in the scope function index above.\n");
        deduped.push(format!(
            "file target {id} function list (scope index already lists them)"
        ));
    } else {
        let remaining: Vec<_> = target
            .functions
            .iter()
            .filter(|function| !included_functions.contains(&function.id))
            .collect();
        if remaining.is_empty() {
            out.push_str("Functions in file: all included above.\n");
            deduped.push(format!(
                "file target {id} function list (all included above)"
            ));
        } else {
            if remaining.len() < target.functions.len() {
                deduped.push(format!(
                    "file target {id} function list ({} listed functions already included above)",
                    target.functions.len() - remaining.len()
                ));
            }
            out.push_str("Functions in file:\n");
            for function in remaining {
                out.push_str(&format!(
                    "- {} ({}) line {} id {}\n",
                    function.name, function.module, function.line, function.id
                ));
            }
        }
    }
    match &target.text {
        Ok(text) => {
            let chunks = split_chunks(id, 1, text, coverage);
            let total_lines = text.lines().count();
            let has_covered = chunks
                .iter()
                .any(|chunk| matches!(chunk, Chunk::Covered { .. }));
            if has_covered {
                out.push_str(&format!(
                    "Source excerpt (lines 1-{total_lines}; ranges already shown above are skipped):\n"
                ));
            } else {
                out.push_str(&format!("Source excerpt (lines 1-{total_lines}):\n"));
            }
            for chunk in &chunks {
                match chunk {
                    Chunk::Lines { text, .. } => {
                        out.push_str(text);
                        out.push('\n');
                    }
                    Chunk::Covered { start, end } => {
                        let label = if start == end {
                            format!("line {start}")
                        } else {
                            format!("lines {start}-{end}")
                        };
                        out.push_str(&format!("… [{label} already shown above]\n"));
                        deduped.push(format!(
                            "file target {id} source {label} (already shown above)"
                        ));
                    }
                }
            }
        }
        Err(error) => {
            out.push_str(&format!("Source excerpt unavailable: {error}\n"));
        }
    }
    FileRendered { body: out, deduped }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assistant_context::refs::block::FileFunction;
    use crate::assistant_context::sections::Claim;

    fn function(id: &str) -> FileFunction {
        FileFunction {
            id: id.to_owned(),
            name: id.to_owned(),
            module: "src".to_owned(),
            line: 1,
        }
    }

    #[test]
    fn file_block_lists_only_unincluded_functions_and_marks_covered_lines() {
        let target = FileTarget {
            functions: vec![function("a"), function("b")],
            text: Ok("one\ntwo\nthree\nfour\nfive\n".to_owned()),
        };
        let mut coverage = Coverage::default();
        coverage.add(&[
            Claim {
                path: "src/a.ts".to_owned(),
                line: 2,
                text: "two".to_owned(),
            },
            Claim {
                path: "src/a.ts".to_owned(),
                line: 3,
                text: "three".to_owned(),
            },
        ]);
        let mut included = HashSet::new();
        included.insert("a".to_owned());
        let rendered = render_file_block("src/a.ts", &target, &coverage, false, &included);
        assert!(rendered.body.contains("- b (src) line 1 id b"));
        assert!(!rendered.body.contains("- a (src)"));
        assert!(rendered.deduped.iter().any(
            |entry| entry.contains("function list (1 listed functions already included above)")
        ));
        assert!(rendered
            .body
            .contains("one\n… [lines 2-3 already shown above]\nfour\nfive"));
        assert!(rendered
            .deduped
            .iter()
            .any(|entry| entry.contains("source lines 2-3 (already shown above)")));
    }

    #[test]
    fn file_block_omits_the_function_list_when_a_scope_index_is_present() {
        let target = FileTarget {
            functions: vec![function("a"), function("b")],
            text: Ok("one\n".to_owned()),
        };
        let coverage = Coverage::default();
        let included = HashSet::new();
        let rendered = render_file_block("src/a.ts", &target, &coverage, true, &included);
        assert!(rendered
            .body
            .contains("Functions in file: already listed in the scope function index above."));
        assert!(rendered
            .deduped
            .iter()
            .any(|entry| entry.contains("function list (scope index already lists them)")));
        assert!(rendered.body.contains("Source excerpt (lines 1-1):\none"));
    }

    #[test]
    fn file_block_marks_a_file_whose_functions_are_all_included() {
        let target = FileTarget {
            functions: vec![function("a")],
            text: Ok("one\n".to_owned()),
        };
        let coverage = Coverage::default();
        let included = HashSet::from(["a".to_owned()]);
        let rendered = render_file_block("src/a.ts", &target, &coverage, false, &included);
        assert!(rendered
            .body
            .contains("Functions in file: all included above."));
        assert!(rendered
            .deduped
            .iter()
            .any(|entry| entry.contains("function list (all included above)")));
    }
}

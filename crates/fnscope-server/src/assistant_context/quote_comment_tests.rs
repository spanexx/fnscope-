//! Quote comments travel into the assembled prompt context with their lines.

use super::fixtures::{finish_with, graph, prepare_basic, unique_name};
use super::*;

#[test]
fn quote_comment_is_included_in_the_prompt_context() {
    let graph = graph();
    let quoted = [QuotedFileRange {
        id: "src/target.ts:10-10".to_owned(),
        path: "src/target.ts".to_owned(),
        start_line: 10,
        end_line: 10,
        text: "const value = 1;".to_owned(),
        comment: "Why is this guard needed?".to_owned(),
    }];
    let prepared = prepare_basic(&graph, "target", &quoted, None, None, None);
    let assembled = finish_with(
        prepared,
        None,
        None,
        &unique_name("unused"),
        "none.md",
        MAX_INLINE_CONTEXT_CHARS,
    );
    assert!(assembled
        .context
        .contains("User comment: Why is this guard needed?"));
    assert!(assembled
        .context
        .contains("Quoted file range attached by the user: `src/target.ts` lines 10"));
}

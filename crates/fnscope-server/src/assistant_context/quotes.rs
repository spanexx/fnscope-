//! Typed quoted-range sections with line-level dedupe against source claims.

use std::collections::HashSet;

use super::sections::{
    claims_for_lines, covered_ranges, ranges_label, split_chunks, Chunk, Coverage, Section, Target,
    RANK_QUOTES,
};
use super::QuotedFileRange;

/// Builds one section per quoted range, filtering lines already shown by
/// function sources or earlier quotes. Line text must match exactly (trimmed),
/// so unsaved editor edits are never suppressed.
pub(super) fn build_quote_sections(
    quotes: &[QuotedFileRange],
    coverage: &mut Coverage,
    deduped: &mut Vec<String>,
    sections: &mut Vec<Section>,
) -> Result<(), String> {
    let mut seen: HashSet<(String, usize, usize)> = HashSet::new();
    for (index, quote) in quotes.iter().enumerate() {
        let path = quote.path.trim();
        if path.is_empty() {
            return Err("quoted range path is required".to_owned());
        }
        let start = quote.start_line.max(1);
        let end = quote.end_line.max(start);
        let last_line_offset = quote.text.lines().count().saturating_sub(1);
        if start.checked_add(last_line_offset).is_none() {
            return Err(format!("quoted range `{path}` line numbers are too large"));
        }
        if !seen.insert((path.to_owned(), start, end)) {
            deduped.push(format!(
                "quoted `{path}` lines {} (duplicate quote)",
                range_text(start, end)
            ));
            continue;
        }
        let header = format!(
            "Quoted file range attached by the user: `{path}` lines {}",
            range_text(start, end)
        );
        let mut body = header;
        let comment = quote.comment.trim();
        if !comment.is_empty() {
            body.push_str("\nUser comment: ");
            body.push_str(comment);
        }
        if quote.text.trim().is_empty() {
            body.push_str("\n(text not provided)");
        } else {
            let chunks = split_chunks(path, start, &quote.text, coverage);
            let covered = covered_ranges(&chunks);
            let has_lines = chunks
                .iter()
                .any(|chunk| matches!(chunk, Chunk::Lines { .. }));
            if !has_lines {
                body.push_str(
                    "\n(quote text suppressed as a duplicate: it is already shown verbatim in another context block.)",
                );
            } else {
                for chunk in &chunks {
                    match chunk {
                        Chunk::Lines { text, .. } => {
                            body.push('\n');
                            body.push_str(text);
                        }
                        Chunk::Covered { start, end } => {
                            body.push_str(&format!(
                                "\n… [lines {} already shown verbatim]",
                                range_text(*start, *end)
                            ));
                        }
                    }
                }
            }
            if !covered.is_empty() {
                deduped.push(format!(
                    "quoted `{path}` lines {} (already shown verbatim)",
                    ranges_label(&covered)
                ));
            }
            let claims = claims_for_lines(path, start, &quote.text);
            coverage.add(&claims);
        }
        sections.push(Section::new(
            format!("quote-{index}"),
            Target::Quote {
                path: path.to_owned(),
                start_line: start,
                end_line: end,
            },
            format!("quoted `{path}` lines {}", range_text(start, end)),
            RANK_QUOTES,
            index,
            body,
            Vec::new(),
        ));
    }
    Ok(())
}

fn range_text(start: usize, end: usize) -> String {
    if start == end {
        format!("{start}")
    } else {
        format!("{start}-{end}")
    }
}

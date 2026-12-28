//! Inline priority budget and temporary-file spill for assembled context.

use std::collections::HashMap;

use super::sections::Section;
use super::ContextSpill;

/// Smallest head slice kept when a section crosses the inline budget.
const MIN_PARTIAL_CHARS: usize = 200;
/// Marker appended to a section cut by the inline budget.
const CUT_MARKER: &str = "\n…[continued in the context spill]";

/// Where the spill file is written when the inline budget overflows.
pub(crate) struct SpillTarget<'a> {
    /// Execution-scope folder under the shared spill root (`s12`, `context`).
    pub scope: &'a str,
    /// File name inside the folder (`context-s12.md`).
    pub file: &'a str,
    /// Scope label shown in the spill title.
    pub scope_label: &'a str,
}

/// Result of applying the inline budget to the ordered sections.
pub(crate) struct Budgeted {
    pub context: String,
    pub omitted_inline: Vec<String>,
    pub spilled: Option<ContextSpill>,
    /// Section ids that are not fully inline (fully or partly spilled).
    pub not_inline: HashMap<String, usize>,
    /// Characters of each partially inlined section body kept inline.
    pub inline_chars: HashMap<String, usize>,
}

/// Applies the single inline budget to sections already ordered by priority.
pub(crate) fn apply(sections: &[Section], max_chars: usize, spill: &SpillTarget<'_>) -> Budgeted {
    let max_chars = max_chars.max(1);
    let full = join_sections(sections.iter().map(|section| section.body.as_str()));
    if full.chars().count() <= max_chars {
        // Nothing was cut: every section is fully inline (recorded so callers
        // can tell a complete selected source from a partially inlined one).
        let inline_chars = sections
            .iter()
            .map(|section| (section.id.clone(), section.body.trim().chars().count()))
            .collect();
        return Budgeted {
            context: full,
            omitted_inline: Vec::new(),
            spilled: None,
            not_inline: HashMap::new(),
            inline_chars,
        };
    }

    let (spill_text, spill_starts) = render_spill(spill.scope_label, sections);
    let spill_chars = spill_text.chars().count();
    let spill_lines = spill_text.lines().count();
    let written = fnscope_agent::spill::write_file(spill.scope, spill.file, &spill_text);
    let spilled = written.as_ref().ok().map(|path| ContextSpill {
        path: path.to_string_lossy().replace('\\', "/"),
        chars: spill_chars,
        lines: spill_lines,
    });
    let spill_error = written.as_ref().err().map(std::io::Error::to_string);

    let mut available = max_chars;
    let mut best: Option<(String, String, Selection)> = None;
    for _ in 0..6 {
        let selection = select_inline(sections, available);
        let header = render_header(
            sections,
            &selection,
            &spill_starts,
            spilled.as_ref(),
            spill_error.as_deref(),
        );
        let header_chars = header.chars().count();
        let body_chars = selection.inline.chars().count();
        let gap = if header.is_empty() { 0 } else { 2 };
        let total = header_chars + gap + body_chars;
        let context = if header.is_empty() {
            selection.inline.clone()
        } else {
            format!("{header}\n\n{}", selection.inline)
        };
        best = Some((context, header, selection));
        if total <= max_chars {
            break;
        }
        let excess = total - max_chars;
        available = available.saturating_sub(excess.max(1));
    }
    let (mut context, _header, selection) =
        best.unwrap_or_else(|| (String::new(), String::new(), select_inline(sections, 0)));
    if context.chars().count() > max_chars {
        context = context.chars().take(max_chars).collect();
    }
    let omitted_inline = sections
        .iter()
        .filter(|section| selection.states.get(&section.id) != Some(&State::Full))
        .map(|section| section.label.clone())
        .collect();
    Budgeted {
        context,
        omitted_inline,
        spilled,
        not_inline: selection.not_inline_ids,
        inline_chars: selection.inline_chars,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Full,
    Partial,
    Omitted,
}

struct Selection {
    inline: String,
    states: HashMap<String, State>,
    not_inline_ids: HashMap<String, usize>,
    inline_chars: HashMap<String, usize>,
}

/// Walks sections in priority order filling the available inline characters.
fn select_inline(sections: &[Section], available: usize) -> Selection {
    let mut inline = String::new();
    let mut used = 0usize;
    let mut states: HashMap<String, State> = HashMap::new();
    let mut not_inline_ids = HashMap::new();
    let mut inline_chars = HashMap::new();
    let mut open = true;
    for section in sections {
        let body = section.body.trim();
        let body_chars = body.chars().count();
        if !open {
            states.insert(section.id.clone(), State::Omitted);
            not_inline_ids.insert(section.id.clone(), 0);
            continue;
        }
        let sep = if inline.is_empty() { 0 } else { 2 };
        let remaining = available.saturating_sub(used + sep);
        if body_chars <= remaining {
            if !inline.is_empty() {
                inline.push_str("\n\n");
            }
            inline.push_str(body);
            used += sep + body_chars;
            states.insert(section.id.clone(), State::Full);
            inline_chars.insert(section.id.clone(), body_chars);
            continue;
        }
        open = false;
        let marker_chars = CUT_MARKER.chars().count();
        if remaining >= MIN_PARTIAL_CHARS + marker_chars {
            let keep = remaining - marker_chars;
            if !inline.is_empty() {
                inline.push_str("\n\n");
            }
            let head: String = body.chars().take(keep).collect();
            inline.push_str(head.trim_end());
            inline.push_str(CUT_MARKER);
            used += sep + keep + marker_chars;
            states.insert(section.id.clone(), State::Partial);
            inline_chars.insert(section.id.clone(), keep);
            not_inline_ids.insert(section.id.clone(), keep);
        } else {
            states.insert(section.id.clone(), State::Omitted);
            not_inline_ids.insert(section.id.clone(), 0);
        }
    }
    Selection {
        inline,
        states,
        not_inline_ids,
        inline_chars,
    }
}

fn join_sections<'a>(bodies: impl Iterator<Item = &'a str>) -> String {
    bodies
        .map(str::trim)
        .filter(|body| !body.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Renders the complete deduped context for the spill file plus each section's
/// starting line in that file.
fn render_spill(scope_label: &str, sections: &[Section]) -> (String, Vec<usize>) {
    let outline_lines = sections.len() + 3;
    let mut body = String::new();
    let mut starts = Vec::with_capacity(sections.len());
    for (index, section) in sections.iter().enumerate() {
        if !body.is_empty() {
            body.push_str("\n\n");
        }
        let relative = body.lines().count() + 1;
        starts.push(outline_lines + relative);
        body.push_str(&format!(
            "## [{}] {}\n{}",
            index + 1,
            section.label,
            section.body.trim()
        ));
    }
    let mut out = format!(
        "Context spill — complete assembled context for scope \"{scope_label}\"\nSections:\n"
    );
    for (index, section) in sections.iter().enumerate() {
        out.push_str(&format!(
            "- line {}: {} ({} chars)\n",
            starts[index],
            section.label,
            section.body.trim().chars().count()
        ));
    }
    out.push('\n');
    out.push_str(&body);
    out.push('\n');
    (out, starts)
}

/// Inline header pointing at the spill file and naming every omitted section.
fn render_header(
    sections: &[Section],
    selection: &Selection,
    starts: &[usize],
    spilled: Option<&ContextSpill>,
    error: Option<&str>,
) -> String {
    let not_full: Vec<usize> = sections
        .iter()
        .enumerate()
        .filter(|(_, section)| selection.states.get(&section.id) != Some(&State::Full))
        .map(|(index, _)| index)
        .collect();
    if not_full.is_empty() {
        return String::new();
    }
    let mut header = String::new();
    match (spilled, error) {
        (Some(spill), _) => {
            header.push_str(&format!(
                "CONTEXT SPILL — the inline prompt keeps the highest-priority context. The complete assembled context ({} chars, {} lines) is saved at:\n{}\nNot inlined here (read on demand):\n",
                spill.chars, spill.lines, spill.path
            ));
            for index in &not_full {
                let section = &sections[*index];
                let note = match selection.states.get(&section.id) {
                    Some(State::Partial) => " (partially inlined; rest starts here)",
                    _ => "",
                };
                header.push_str(&format!(
                    "- {} — line {}{note}\n",
                    section.label, starts[*index]
                ));
            }
            let path = &spill.path;
            header.push_str(&format!(
                "Read with workspace.read_file {{ path: \"{path}\", offset: <line>, limit: 2000 }} or workspace.search_file {{ path: \"{path}\", pattern: \"<heading>\" }}; workspace.delete_temp_file removes it when finished."
            ));
        }
        (None, Some(error)) => {
            header.push_str(&format!(
                "CONTEXT SPILL — the overflow could not be written to a temp file ({error}). Not inlined here (priority order):\n"
            ));
            for index in &not_full {
                header.push_str(&format!("- {}\n", sections[*index].label));
            }
        }
        (None, None) => {}
    }
    header
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assistant_context::sections::Target;

    fn section(id: &str, rank: u16, body: String) -> Section {
        Section::new(id, Target::Focus, id, rank, 0, body, Vec::new())
    }

    #[test]
    fn select_inline_keeps_the_first_non_fitting_section_head_and_omits_the_rest() {
        let sections = vec![
            section("small", 10, "S".repeat(100)),
            section("big", 20, "B".repeat(1000)),
            section("later", 30, "L".repeat(100)),
        ];
        let selection = select_inline(&sections, 500);
        assert_eq!(selection.states.get("small"), Some(&State::Full));
        assert_eq!(selection.states.get("big"), Some(&State::Partial));
        assert_eq!(selection.states.get("later"), Some(&State::Omitted));
        assert!(selection.inline.contains(&"S".repeat(100)));
        assert!(selection.inline.ends_with(CUT_MARKER));
        let kept = selection.inline_chars.get("big").copied().unwrap_or(0);
        assert!(kept >= MIN_PARTIAL_CHARS);
        assert!(!selection.inline.contains(&"L".repeat(10)));
    }

    #[test]
    fn select_inline_omits_a_section_when_less_than_the_200_char_floor_remains() {
        let sections = vec![
            section("small", 10, "S".repeat(400)),
            section("big", 20, "B".repeat(100)),
            section("tiny", 30, "T".repeat(10)),
        ];
        // 400 chars plus the separator leaves 98 < 200 + marker: omit it whole.
        let selection = select_inline(&sections, 500);
        assert_eq!(selection.states.get("small"), Some(&State::Full));
        assert_eq!(selection.states.get("big"), Some(&State::Omitted));
        assert_eq!(selection.states.get("tiny"), Some(&State::Omitted));
        assert!(selection.inline.ends_with(&"S".repeat(400)));
    }
}

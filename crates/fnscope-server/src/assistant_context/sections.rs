//! Typed prompt-context sections, provenance and line-level coverage.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

/// Priority ranks; lower numbers are considered for the inline prompt first.
pub(crate) const RANK_QUOTES: u16 = 10;
/// Mention / working-focus note.
pub(crate) const RANK_FOCUS: u16 = 15;
/// Replied-message excerpt.
pub(crate) const RANK_REPLY: u16 = 18;
/// Explicit `@` targets, in request order.
pub(crate) const RANK_REFS: u16 = 20;
/// Selected function or scope base context.
pub(crate) const RANK_SELECTED: u16 = 30;
/// Cross-scope breadcrumbs for the selected function.
pub(crate) const RANK_BREADCRUMBS: u16 = 35;
/// Screen snapshot plus boundary brief.
pub(crate) const RANK_SNAPSHOT: u16 = 40;
/// Terminal digest.
pub(crate) const RANK_TERMINAL: u16 = 45;
/// API workbench saved records.
pub(crate) const RANK_WORKBENCH: u16 = 48;
/// Goal workspace pointer.
pub(crate) const RANK_GOAL_POINTER: u16 = 50;
/// Read-only clock and work receipt deltas.
pub(crate) const RANK_CLOCK: u16 = 52;

/// Provenance target of one section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Function(String),
    File(String),
    Scope(String),
    Schema(String),
    Draft(String),
    Type(String),
    Annotation(String),
    Goal(String),
    Skill(String),
    Project,
    View(String),
    Quote {
        path: String,
        start_line: usize,
        end_line: usize,
    },
    Screen,
    GoalPointer,
    Clock,
    Focus,
    Reply,
    Terminal,
    Breadcrumbs,
}

/// One verbatim source line included in a section body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Claim {
    pub path: String,
    /// 1-based line number in the original file.
    pub line: usize,
    /// Line text with the trailing newline (and `\r`) removed.
    pub text: String,
}

/// One prompt section: provenance, priority, complete body and line claims.
#[derive(Clone, Debug)]
pub(crate) struct Section {
    /// Stable key used in the spill outline and tests.
    pub id: String,
    pub target: Target,
    /// Human label shown in the summary and spill header.
    pub label: String,
    pub rank: u16,
    /// Insertion order; stable tie-break inside one rank.
    pub order: usize,
    pub body: String,
    pub claims: Vec<Claim>,
}

impl Section {
    pub fn new(
        id: impl Into<String>,
        target: Target,
        label: impl Into<String>,
        rank: u16,
        order: usize,
        body: impl Into<String>,
        claims: Vec<Claim>,
    ) -> Self {
        Self {
            id: id.into(),
            target,
            label: label.into(),
            rank,
            order,
            body: body.into(),
            claims,
        }
    }
}

/// Splits a rendered block into claims for its 1-based source lines.
pub(crate) fn claims_for_lines(path: &str, start_line: usize, text: &str) -> Vec<Claim> {
    text.lines()
        .enumerate()
        .map(|(offset, line)| Claim {
            path: path.to_owned(),
            line: start_line.saturating_add(offset),
            text: line.trim_end().to_owned(),
        })
        .collect()
}

/// Line-granular source coverage: path + line number + trimmed line text.
#[derive(Default)]
pub(crate) struct Coverage {
    lines: HashMap<(String, usize), HashSet<String>>,
}

impl Coverage {
    pub fn add(&mut self, claims: &[Claim]) {
        for claim in claims {
            self.lines
                .entry((claim.path.clone(), claim.line))
                .or_default()
                .insert(claim.text.trim_end().to_owned());
        }
    }

    /// True only when the same path, line number and trimmed line text is
    /// already present. Unsaved editor edits therefore never get suppressed.
    pub fn covers(&self, path: &str, line: usize, text: &str) -> bool {
        self.lines
            .get(&(path.to_owned(), line))
            .is_some_and(|texts| texts.contains(text.trim_end()))
    }

    pub fn contains(&self, claim: &Claim) -> bool {
        self.covers(&claim.path, claim.line, &claim.text)
    }
}

/// Contiguous line run of a block after coverage filtering.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Chunk {
    Lines {
        start: usize,
        end: usize,
        text: String,
    },
    Covered {
        start: usize,
        end: usize,
    },
}

/// Splits `text` (starting at 1-based `start_line`) into covered and uncovered
/// contiguous runs.
pub(crate) fn split_chunks(
    path: &str,
    start_line: usize,
    text: &str,
    coverage: &Coverage,
) -> Vec<Chunk> {
    let mut chunks: Vec<Chunk> = Vec::new();
    let mut open: Option<(usize, usize, Vec<&str>)> = None;
    let mut covered_start: Option<usize> = None;
    for (offset, line) in text.lines().enumerate() {
        let line_no = start_line.saturating_add(offset);
        if coverage.covers(path, line_no, line) {
            if let Some((start, end, lines)) = open.take() {
                chunks.push(Chunk::Lines {
                    start,
                    end,
                    text: lines.join("\n"),
                });
            }
            match covered_start {
                Some(_) => {}
                None => covered_start = Some(line_no),
            }
        } else {
            if let Some(start) = covered_start.take() {
                chunks.push(Chunk::Covered {
                    start,
                    end: line_no - 1,
                });
            }
            match &mut open {
                Some((_, end, lines)) => {
                    *end = line_no;
                    lines.push(line);
                }
                None => open = Some((line_no, line_no, vec![line])),
            }
        }
    }
    if let Some((start, end, lines)) = open {
        chunks.push(Chunk::Lines {
            start,
            end,
            text: lines.join("\n"),
        });
    }
    if let Some(start) = covered_start {
        let end = start_line.saturating_add(text.lines().count().saturating_sub(1));
        chunks.push(Chunk::Covered { start, end });
    }
    chunks
}

/// Covered ranges from [`split_chunks`] output.
pub(crate) fn covered_ranges(chunks: &[Chunk]) -> Vec<(usize, usize)> {
    chunks
        .iter()
        .filter_map(|chunk| match chunk {
            Chunk::Covered { start, end } => Some((*start, *end)),
            Chunk::Lines { .. } => None,
        })
        .collect()
}

/// Character offset of `needle` inside `haystack`.
pub(crate) fn char_offset(haystack: &str, needle: &str) -> Option<usize> {
    haystack
        .find(needle)
        .map(|byte| haystack[..byte].chars().count())
}

/// Renders line ranges as `12-20, 22`.
pub(crate) fn ranges_label(ranges: &[(usize, usize)]) -> String {
    ranges
        .iter()
        .map(|(start, end)| {
            if start == end {
                format!("{start}")
            } else {
                format!("{start}-{end}")
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Removes fields from a serialized screen snapshot that are verbatim copies of
/// another field. Returns the names of the removed duplicates.
pub(crate) fn canonical_snapshot_value(value: &mut Value) -> Vec<String> {
    let mut deduped = Vec::new();
    let Some(object) = value.as_object_mut() else {
        return deduped;
    };
    let selection = object.get("selection").cloned();
    for key in ["draftSelectedIds", "schemaSelectedIds"] {
        let same = selection
            .as_ref()
            .and_then(|selection| selection.get(key))
            .is_some_and(|inner| object.get(key) == Some(inner));
        if same {
            object.remove(key);
            deduped.push(format!("snapshot {key} (duplicate inside selection)"));
        }
    }
    if let Some(Value::Object(scope)) = object.get_mut("scope") {
        let kind_same = scope.get("kind").is_some() && scope.get("kind") == scope.get("level");
        if kind_same {
            scope.remove("kind");
            deduped.push("snapshot scope.kind (same as level)".to_owned());
        }
        let path_same = scope.get("path").is_some() && scope.get("path") == scope.get("file");
        if path_same {
            scope.remove("path");
            deduped.push("snapshot scope.path (same as file)".to_owned());
        }
    }
    deduped
}

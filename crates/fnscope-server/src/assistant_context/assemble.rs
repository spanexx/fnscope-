//! The single context assembler: typed sections, dedupe, budget, spill.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use crate::assistant::ScreenSnapshot;
use fnscope_model::{ContextRef, FnGraph};
use fnscope_store::Store;

use super::breadcrumbs::breadcrumbs_section;
use super::budget::{self, SpillTarget};
use super::function::{build_context_struct, claims_for_context, summary_for};
use super::goal_pointer::goal_pointer_body;
use super::quotes::build_quote_sections;
use super::ref_sections::push_ref_sections;
use super::refs::{duplicate_ref_notes, resolve_blocks};
use super::render::{render_prompt, PromptHead};
use super::scope::build_scope_context;
use super::screen::build_snapshot_section;
use super::sections::{
    char_offset, Coverage, Section, Target, RANK_BREADCRUMBS, RANK_CLOCK, RANK_FOCUS,
    RANK_GOAL_POINTER, RANK_QUOTES, RANK_REPLY, RANK_SELECTED, RANK_SNAPSHOT, RANK_TERMINAL,
    RANK_WORKBENCH,
};
use super::AssistantContextSummary;

/// A file range quoted from the editor and attached to the message.
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotedFileRange {
    /// UI-generated chip id (optional for API clients).
    #[serde(default)]
    pub id: String,
    /// Project-relative path.
    pub path: String,
    /// 1-based first line of the quote.
    pub start_line: usize,
    /// 1-based last line of the quote.
    pub end_line: usize,
    /// Quoted text as it appeared in the editor buffer.
    pub text: String,
    /// Optional user comment attached to the quote before sending.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub comment: String,
}

/// Inputs available before the user turn is archived.
pub struct PrepareInput<'a> {
    pub graph: &'a FnGraph,
    pub store: Option<&'a Arc<Store>>,
    pub root: Option<&'a Path>,
    pub scope_label: &'a str,
    pub fn_id: &'a str,
    pub include: &'a [String],
    pub context_refs: &'a [ContextRef],
    pub screen_snapshot: Option<&'a ScreenSnapshot>,
    pub active_context: Option<&'a str>,
    pub workbench_context: Option<&'a str>,
    pub focus: Option<&'a str>,
    pub quoted_ranges: &'a [QuotedFileRange],
}

/// Inputs that only exist after the turn was archived.
pub struct FinishInput<'a> {
    pub reply_excerpt: Option<&'a str>,
    pub terminal_digest: Option<&'a str>,
    /// Execution-scope folder under the shared spill root.
    pub spill_scope: &'a str,
    /// File name inside that folder.
    pub spill_file: &'a str,
    pub max_inline_chars: usize,
}

/// The prompt text and its disclosure summary.
pub struct Assembled {
    pub context: String,
    pub summary: AssistantContextSummary,
}

/// Sections built and validated before archiving; budget/spill happens in
/// [`Prepared::finish`].
pub struct Prepared {
    sections: Vec<Section>,
    deduped: Vec<String>,
    summary: AssistantContextSummary,
    scope_label: String,
    /// Characters of the selected section needed to include its full source.
    source_inline_end: Option<usize>,
}

/// Convenience wrapper for callers that do not need archiving in between.
pub fn assemble_context(
    input: PrepareInput<'_>,
    finish: FinishInput<'_>,
) -> Result<Assembled, String> {
    Ok(prepare(input)?.finish(finish))
}

/// Builds typed sections after dedupe and validates every input (no side
/// effects, so a bad target never archives a user turn).
pub fn prepare(input: PrepareInput<'_>) -> Result<Prepared, String> {
    let mut sections: Vec<Section> = Vec::new();
    let mut deduped: Vec<String> = Vec::new();
    let mut coverage = Coverage::default();
    let mut included_functions: HashSet<String> = HashSet::new();
    let mut function_section_ids: HashSet<String> = HashSet::new();
    let mut selected_name: Option<String> = None;
    let mut selected_callers: Vec<(String, String)> = Vec::new();
    let selected_id = input.fn_id.trim();
    let base_is_scope = selected_id.is_empty();
    let summary;
    let mut source_inline_end = None;

    if base_is_scope {
        let (body, base) = build_scope_context(input.graph, input.scope_label);
        summary = base;
        let label = format!("selected scope context ({})", input.scope_label);
        sections.push(Section::new(
            "selected",
            Target::Scope(input.scope_label.to_owned()),
            label,
            RANK_SELECTED,
            0,
            body,
            Vec::new(),
        ));
    } else {
        let context =
            build_context_struct(input.graph, input.scope_label, selected_id, input.include)?;
        let claims = claims_for_context(&context);
        coverage.add(&claims);
        included_functions.insert(context.fn_id.clone());
        for related in &context.related {
            included_functions.insert(related.fn_id.clone());
        }
        function_section_ids.insert(context.fn_id.clone());
        summary = summary_for(&context);
        let body = render_prompt(&context, PromptHead::Selected);
        source_inline_end = char_offset(&body, &context.source)
            .map(|offset| offset + context.source.chars().count());
        selected_name = Some(context.name.clone());
        selected_callers = context
            .callers
            .iter()
            .map(|caller| (caller.call_site.clone(), caller.name.clone()))
            .collect();
        let label = format!("selected function `{}`", context.name);
        sections.push(Section::new(
            "selected",
            Target::Function(context.fn_id.clone()),
            label,
            RANK_SELECTED,
            0,
            body,
            claims,
        ));
    }

    let ref_blocks = if input.context_refs.is_empty() {
        Vec::new()
    } else {
        let (Some(store), Some(root)) = (input.store, input.root) else {
            return Err("context targets require a stored project scope".to_owned());
        };
        resolve_blocks(
            store,
            root,
            input.graph,
            input.scope_label,
            input.context_refs,
        )?
    };
    deduped.extend(duplicate_ref_notes(input.context_refs));

    // Function targets own their source lines before quotes and file excerpts
    // are filtered, so the same function selected twice is suppressed.
    let mut skip_reason: Vec<Option<String>> = vec![None; ref_blocks.len()];
    for (index, block) in ref_blocks.iter().enumerate() {
        if block.kind != "function" {
            continue;
        }
        if function_section_ids.contains(&block.id) {
            skip_reason[index] = Some(format!(
                "function target `{}` (same as the selected function)",
                block.name
            ));
            continue;
        }
        coverage.add(&block.claims);
        function_section_ids.insert(block.id.clone());
        included_functions.insert(block.id.clone());
    }

    build_quote_sections(
        input.quoted_ranges,
        &mut coverage,
        &mut deduped,
        &mut sections,
    )?;

    let scope_index_shown = base_is_scope || ref_blocks.iter().any(|block| block.is_scope);
    let file_target_ids: HashSet<String> = ref_blocks
        .iter()
        .filter(|block| block.kind == "file")
        .map(|block| block.id.clone())
        .collect();
    let ref_targets = push_ref_sections(
        ref_blocks,
        &skip_reason,
        base_is_scope,
        scope_index_shown,
        input.screen_snapshot.is_some(),
        &coverage,
        &included_functions,
        &mut deduped,
        &mut sections,
    );
    let goal_target_ids = ref_targets.goal_target_ids;
    let skill_target_ids = ref_targets.skill_target_ids;

    build_snapshot_section(
        input.graph,
        input.screen_snapshot,
        input.active_context,
        &function_section_ids,
        &file_target_ids,
        &mut deduped,
        &mut sections,
    );

    let live_workbench = input
        .workbench_context
        .map(str::trim)
        .filter(|text| !text.is_empty());
    if let Some(workbench) = live_workbench {
        sections.push(Section::new(
            "workbench-context",
            Target::View("api-workbench".to_owned()),
            "API workbench context",
            RANK_FOCUS,
            1,
            workbench.to_owned(),
            Vec::new(),
        ));
    } else if let (Some(store), Some(root)) = (input.store, input.root) {
        if let Some(body) = super::workbench::saved_summary(store, root) {
            sections.push(Section::new(
                "workbench-saved",
                Target::View("api-workbench".to_owned()),
                "API workbench saved records",
                RANK_WORKBENCH,
                0,
                body,
                Vec::new(),
            ));
        }
    }

    if let Some(focus) = input.focus.map(str::trim).filter(|focus| !focus.is_empty()) {
        sections.push(Section::new(
            "focus",
            Target::Focus,
            "focus note",
            RANK_FOCUS,
            0,
            focus.to_owned(),
            Vec::new(),
        ));
    }

    if let (Some(store), Some(name)) = (input.store, selected_name.as_deref()) {
        if let Some((body, note)) = breadcrumbs_section(store, name, &selected_callers) {
            if let Some(note) = note {
                deduped.push(note);
            }
            if !body.trim().is_empty() {
                sections.push(Section::new(
                    "breadcrumbs",
                    Target::Breadcrumbs,
                    format!("cross-scope breadcrumbs for `{name}`"),
                    RANK_BREADCRUMBS,
                    0,
                    body,
                    Vec::new(),
                ));
            }
        }
    }

    if let (Some(store), Some(root)) = (input.store, input.root) {
        if let Ok(goal_context) = store.goal_context(Path::new(root)) {
            let body = goal_pointer_body(
                &goal_context,
                &goal_target_ids,
                &skill_target_ids,
                &mut deduped,
            );
            if !body.trim().is_empty() {
                sections.push(Section::new(
                    "goal-pointer",
                    Target::GoalPointer,
                    "goal workspace pointer",
                    RANK_GOAL_POINTER,
                    0,
                    body,
                    Vec::new(),
                ));
            }
        }
        let body = super::clock::clock_section(store, Path::new(root));
        if !body.trim().is_empty() {
            sections.push(Section::new(
                "clock",
                Target::Clock,
                "clock and work receipts",
                RANK_CLOCK,
                0,
                body,
                Vec::new(),
            ));
        }
    }

    Ok(Prepared {
        sections,
        deduped,
        summary,
        scope_label: input.scope_label.to_owned(),
        source_inline_end,
    })
}

impl Prepared {
    /// Adds post-archive sections, applies the inline priority budget and
    /// writes the spill file when anything does not fit.
    pub fn finish(mut self, input: FinishInput<'_>) -> Assembled {
        if let Some(reply) = input
            .reply_excerpt
            .map(str::trim)
            .filter(|text| !text.is_empty())
        {
            self.sections.push(Section::new(
                "reply",
                Target::Reply,
                "replied message excerpt",
                RANK_REPLY,
                0,
                reply.to_owned(),
                Vec::new(),
            ));
        }
        if let Some(tail) = input
            .terminal_digest
            .map(str::trim)
            .filter(|text| !text.is_empty())
        {
            self.sections.push(Section::new(
                "terminal",
                Target::Terminal,
                "terminal digest",
                RANK_TERMINAL,
                0,
                format!("Terminal tail:\n{tail}"),
                Vec::new(),
            ));
        }
        let mut sections = std::mem::take(&mut self.sections);
        sections.retain(|section| !section.body.trim().is_empty());
        sections.sort_by_key(|section| (section.rank, section.order));
        let spill = SpillTarget {
            scope: input.spill_scope,
            file: input.spill_file,
            scope_label: &self.scope_label,
        };
        let budgeted = budget::apply(&sections, input.max_inline_chars, &spill);
        let mut summary = self.summary;
        summary.deduped = self.deduped;
        summary.omitted_inline = budgeted.omitted_inline;
        summary.spilled = budgeted.spilled;
        if let Some(end) = self.source_inline_end {
            let kept = budgeted.inline_chars.get("selected").copied().unwrap_or(0);
            summary.source_truncated = kept < end;
        }
        Assembled {
            context: budgeted.context,
            summary,
        }
    }
}

//! Explicit-target sections: dedupe, labels and section insertion.

use std::collections::HashSet;

use super::refs::{render_file_block, RefBlock, REFS_INTRO};
use super::sections::{Claim, Coverage, Section, Target, RANK_REFS};

/// Goal/skill ids resolved while pushing target sections.
#[derive(Default)]
pub(super) struct RefTargets {
    pub goal_target_ids: HashSet<String>,
    pub skill_target_ids: HashSet<String>,
}

/// Pushes deduped explicit-target sections and prepends the shared intro once.
#[allow(clippy::too_many_arguments)]
pub(super) fn push_ref_sections(
    blocks: Vec<RefBlock>,
    skip_reason: &[Option<String>],
    base_is_scope: bool,
    scope_index_shown: bool,
    has_snapshot: bool,
    coverage: &Coverage,
    included_functions: &HashSet<String>,
    deduped: &mut Vec<String>,
    sections: &mut Vec<Section>,
) -> RefTargets {
    let mut targets = RefTargets::default();
    let mut project_shown = base_is_scope;
    let mut first_ref: Option<usize> = None;
    for (index, block) in blocks.into_iter().enumerate() {
        if let Some(reason) = &skip_reason[index] {
            deduped.push(reason.clone());
            continue;
        }
        match block.kind.as_str() {
            "project" => {
                if project_shown {
                    deduped.push(
                        if base_is_scope {
                            "project target (scope context already shown)"
                        } else {
                            "project target (scope index already shown)"
                        }
                        .to_owned(),
                    );
                    continue;
                }
                project_shown = true;
                first_ref.get_or_insert(sections.len());
                sections.push(Section::new(
                    format!("ref-{index}-project"),
                    Target::Project,
                    format!("context target project \"{}\"", block.name),
                    RANK_REFS,
                    index,
                    block.body,
                    Vec::new(),
                ));
            }
            "view" => {
                if has_snapshot {
                    deduped.push(format!(
                        "view target `{}` (screen snapshot already shows the view)",
                        block.id
                    ));
                    continue;
                }
                first_ref.get_or_insert(sections.len());
                sections.push(Section::new(
                    format!("ref-{index}-view"),
                    Target::View(block.id.clone()),
                    format!("context target view `{}`", block.id),
                    RANK_REFS,
                    index,
                    block.body,
                    Vec::new(),
                ));
            }
            "file" => {
                let Some(target) = &block.file else {
                    continue;
                };
                let rendered = render_file_block(
                    &block.id,
                    target,
                    coverage,
                    scope_index_shown,
                    included_functions,
                );
                deduped.extend(rendered.deduped);
                first_ref.get_or_insert(sections.len());
                sections.push(Section::new(
                    format!("ref-{index}-file"),
                    Target::File(block.id.clone()),
                    format!("context target file `{}`", block.id),
                    RANK_REFS,
                    index,
                    rendered.body,
                    Vec::new(),
                ));
            }
            kind => {
                let (target, label) = match kind {
                    "goal" => {
                        if let Some(id) = &block.goal_id {
                            targets.goal_target_ids.insert(id.clone());
                        }
                        (
                            Target::Goal(block.id.clone()),
                            format!("context target goal \"{}\"", block.name),
                        )
                    }
                    "skill" => {
                        if let Some(id) = &block.skill_id {
                            targets.skill_target_ids.insert(id.clone());
                        }
                        (
                            Target::Skill(block.id.clone()),
                            format!("context target skill \"{}\"", block.name),
                        )
                    }
                    "function" => (
                        Target::Function(block.id.clone()),
                        format!("context target function `{}`", block.name),
                    ),
                    "schema" => (
                        Target::Schema(block.id.clone()),
                        format!("context target schema \"{}\"", block.name),
                    ),
                    "type" => (
                        Target::Type(block.id.clone()),
                        format!("context target type \"{}\"", block.name),
                    ),
                    "draft" => (
                        Target::Draft(block.id.clone()),
                        format!("context target draft \"{}\"", block.name),
                    ),
                    "annotation" => (
                        Target::Annotation(block.id.clone()),
                        format!("context target annotation \"{}\"", block.name),
                    ),
                    _ => continue,
                };
                first_ref.get_or_insert(sections.len());
                sections.push(ref_section(index, target, label, block.body, block.claims));
            }
        }
    }
    if let Some(index) = first_ref {
        let body = sections[index].body.trim().to_owned();
        sections[index].body = format!("{REFS_INTRO}\n\n{body}");
    }
    targets
}

fn ref_section(
    index: usize,
    target: Target,
    label: String,
    body: String,
    claims: Vec<Claim>,
) -> Section {
    let kind = match &target {
        Target::Function(_) => "function",
        Target::Goal(_) => "goal",
        Target::Skill(_) => "skill",
        Target::Schema(_) => "schema",
        Target::Type(_) => "type",
        Target::Draft(_) => "draft",
        Target::Annotation(_) => "annotation",
        _ => "target",
    };
    Section::new(
        format!("ref-{index}-{kind}"),
        target,
        label,
        RANK_REFS,
        index,
        body,
        claims,
    )
}

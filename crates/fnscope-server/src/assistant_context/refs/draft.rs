//! Draft context block: inputs, steps and wiring edges.

use fnscope_model::DraftFnRecord;

pub(super) fn draft_block(draft: &DraftFnRecord) -> String {
    let mut out = format!(
        "Context target: draft \"{}\" ({}, id {})\n",
        draft.name, draft.kind, draft.id
    );
    if let Some(description) = &draft.description {
        if !description.trim().is_empty() {
            out.push_str(&format!("Description: {}\n", description.trim()));
        }
    }
    if let Some(module) = &draft.module {
        if !module.trim().is_empty() {
            out.push_str(&format!("Module: {module}\n"));
        }
    }
    if draft.inputs.is_empty() {
        out.push_str("Inputs: none\n");
    } else {
        out.push_str("Inputs:\n");
        for input in &draft.inputs {
            out.push_str(&format!(
                "- {}: {} ({})\n",
                input.name,
                input.field_type,
                if input.required {
                    "required"
                } else {
                    "optional"
                }
            ));
        }
    }
    out.push_str(&format!("Returns: {}\n", draft.returns));
    if !draft.steps.is_empty() {
        out.push_str("Steps:\n");
        for (index, step) in draft.steps.iter().enumerate() {
            out.push_str(&format!(
                "{}. {} — {}\n",
                index + 1,
                step.title,
                step.detail.trim()
            ));
        }
    }
    if !draft.edges.is_empty() {
        out.push_str("Edges:\n");
        for edge in &draft.edges {
            out.push_str(&format!(
                "- {} {} -> {}\n",
                edge.kind, edge.target_kind, edge.target_id
            ));
        }
    }
    out
}

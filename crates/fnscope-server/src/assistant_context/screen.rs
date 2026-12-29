//! Screen snapshot section: boundary brief, canonicalized snapshot and active
//! context collapse.

use std::collections::HashSet;

use crate::assistant::ScreenSnapshot;
use fnscope_model::FnGraph;
use serde_json::Value;

use super::sections::{canonical_snapshot_value, Section, Target, RANK_SNAPSHOT};

/// Adds the screen snapshot (and boundary brief) plus a collapsed active
/// context. Duplicate snapshot fields and boundary groups are suppressed.
pub(super) fn build_snapshot_section(
    graph: &FnGraph,
    snapshot: Option<&ScreenSnapshot>,
    active_context: Option<&str>,
    function_section_ids: &HashSet<String>,
    file_target_ids: &HashSet<String>,
    deduped: &mut Vec<String>,
    sections: &mut Vec<Section>,
) {
    let Some(snapshot) = snapshot else {
        if let Some(active) = active_context
            .map(str::trim)
            .filter(|text| !text.is_empty())
        {
            sections.push(Section::new(
                "active-context",
                Target::Screen,
                "active context",
                RANK_SNAPSHOT,
                1,
                format!("Screen context:\n{active}"),
                Vec::new(),
            ));
        }
        return;
    };
    let mut boundary_part: Option<String> = None;
    if let Some(boundary) = crate::assistant::snapshot_boundary(graph, snapshot) {
        let function_covered = boundary.level == fnscope_core::ScopeLevel::Function
            && boundary
                .functions
                .iter()
                .any(|id| function_section_ids.contains(id));
        if function_covered {
            deduped.push(format!(
                "scope boundary `{}` (function context already lists its callers and callees)",
                boundary.name
            ));
        } else {
            let path = if boundary.path.is_empty() {
                boundary.name.as_str()
            } else {
                boundary.path.as_str()
            };
            let skip_internal_symbols =
                boundary.level == fnscope_core::ScopeLevel::File && file_target_ids.contains(path);
            if skip_internal_symbols {
                deduped.push(format!(
                    "scope boundary `{}` internal symbols (file target already shows the file)",
                    boundary.name
                ));
            }
            boundary_part = Some(boundary_prompt_for(&boundary, skip_internal_symbols));
        }
    }
    let mut value = serde_json::to_value(snapshot).unwrap_or(Value::Null);
    deduped.extend(canonical_snapshot_value(&mut value));
    let mut unstructured_active: Option<String> = None;
    if let Some(active) = active_context
        .map(str::trim)
        .filter(|text| !text.is_empty())
    {
        match parse_active_context(active) {
            Some(active_value) => {
                if let Some(object) = value.as_object_mut() {
                    if let Some(drawer) = active_value
                        .get("openDrawer")
                        .filter(|drawer| !drawer.is_null())
                    {
                        object
                            .entry("openDrawer".to_owned())
                            .or_insert_with(|| drawer.clone());
                    }
                }
                deduped.push(
                    "active context (collapsed into the screen snapshot; duplicate view/selection/scope fields dropped)"
                        .to_owned(),
                );
            }
            None => unstructured_active = Some(active.to_owned()),
        }
    }
    let mut body = String::new();
    if let Some(boundary) = boundary_part {
        body.push_str(boundary.trim_end());
        body.push_str("\n\n");
    }
    body.push_str("Screen snapshot:\n");
    body.push_str(&serde_json::to_string(&value).unwrap_or_else(|_| "{}".to_owned()));
    let label = if body.starts_with("Active scope boundary") {
        "screen snapshot + scope boundary"
    } else {
        "screen snapshot"
    };
    sections.push(Section::new(
        "snapshot",
        Target::Screen,
        label,
        RANK_SNAPSHOT,
        0,
        body,
        Vec::new(),
    ));
    if let Some(active) = unstructured_active {
        sections.push(Section::new(
            "active-context",
            Target::Screen,
            "active context (unstructured)",
            RANK_SNAPSHOT,
            1,
            format!("Screen context:\n{active}"),
            Vec::new(),
        ));
    }
}

/// Parses the active-context JSON the UI sends, with or without its
/// `Active context: ` prefix (the composer still prefixes the compact header).
fn parse_active_context(active: &str) -> Option<Value> {
    let trimmed = active.trim();
    let candidate = trimmed
        .strip_prefix("Active context:")
        .map(str::trim)
        .unwrap_or(trimmed);
    serde_json::from_str::<Value>(candidate).ok()
}

/// Renders the boundary brief; a file target already lists the file, so the
/// boundary's internal symbol rows are replaced by a pointer to it.
fn boundary_prompt_for(
    boundary: &fnscope_core::ScopeBoundary,
    skip_internal_symbols: bool,
) -> String {
    let prompt = fnscope_core::boundary_prompt(boundary);
    if !skip_internal_symbols {
        return prompt;
    }
    let mut out = String::new();
    let mut skipping = false;
    for line in prompt.lines() {
        if line == "Internal symbols:" {
            out.push_str("Internal symbols: already shown in the file target above.\n");
            skipping = true;
            continue;
        }
        if skipping && (line.starts_with("Inbound callers") || line.starts_with("Outbound callees"))
        {
            skipping = false;
        }
        if !skipping {
            out.push_str(line);
            out.push('\n');
        }
    }
    out.trim_end().to_owned()
}

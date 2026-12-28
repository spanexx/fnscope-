//! Annotation context blocks: the policy line, all-open counts and one annotation.

use fnscope_store::Store;
use std::path::Path;

use super::clip_chars;

/// Most annotations rendered in one all-open `@annotation` context block.
pub const ANNOTATION_CONTEXT_LIMIT: usize = 25;

pub(super) fn annotation_block(store: &Store, root: &Path, id: &str) -> Result<String, String> {
    let policy = "Annotation context (annotation turn policy: read-only for files; reply with planned proposals only; never edit files, run shells, or resolve annotations directly).";
    if id == "all" {
        let counts = store
            .annotation_counts(root)
            .map_err(|error| error.to_string())?;
        let mut active = store
            .list_annotations(root, Some("active"))
            .map_err(|error| error.to_string())?;
        let total = counts.open + counts.stale + counts.in_progress;
        let shown = active.len().min(ANNOTATION_CONTEXT_LIMIT);
        let mut out = String::from(policy);
        out.push('\n');
        if counts.in_progress > 0 {
            out.push_str(&format!(
                "All open annotations — showing {shown} of {total} open, {} stale, {} in progress.\n",
                counts.stale, counts.in_progress
            ));
        } else {
            out.push_str(&format!(
                "All open annotations — showing {shown} of {total} open, {} stale.\n",
                counts.stale
            ));
        }
        if total == 0 {
            return Ok(out.trim_end().to_owned());
        }
        active.truncate(shown);
        let mut groups: std::collections::BTreeMap<String, Vec<&fnscope_model::Annotation>> =
            std::collections::BTreeMap::new();
        for annotation in &active {
            let key = format!(
                "{}\u{1f}{}\u{1f}{}",
                annotation.target_kind,
                annotation.target_id,
                annotation.target_name.as_deref().unwrap_or("")
            );
            groups.entry(key).or_default().push(annotation);
        }
        for (key, items) in groups {
            let mut parts = key.split('\u{1f}');
            let kind = parts.next().unwrap_or("");
            let target_id = parts.next().unwrap_or("");
            let name = parts.next().unwrap_or("");
            let named = if name.is_empty() {
                String::new()
            } else {
                format!("\"{name}\" ")
            };
            out.push_str(&format!("\nTarget {kind} {named}({target_id}):\n"));
            for item in items {
                out.push_str(&format!(
                    "- [{}] {} (id {})\n",
                    item.status, item.title, item.id
                ));
            }
        }
        if shown < total {
            out.push_str(&format!(
                "\n[annotation list truncated; showing {shown} of {total} open, {} stale, {} in progress]\n",
                counts.stale, counts.in_progress
            ));
        }
        Ok(out.trim_end().to_owned())
    } else {
        let detail = store
            .annotation_detail(root, id)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("unknown context target: annotation:{id}"))?;
        let annotation = &detail.annotation;
        let mut out = String::from(policy);
        out.push('\n');
        out.push_str(&format!(
            "Annotation [{}] \"{}\" (id {})\nTarget: {} \"{}\" ({})\n",
            annotation.status,
            annotation.title,
            annotation.id,
            annotation.target_kind,
            annotation
                .target_name
                .as_deref()
                .unwrap_or(&annotation.target_id),
            annotation.target_id
        ));
        if let Some(by) = &annotation.resolved_by {
            out.push_str(&format!("Resolved by: {by}\n"));
        }
        out.push_str("Details:\n");
        out.push_str(&clip_chars(annotation.body.trim(), 2_000));
        out.push('\n');
        if !detail.replies.is_empty() {
            out.push_str("Replies and planned proposals:\n");
            for reply in &detail.replies {
                out.push_str(&format!(
                    "- {} [{}]{}: {}\n",
                    reply.author,
                    reply.status,
                    reply
                        .change_id
                        .as_deref()
                        .map(|change| format!(" link {change}"))
                        .unwrap_or_default(),
                    clip_chars(reply.body.trim(), 500)
                ));
            }
        }
        Ok(out.trim_end().to_owned())
    }
}

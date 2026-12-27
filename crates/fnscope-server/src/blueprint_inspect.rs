//! Internal Blueprint inspection helpers shared by the HTTP routes and tools.
//!
//! The module is store-facing and synchronous; the axum handlers in `lib.rs`
//! wrap these calls in `spawn_blocking`. Fixes merge by issue id against the
//! current record and annotations are created only through the agent-note
//! creator, so no caller can resolve or dismiss an annotation here.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{anyhow, bail, Result};
use fnscope_model::{Annotation, AnnotationAnchor, BlueprintInspection, BlueprintIssue};
use fnscope_store::Store;

/// Result of applying selected deterministic repairs.
#[derive(Clone, Debug)]
pub struct InspectFixOutcome {
    /// Fresh inspection after all applied repairs.
    pub inspection: BlueprintInspection,
    /// Issue ids whose repairs were written.
    pub applied: Vec<String>,
    /// Issue ids that were unknown, not auto-fixable or could not be written.
    pub skipped: Vec<String>,
}

/// Result of queueing annotation notes for selected review items.
#[derive(Clone, Debug)]
pub struct InspectAnnotateOutcome {
    /// Fresh inspection after the notes changed the active count.
    pub inspection: BlueprintInspection,
    /// Newly created agent-authored annotations.
    pub annotations: Vec<Annotation>,
    /// Issue ids that were unknown or already had an active note.
    pub skipped: Vec<String>,
}

/// Runs the five deterministic checks over the stored project state.
///
/// Issues already recorded by an active agent annotation note are suppressed
/// so the modal never shows the same work twice (the issue plus the aggregate
/// `annotations-active` row). Resolving/dismissing the note lets the issue
/// return if the underlying problem is still there.
pub fn inspect_scope(store: &Store, root: &Path, scope_id: &str) -> Result<BlueprintInspection> {
    let snapshot = store.blueprint_snapshot(root)?;
    let unreviewed = store
        .list_project_changes(root, true, 50)
        .map(|(_, changes)| changes.len())
        .unwrap_or(0);
    let active_annotations = store
        .list_annotations(root, Some("active"))
        .unwrap_or_default();
    let active = store
        .annotation_counts(root)
        .map(|counts| counts.active)
        .unwrap_or(active_annotations.len());
    let mut inspection = fnscope_core::inspect_blueprint(&snapshot, unreviewed, active, scope_id);
    inspection
        .issues
        .retain(|issue| !has_active_issue_note(&active_annotations, issue));
    Ok(inspection)
}

/// Splits `rule:a:b` into its three parts; a malformed id yields `None`.
fn split_issue_key(id: &str) -> Option<(&str, &str, &str)> {
    let mut parts = id.splitn(3, ':');
    let rule = parts.next()?;
    let owner = parts.next()?;
    let child = parts.next()?;
    if owner.is_empty() || child.is_empty() {
        return None;
    }
    Some((rule, owner, child))
}

/// Removes one dangling edge from the draft's current record and saves it.
fn prune_draft_edge(store: &Store, root: &Path, issue: &BlueprintIssue) -> Result<()> {
    let (_, draft_id, edge_id) = split_issue_key(&issue.id)
        .ok_or_else(|| anyhow!("malformed dangling edge issue id: {}", issue.id))?;
    let Some(mut draft) = store.get_draft(root, draft_id)? else {
        bail!("draft {draft_id} no longer exists");
    };
    let before = draft.edges.len();
    draft.edges.retain(|edge| edge.id != edge_id);
    if draft.edges.len() == before {
        bail!("edge {edge_id} is no longer present");
    }
    store.upsert_draft(root, &draft)?;
    Ok(())
}

/// Removes one dangling relation from the schema's current record and saves it.
fn prune_schema_relation(store: &Store, root: &Path, issue: &BlueprintIssue) -> Result<()> {
    let (_, schema_id, relation_id) = split_issue_key(&issue.id)
        .ok_or_else(|| anyhow!("malformed dangling relation issue id: {}", issue.id))?;
    let Some(mut schema) = store.get_schema(root, schema_id)? else {
        bail!("schema {schema_id} no longer exists");
    };
    let before = schema.relations.len();
    schema
        .relations
        .retain(|relation| relation.id != relation_id);
    if schema.relations.len() == before {
        bail!("relation {relation_id} is no longer present");
    }
    store.upsert_schema(root, &schema)?;
    Ok(())
}

/// Applies the selected deterministic repairs by issue id and re-inspects.
///
/// Each repair re-reads the current record, so two dangling references on the
/// same draft or schema combine instead of overwriting each other.
pub fn fix_scope(
    store: &Store,
    root: &Path,
    scope_id: &str,
    issue_ids: &[String],
) -> Result<InspectFixOutcome> {
    let before = inspect_scope(store, root, scope_id)?;
    let mut applied = Vec::new();
    let mut skipped = Vec::new();
    let mut seen = BTreeSet::new();
    for raw in issue_ids {
        let id = raw.trim();
        if id.is_empty() || !seen.insert(id.to_owned()) {
            continue;
        }
        let Some(issue) = before.issues.iter().find(|issue| issue.id == id) else {
            skipped.push(id.to_owned());
            continue;
        };
        if !issue.auto_fixable || issue.patch.is_none() {
            skipped.push(id.to_owned());
            continue;
        }
        let repair = match issue.rule.as_str() {
            "draft-edge-dangling" => prune_draft_edge(store, root, issue),
            "schema-relation-dangling" => prune_schema_relation(store, root, issue),
            _ => Err(anyhow!("issue {id} has no deterministic repair")),
        };
        match repair {
            Ok(()) => applied.push(id.to_owned()),
            Err(_) => skipped.push(id.to_owned()),
        }
    }
    let inspection = inspect_scope(store, root, scope_id)?;
    Ok(InspectFixOutcome {
        inspection,
        applied,
        skipped,
    })
}

/// One-line title for an issue's annotation note.
fn issue_annotation_title(issue: &BlueprintIssue) -> String {
    let target = issue
        .target_name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or(issue.target_id.as_str());
    let title = format!("{} \u{b7} {}", issue.title, target);
    if title.chars().count() <= 96 {
        title
    } else {
        format!("{}\u{2026}", title.chars().take(95).collect::<String>())
    }
}

/// Body for an issue's annotation note; the issue key line is the dedupe seam.
fn issue_annotation_body(issue: &BlueprintIssue) -> String {
    format!(
        "{}\n\nIssue key: {}\nRule: {}\nTarget: {}:{}\nNext: review this finding; source files are not changed by creating this note. Apply code changes through Change Blueprint preview/approval.",
        issue.detail, issue.id, issue.rule, issue.target_kind, issue.target_id
    )
}

/// True when an active agent note already records this exact issue key.
fn has_active_issue_note(existing: &[Annotation], issue: &BlueprintIssue) -> bool {
    let needle = format!("Issue key: {}", issue.id);
    existing.iter().any(|annotation| {
        annotation.is_active()
            && annotation.author.eq_ignore_ascii_case("agent")
            && annotation.body.lines().any(|line| line.trim() == needle)
    })
}

/// Creates durable `agent`-authored notes for the selected review issues.
///
/// Notes are written through `create_annotation_note`, so `author` and
/// `authorKind` are fixed to `agent`, status is `open`, and nothing is
/// resolved, dismissed or edited. Active duplicates for the same issue key are
/// skipped so repeated clicks stay idempotent.
pub fn annotate_scope(
    store: &Store,
    root: &Path,
    scope_id: &str,
    issue_ids: &[String],
) -> Result<InspectAnnotateOutcome> {
    let before = inspect_scope(store, root, scope_id)?;
    let mut existing = store.list_annotations(root, Some("active"))?;
    let mut annotations = Vec::new();
    let mut skipped = Vec::new();
    let mut seen = BTreeSet::new();
    for raw in issue_ids {
        let id = raw.trim();
        if id.is_empty() || !seen.insert(id.to_owned()) {
            continue;
        }
        let Some(issue) = before.issues.iter().find(|issue| issue.id == id) else {
            skipped.push(id.to_owned());
            continue;
        };
        if has_active_issue_note(&existing, issue) {
            skipped.push(id.to_owned());
            continue;
        }
        let anchor: Option<AnnotationAnchor> =
            issue.anchor.clone().filter(|anchor| !anchor.is_empty());
        let note = Annotation {
            target_kind: issue.target_kind.clone(),
            target_id: issue.target_id.clone(),
            target_name: issue.target_name.clone(),
            title: issue_annotation_title(issue),
            body: issue_annotation_body(issue),
            anchor,
            ..Annotation::default()
        };
        let created = store.create_annotation_note(root, &note)?;
        existing.push(created.clone());
        annotations.push(created);
    }
    let inspection = inspect_scope(store, root, scope_id)?;
    Ok(InspectAnnotateOutcome {
        inspection,
        annotations,
        skipped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use fnscope_model::{DraftFnRecord, FnGraph, FnSchemaEdge};
    use fnscope_store::Store;

    fn temp_root(label: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "fnscope-inspect-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    fn empty_draft(id: &str, name: &str) -> DraftFnRecord {
        DraftFnRecord {
            id: id.to_owned(),
            kind: "service".to_owned(),
            name: name.to_owned(),
            module: None,
            description: None,
            inputs: Vec::new(),
            steps: vec![fnscope_model::DraftFnStep {
                id: "stp_1".to_owned(),
                title: "Load".to_owned(),
                ..Default::default()
            }],
            returns: String::new(),
            errors: Vec::new(),
            edges: Vec::new(),
        }
    }

    /// Deletes a peer draft after wiring a call edge, which leaves a real
    /// dangling draft edge through the public store API.
    fn seed_dangling_project(store: &Store, root: &Path) {
        store
            .upsert_graph(
                root,
                "inspect-fixture",
                "inspect-fixture",
                "",
                &FnGraph {
                    tool: "fnscope".to_owned(),
                    schema_version: "1.0.0".to_owned(),
                    generated_at: "2026-12-27T00:00:00Z".to_owned(),
                    root_dir: ".".to_owned(),
                    functions: Vec::new(),
                },
            )
            .expect("register project");
        store
            .upsert_draft(root, &empty_draft("dfn_target", "validateWallet"))
            .expect("target draft");
        let mut caller = empty_draft("dfn_load", "loadWallet");
        caller.edges.push(FnSchemaEdge {
            id: "fse_bad".to_owned(),
            fn_id: "dfn_load".to_owned(),
            target_kind: "draft".to_owned(),
            target_id: "dfn_target".to_owned(),
            kind: "calls".to_owned(),
            label: None,
        });
        store.upsert_draft(root, &caller).expect("caller draft");
        store
            .delete_draft(root, "dfn_target")
            .expect("delete target draft");
    }

    #[test]
    fn annotate_scope_suppresses_the_issue_and_surfaces_only_active_annotations() {
        let project_root = temp_root("annotate");
        let store = Store::open(&project_root.join("fnscope.db")).expect("store");
        seed_dangling_project(&store, &project_root);

        let inspection = inspect_scope(&store, &project_root, "scope_demo").expect("inspect");
        let ids: Vec<&str> = inspection.issues.iter().map(|i| i.id.as_str()).collect();
        assert!(
            ids.contains(&"draft-edge-dangling:dfn_load:fse_bad"),
            "{ids:?}"
        );
        let selected = vec!["draft-edge-dangling:dfn_load:fse_bad".to_owned()];

        // Annotations: agent-authored, anchored after the draft's step; the
        // annotated issue leaves the list and only `annotations-active` remains.
        let annotated =
            annotate_scope(&store, &project_root, "scope_demo", &selected).expect("annotate");
        assert_eq!(annotated.annotations.len(), 1);
        assert!(annotated.skipped.is_empty());
        let note = &annotated.annotations[0];
        assert_eq!(note.author, "agent");
        assert_eq!(note.author_kind, "agent");
        assert_eq!(note.status, "open");
        assert_eq!(note.target_kind, "draft");
        assert_eq!(note.target_id, "dfn_load");
        assert_eq!(
            note.anchor.as_ref().and_then(|a| a.after_step.as_deref()),
            Some("stp_1")
        );
        let after: Vec<&str> = annotated
            .inspection
            .issues
            .iter()
            .map(|issue| issue.id.as_str())
            .collect();
        assert_eq!(after, vec!["annotations-active"], "{after:?}");
        assert_eq!(annotated.inspection.active_annotations, 1);

        // Re-annotating the hidden issue is a clean skip, not a duplicate note.
        let again = annotate_scope(&store, &project_root, "scope_demo", &selected).expect("again");
        assert!(again.annotations.is_empty());
        assert_eq!(again.skipped, selected);

        // Once the human resolves the note, the still-broken issue returns.
        store
            .set_annotation_status(&project_root, &note.id, "resolved", Some("user"))
            .expect("resolve note");
        let returned = inspect_scope(&store, &project_root, "scope_demo").expect("inspect again");
        assert!(returned
            .issues
            .iter()
            .any(|issue| issue.id == "draft-edge-dangling:dfn_load:fse_bad"));
        assert!(!returned
            .issues
            .iter()
            .any(|issue| issue.id == "annotations-active"));
    }

    #[test]
    fn fix_scope_prunes_the_dangling_edge_and_skips_a_second_time() {
        let project_root = temp_root("fix");
        let store = Store::open(&project_root.join("fnscope.db")).expect("store");
        seed_dangling_project(&store, &project_root);
        let selected = vec!["draft-edge-dangling:dfn_load:fse_bad".to_owned()];

        let fixed = fix_scope(&store, &project_root, "scope_demo", &selected).expect("fix");
        assert_eq!(fixed.applied, selected);
        assert!(fixed.skipped.is_empty());
        assert!(!fixed
            .inspection
            .issues
            .iter()
            .any(|issue| issue.rule == "draft-edge-dangling"));
        let draft = store
            .get_draft(&project_root, "dfn_load")
            .expect("draft")
            .expect("exists");
        assert!(draft.edges.is_empty());
        let second = fix_scope(&store, &project_root, "scope_demo", &selected).expect("second");
        assert!(second.applied.is_empty());
        assert_eq!(second.skipped, selected);
    }
}

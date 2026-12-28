//! Internal Blueprint inspection: the five deterministic triage checks.
//!
//! One pure builder feeds the Blueprint Issues modal, the HTTP inspect routes,
//! the `workspace.inspectBlueprint` agent tool and watcher deterministic checks,
//! so the same project state always yields the same issue keys and auto-fixes.

use fnscope_model::{
    AnnotationAnchor, BlueprintCheckCounts, BlueprintInspection, BlueprintIssue, BlueprintPatch,
    BlueprintSnapshot, DraftFnRecord, SchemaRecord,
};

/// Number of deterministic check families; reported in `checked.rules`.
pub const INSPECT_RULE_COUNT: usize = 5;

/// Orders issues: errors first, then warnings, then info.
fn severity_rank(severity: &str) -> u8 {
    match severity {
        "error" => 0,
        "warning" => 1,
        _ => 2,
    }
}

/// Builds one complete schema PUT body with one dangling relation removed.
fn prune_relation_patch(schema: &SchemaRecord, relation_id: &str) -> Option<BlueprintPatch> {
    let mut patched = schema.clone();
    let before = patched.relations.len();
    patched
        .relations
        .retain(|relation| relation.id != relation_id);
    if patched.relations.len() == before {
        return None;
    }
    Some(BlueprintPatch {
        resource: "schema".to_owned(),
        id: schema.id.clone(),
        body: serde_json::to_value(&patched).unwrap_or(serde_json::Value::Null),
    })
}

/// Builds one complete draft PUT body with one dangling edge removed.
fn prune_edge_patch(draft: &DraftFnRecord, edge_id: &str) -> Option<BlueprintPatch> {
    let mut patched = draft.clone();
    let before = patched.edges.len();
    patched.edges.retain(|edge| edge.id != edge_id);
    if patched.edges.len() == before {
        return None;
    }
    Some(BlueprintPatch {
        resource: "draft".to_owned(),
        id: draft.id.clone(),
        body: serde_json::to_value(&patched).unwrap_or(serde_json::Value::Null),
    })
}

/// Builds one issue; `patch` is present only when the repair is deterministic.
fn issue(
    id: String,
    rule: &str,
    severity: &str,
    title: &str,
    detail: String,
    target_kind: &str,
    target_id: &str,
    target_name: Option<String>,
    anchor: Option<AnnotationAnchor>,
    patch: Option<BlueprintPatch>,
) -> BlueprintIssue {
    let auto_fixable = patch.is_some();
    BlueprintIssue {
        id,
        rule: rule.to_owned(),
        severity: severity.to_owned(),
        title: title.to_owned(),
        detail,
        target_kind: target_kind.to_owned(),
        target_id: target_id.to_owned(),
        target_name,
        anchor,
        auto_fixable,
        patch,
    }
}

/// Resolves a draft edge's canonical target id.
///
/// Legacy `targetSchemaId`/`targetDraftId` aliases are already normalized into
/// `targetId` by deserialization, so the stored value is authoritative.
fn edge_target_id(edge: &fnscope_model::FnSchemaEdge) -> &str {
    edge.target_id.as_str()
}

/// Runs the five deterministic checks over one snapshot.
///
/// `unreviewed_changes` is the project's unreviewed ledger count and
/// `active_annotations` its active annotation count; `project_id` is the
/// stable project scope id used as the target of project-level issues (an
/// empty string falls back to `project`). Findings are ordered by severity,
/// target id, rule and id so repeated calls over the same state match.
pub fn inspect_blueprint(
    snapshot: &BlueprintSnapshot,
    unreviewed_changes: usize,
    active_annotations: usize,
    project_id: &str,
) -> BlueprintInspection {
    let mut issues = Vec::new();
    let project_target = {
        let trimmed = project_id.trim();
        if trimmed.is_empty() {
            "project"
        } else {
            trimmed
        }
    };
    let schema_ids: std::collections::HashSet<&str> = snapshot
        .schemas
        .iter()
        .map(|schema| schema.id.as_str())
        .collect();

    for schema in &snapshot.schemas {
        if schema.fields.is_empty() {
            issues.push(issue(
                format!("schema-empty:{}", schema.id),
                "schema-empty",
                "warning",
                "Empty schema",
                format!(
                    "{} has no fields; add its fields or remove the schema.",
                    schema.name
                ),
                "schema",
                &schema.id,
                Some(schema.name.clone()),
                None,
                None,
            ));
        }
        for relation in &schema.relations {
            if schema_ids.contains(relation.target_schema_id.as_str()) {
                continue;
            }
            let anchor = relation
                .source_field
                .as_deref()
                .map(str::trim)
                .filter(|field| !field.is_empty())
                .map(|field| AnnotationAnchor {
                    field: Some(field.to_owned()),
                    ..AnnotationAnchor::default()
                });
            let patch = prune_relation_patch(schema, &relation.id);
            issues.push(issue(
                format!("schema-relation-dangling:{}:{}", schema.id, relation.id),
                "schema-relation-dangling",
                "error",
                "Dangling schema relation",
                format!(
                    "Relation `{}` targets `{}`, which is not in this project.",
                    relation.kind, relation.target_schema_id
                ),
                "schema",
                &schema.id,
                Some(schema.name.clone()),
                anchor,
                patch,
            ));
        }
    }

    for draft in &snapshot.drafts {
        // The anchor points after the narrative the edge follows in DraftStory.
        let last_step = draft
            .steps
            .iter()
            .rev()
            .map(|step| step.id.trim())
            .find(|id| !id.is_empty())
            .map(str::to_owned);
        for edge in &draft.edges {
            let target_id = edge_target_id(edge);
            let known = if edge.targets_draft() {
                snapshot
                    .drafts
                    .iter()
                    .any(|candidate| candidate.id == target_id)
            } else {
                schema_ids.contains(target_id)
            };
            if known {
                continue;
            }
            let anchor = last_step.as_ref().map(|step| AnnotationAnchor {
                after_step: Some(step.clone()),
                ..AnnotationAnchor::default()
            });
            let patch = prune_edge_patch(draft, &edge.id);
            issues.push(issue(
                format!("draft-edge-dangling:{}:{}", draft.id, edge.id),
                "draft-edge-dangling",
                "error",
                "Dangling draft edge",
                format!(
                    "Edge `{}` targets `{}`, which does not exist.",
                    edge.kind, target_id
                ),
                "draft",
                &draft.id,
                Some(draft.name.clone()),
                anchor,
                patch,
            ));
        }
    }

    if unreviewed_changes > 0 {
        issues.push(issue(
            "graph-unreviewed".to_owned(),
            "graph-unreviewed",
            "info",
            "Unreviewed graph changes",
            format!(
                "{} unreviewed graph change(s); review the change ledger so canvas badges settle.",
                unreviewed_changes
            ),
            "project",
            project_target,
            Some("Project".to_owned()),
            None,
            None,
        ));
    }
    if active_annotations > 0 {
        issues.push(issue(
            "annotations-active".to_owned(),
            "annotations-active",
            "info",
            "Active annotations",
            format!(
                "{} active annotation(s); resolve or dismiss open annotations.",
                active_annotations
            ),
            "project",
            project_target,
            Some("Project".to_owned()),
            None,
            None,
        ));
    }

    issues.sort_by(|left, right| {
        severity_rank(&left.severity)
            .cmp(&severity_rank(&right.severity))
            .then_with(|| left.target_id.cmp(&right.target_id))
            .then_with(|| left.rule.cmp(&right.rule))
            .then_with(|| left.id.cmp(&right.id))
    });

    BlueprintInspection {
        issues,
        checked: BlueprintCheckCounts {
            schemas: snapshot.schemas.len(),
            drafts: snapshot.drafts.len(),
            edges: snapshot.drafts.iter().map(|draft| draft.edges.len()).sum(),
            rules: INSPECT_RULE_COUNT,
        },
        unreviewed_changes,
        active_annotations,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fnscope_model::{DraftFnStep, FnSchemaEdge, SchemaField, SchemaRelation};
    use std::collections::BTreeMap;

    fn field(id: &str, name: &str) -> SchemaField {
        SchemaField {
            id: id.to_owned(),
            name: name.to_owned(),
            field_type: "string".to_owned(),
            required: false,
            constraints: BTreeMap::new(),
        }
    }

    fn schema(id: &str, name: &str, fields: Vec<SchemaField>) -> SchemaRecord {
        SchemaRecord {
            id: id.to_owned(),
            name: name.to_owned(),
            description: None,
            fields,
            relations: Vec::new(),
            origin: "authored".to_owned(),
            source_file: None,
        }
    }

    fn draft(id: &str, name: &str, steps: Vec<DraftFnStep>) -> DraftFnRecord {
        DraftFnRecord {
            id: id.to_owned(),
            kind: "service".to_owned(),
            name: name.to_owned(),
            module: None,
            description: None,
            inputs: Vec::new(),
            steps,
            returns: String::new(),
            errors: Vec::new(),
            edges: Vec::new(),
        }
    }

    fn step(id: &str) -> DraftFnStep {
        DraftFnStep {
            id: id.to_owned(),
            title: format!("Step {id}"),
            ..Default::default()
        }
    }

    fn edge(id: &str, draft_id: &str, target: &str, kind: &str) -> FnSchemaEdge {
        FnSchemaEdge {
            id: id.to_owned(),
            fn_id: draft_id.to_owned(),
            target_kind: "schema".to_owned(),
            target_id: target.to_owned(),
            kind: kind.to_owned(),
            label: None,
        }
    }

    #[test]
    fn inspect_reports_the_five_checks_with_stable_keys_and_no_extras() {
        let mut wallet = schema("sch_wallet", "Wallet", vec![field("fld_owner", "ownerId")]);
        wallet.relations.push(SchemaRelation {
            id: "rel_bad".to_owned(),
            kind: "hasMany".to_owned(),
            target_schema_id: "sch_ghost".to_owned(),
            source_field: Some("ownerId".to_owned()),
            label: None,
        });
        let empty = schema("sch_empty", "AuditEvent", Vec::new());
        let mut load = draft("dfn_load", "loadWallet", vec![step("stp_1")]);
        load.edges
            .push(edge("fse_bad", "dfn_load", "sch_gone", "reads"));
        let snapshot = BlueprintSnapshot {
            blueprint: None,
            schemas: vec![wallet, empty],
            drafts: vec![load],
        };
        let inspection = inspect_blueprint(&snapshot, 2, 3, "scope_hsp");
        let keys: Vec<&str> = inspection
            .issues
            .iter()
            .map(|issue| issue.id.as_str())
            .collect();
        assert_eq!(
            keys,
            vec![
                "draft-edge-dangling:dfn_load:fse_bad",
                "schema-relation-dangling:sch_wallet:rel_bad",
                "schema-empty:sch_empty",
                "annotations-active",
                "graph-unreviewed",
            ]
        );
        assert_eq!(inspection.checked.rules, 5);
        assert_eq!(inspection.checked.schemas, 2);
        assert_eq!(inspection.checked.drafts, 1);
        assert_eq!(inspection.checked.edges, 1);
        assert_eq!(inspection.unreviewed_changes, 2);
        assert_eq!(inspection.active_annotations, 3);

        let rules: Vec<&str> = inspection
            .issues
            .iter()
            .map(|issue| issue.rule.as_str())
            .collect();
        assert_eq!(
            rules,
            vec![
                "draft-edge-dangling",
                "schema-relation-dangling",
                "schema-empty",
                "annotations-active",
                "graph-unreviewed"
            ]
        );
    }

    #[test]
    fn dangling_edge_and_relation_carry_complete_pruning_patches_and_anchors() {
        let mut wallet = schema("sch_wallet", "Wallet", vec![field("fld_owner", "ownerId")]);
        wallet.relations.push(SchemaRelation {
            id: "rel_bad".to_owned(),
            kind: "hasMany".to_owned(),
            target_schema_id: "sch_ghost".to_owned(),
            source_field: Some("ownerId".to_owned()),
            label: None,
        });
        let mut load = draft("dfn_load", "loadWallet", vec![step("stp_1"), step("stp_2")]);
        load.edges
            .push(edge("fse_bad", "dfn_load", "sch_gone", "reads"));
        load.edges
            .push(edge("fse_ok", "dfn_load", "sch_wallet", "reads"));
        let snapshot = BlueprintSnapshot {
            blueprint: None,
            schemas: vec![wallet],
            drafts: vec![load],
        };
        let inspection = inspect_blueprint(&snapshot, 0, 0, "scope_hsp");

        let edge_issue = inspection
            .issues
            .iter()
            .find(|issue| issue.rule == "draft-edge-dangling")
            .expect("dangling edge issue");
        assert!(edge_issue.auto_fixable);
        assert_eq!(
            edge_issue
                .anchor
                .as_ref()
                .and_then(|anchor| anchor.after_step.as_deref()),
            Some("stp_2")
        );
        let patch = edge_issue.patch.as_ref().expect("edge patch");
        assert_eq!(patch.resource, "draft");
        assert_eq!(patch.id, "dfn_load");
        let body: DraftFnRecord = serde_json::from_value(patch.body.clone()).expect("draft body");
        assert_eq!(body.edges.len(), 1);
        assert_eq!(body.edges[0].id, "fse_ok");
        assert_eq!(body.steps.len(), 2);

        let relation_issue = inspection
            .issues
            .iter()
            .find(|issue| issue.rule == "schema-relation-dangling")
            .expect("dangling relation issue");
        assert!(relation_issue.auto_fixable);
        assert_eq!(
            relation_issue
                .anchor
                .as_ref()
                .and_then(|anchor| anchor.field.as_deref()),
            Some("ownerId")
        );
        let patch = relation_issue.patch.as_ref().expect("relation patch");
        assert_eq!(patch.resource, "schema");
        let body: SchemaRecord = serde_json::from_value(patch.body.clone()).expect("schema body");
        assert!(body.relations.is_empty());
        assert_eq!(body.fields.len(), 1);

        // Empty schema and info issues are never auto-fixable.
        assert!(!inspection
            .issues
            .iter()
            .filter(|issue| issue.rule != "draft-edge-dangling"
                && issue.rule != "schema-relation-dangling")
            .any(|issue| issue.auto_fixable || issue.patch.is_some()));
    }

    #[test]
    fn empty_snapshot_is_clean_and_repeat_runs_match() {
        let clean = inspect_blueprint(&BlueprintSnapshot::default(), 0, 0, "scope_x");
        assert!(clean.issues.is_empty());
        assert_eq!(clean.checked.rules, 5);

        let mut empty = schema("sch_a", "A", Vec::new());
        empty.relations.clear();
        let snapshot = BlueprintSnapshot {
            blueprint: None,
            schemas: vec![empty],
            drafts: Vec::new(),
        };
        let first = inspect_blueprint(&snapshot, 0, 1, "");
        let second = inspect_blueprint(&snapshot, 0, 1, "");
        assert_eq!(first, second);
        let project_issue = first
            .issues
            .iter()
            .find(|issue| issue.rule == "annotations-active")
            .expect("active annotations issue");
        assert_eq!(project_issue.target_id, "project");
    }

    #[test]
    fn project_issues_use_the_project_scope_and_peer_draft_edges_are_valid() {
        let mut caller = draft("dfn_caller", "caller", vec![step("stp_1")]);
        caller.edges.push(FnSchemaEdge {
            id: "fse_call".to_owned(),
            fn_id: "dfn_caller".to_owned(),
            target_kind: "draft".to_owned(),
            target_id: "dfn_callee".to_owned(),
            kind: "calls".to_owned(),
            label: None,
        });
        let callee = draft("dfn_callee", "callee", vec![step("stp_2")]);
        let snapshot = BlueprintSnapshot {
            blueprint: None,
            schemas: Vec::new(),
            drafts: vec![caller, callee],
        };
        let inspection = inspect_blueprint(&snapshot, 1, 1, "scope_hsp");
        assert!(!inspection
            .issues
            .iter()
            .any(|issue| issue.rule == "draft-edge-dangling"));
        for issue in &inspection.issues {
            assert_eq!(issue.target_kind, "project");
            assert_eq!(issue.target_id, "scope_hsp");
        }
    }
}

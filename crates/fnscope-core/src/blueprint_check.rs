//! Deterministic gap-check rules over one [`BlueprintSnapshot`].
//!
//! The checker is pure: it never writes and never calls a model. Findings and their
//! optional patches are derived only from the snapshot, so two runs over the same
//! input return the same ordered list and lets tests and agents rely on the ids.

use std::collections::{BTreeMap, HashSet};

use fnscope_model::{
    BlueprintCheck, BlueprintCheckCounts, BlueprintFinding, BlueprintPatch, BlueprintSnapshot,
    DraftFnRecord, SchemaRecord,
};

/// Number of rules this version runs; reported in the check counts.
const RULE_COUNT: usize = 9;

/// Words that mark a step title or detail as a data mutation.
const WRITE_WORDS: [&str; 9] = [
    "insert", "update", "delete", "save", "write", "mutate", "persist", "charge", "create",
];

/// Field-type words that store money as an approximation instead of an integer amount.
const FLOAT_TYPES: [&str; 7] = [
    "float", "f32", "f64", "double", "number", "decimal", "numeric",
];

/// Name fragments that mark a field as money.
const MONEY_WORDS: [&str; 5] = ["balance", "amount", "price", "total", "cost"];

/// Orders findings: errors first, then warnings, then info.
fn severity_rank(severity: &str) -> u8 {
    match severity {
        "error" => 0,
        "warning" => 1,
        _ => 2,
    }
}

/// Replaces every character outside `[A-Za-z0-9_-]` so a finding id is URL- and key-safe.
fn sanitize_target(target: &str) -> String {
    target
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
                ch
            } else {
                '_'
            }
        })
        .collect()
}

/// Builds a finding with the deterministic `fnd_<rule>_<target>` id.
fn finding(
    severity: &str,
    rule: &str,
    target_id: &str,
    target_kind: &str,
    message: String,
    patch: Option<BlueprintPatch>,
) -> BlueprintFinding {
    BlueprintFinding {
        id: format!("fnd_{rule}_{}", sanitize_target(target_id)),
        severity: severity.to_owned(),
        rule: rule.to_owned(),
        target_id: target_id.to_owned(),
        target_kind: target_kind.to_owned(),
        message,
        patch,
    }
}

/// Reports whether a freeform step text names a write.
fn is_write_text(text: &str) -> bool {
    let lower = text.to_lowercase();
    WRITE_WORDS.iter().any(|word| lower.contains(word))
}

/// Reports whether an edge kind is a mutation.
fn is_write_kind(kind: &str) -> bool {
    matches!(
        kind.to_lowercase().as_str(),
        "mutates" | "creates" | "deletes"
    )
}

/// Reports whether a field name/type pair is money stored as an approximation.
fn is_money_float(name: &str, field_type: &str) -> bool {
    let name = name.to_lowercase();
    let field_type = field_type.to_lowercase();
    MONEY_WORDS.iter().any(|word| name.contains(word)) && FLOAT_TYPES.contains(&field_type.as_str())
}

/// Reports whether any step title or detail mentions a transaction boundary.
fn mentions_transaction(draft: &DraftFnRecord) -> bool {
    draft.steps.iter().any(|step| {
        step.title.to_lowercase().contains("transaction")
            || step.detail.to_lowercase().contains("transaction")
    })
}

/// Builds the complete schema PUT body that changes one field to `integer`.
fn money_patch(schema: &SchemaRecord, field_id: &str) -> Option<BlueprintPatch> {
    let mut patched = schema.clone();
    let field = patched
        .fields
        .iter_mut()
        .find(|field| field.id == field_id)?;
    field.field_type = "integer".to_owned();
    Some(BlueprintPatch {
        resource: "schema".to_owned(),
        id: schema.id.clone(),
        body: serde_json::to_value(&patched).unwrap_or(serde_json::Value::Null),
    })
}

/// Builds the complete draft PUT body with `UnexpectedError` and stamped edges.
fn error_branch_patch(draft: &DraftFnRecord) -> BlueprintPatch {
    let mut patched = draft.clone();
    patched.errors.push("UnexpectedError".to_owned());
    for edge in &mut patched.edges {
        edge.fn_id = patched.id.clone();
    }
    BlueprintPatch {
        resource: "draft".to_owned(),
        id: draft.id.clone(),
        body: serde_json::to_value(&patched).unwrap_or(serde_json::Value::Null),
    }
}

/// Runs the nine rules and returns findings ordered by severity, target id and rule.
pub fn check_blueprint(snapshot: &BlueprintSnapshot) -> BlueprintCheck {
    let mut findings = Vec::new();
    let known_schemas: HashSet<&str> = snapshot
        .schemas
        .iter()
        .map(|schema| schema.id.as_str())
        .collect();
    let known_drafts: HashSet<&str> = snapshot
        .drafts
        .iter()
        .map(|draft| draft.id.as_str())
        .collect();

    for schema in &snapshot.schemas {
        if schema.fields.is_empty() {
            findings.push(finding(
                "warning",
                "empty_schema",
                &schema.id,
                "schema",
                format!("schema {} has no fields", schema.name),
                None,
            ));
        }

        let has_id = schema
            .fields
            .iter()
            .any(|field| field.name.eq_ignore_ascii_case("id"));
        let has_unique = schema
            .fields
            .iter()
            .any(|field| field.constraints.contains_key("unique"));
        if !has_id && !has_unique {
            findings.push(finding(
                "info",
                "missing_primary_id",
                &schema.id,
                "schema",
                format!(
                    "schema {} has neither an id field nor a unique field",
                    schema.name
                ),
                None,
            ));
        }

        for field in &schema.fields {
            if is_money_float(&field.name, &field.field_type) {
                findings.push(finding(
                    "warning",
                    "money_as_float",
                    &field.id,
                    "field",
                    format!(
                        "field {} uses {} to store money; use integer minor units",
                        field.name, field.field_type
                    ),
                    money_patch(schema, &field.id),
                ));
            }
        }
    }

    for draft in &snapshot.drafts {
        if draft.steps.is_empty() {
            findings.push(finding(
                "warning",
                "draft_without_steps",
                &draft.id,
                "draft",
                format!("draft {} has no steps", draft.name),
                None,
            ));
        }

        if draft.edges.is_empty() {
            findings.push(finding(
                "info",
                "draft_not_wired",
                &draft.id,
                "draft",
                format!("draft {} has no schema edges", draft.name),
                None,
            ));
        }

        let writes: Vec<_> = draft
            .steps
            .iter()
            .filter(|step| is_write_text(&step.title) || is_write_text(&step.detail))
            .collect();
        let mutates = draft.edges.iter().any(|edge| is_write_kind(&edge.kind));
        if (mutates || !writes.is_empty()) && draft.errors.is_empty() {
            findings.push(finding(
                "warning",
                "mutation_without_error_branch",
                &draft.id,
                "draft",
                format!("draft {} changes data without an error branch", draft.name),
                Some(error_branch_patch(draft)),
            ));
        }

        if writes.len() >= 2 && !mentions_transaction(draft) {
            let second = writes[1];
            findings.push(finding(
                "warning",
                "multi_mutation_transaction",
                &second.id,
                "step",
                format!(
                    "draft {} has {} write steps and no transaction boundary",
                    draft.name,
                    writes.len()
                ),
                None,
            ));
        }

        if let Some(unknown) = draft
            .edges
            .iter()
            .find(|edge| !match edge.target_kind.as_str() {
                "draft" => known_drafts.contains(edge.target_id.as_str()),
                "schema" => known_schemas.contains(edge.target_id.as_str()),
                _ => false,
            })
        {
            let target = if unknown.target_kind == "draft" {
                "draft"
            } else {
                "schema"
            };
            findings.push(finding(
                "error",
                "unknown_edge_target",
                &draft.id,
                "draft",
                format!(
                    "edge to {} does not resolve to a {target} in this project",
                    unknown.target_id
                ),
                None,
            ));
        }

        let mut seen: BTreeMap<(&str, &str, &str, &str), usize> = BTreeMap::new();
        for edge in &draft.edges {
            let label = edge.label.as_deref().unwrap_or("");
            *seen
                .entry((
                    edge.target_kind.as_str(),
                    edge.target_id.as_str(),
                    edge.kind.as_str(),
                    label,
                ))
                .or_insert(0) += 1;
        }
        let duplicates = seen.values().filter(|count| **count > 1).count();
        if duplicates > 0 {
            findings.push(finding(
                "warning",
                "duplicate_edge",
                &draft.id,
                "draft",
                format!(
                    "draft {} repeats {} edge key(s) with the same target, kind and label",
                    draft.name, duplicates
                ),
                None,
            ));
        }
    }

    findings.sort_by(|left, right| {
        severity_rank(&left.severity)
            .cmp(&severity_rank(&right.severity))
            .then_with(|| left.target_id.cmp(&right.target_id))
            .then_with(|| left.rule.cmp(&right.rule))
    });

    BlueprintCheck {
        findings,
        checked: BlueprintCheckCounts {
            schemas: snapshot.schemas.len(),
            drafts: snapshot.drafts.len(),
            edges: snapshot.drafts.iter().map(|draft| draft.edges.len()).sum(),
            rules: RULE_COUNT,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fnscope_model::{DraftFnStep, FnSchemaEdge, SchemaField};
    use std::collections::BTreeMap;

    /// Builds a schema with the supplied fields.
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

    /// Builds one field; constraints start empty.
    fn field(id: &str, name: &str, field_type: &str) -> SchemaField {
        SchemaField {
            id: id.to_owned(),
            name: name.to_owned(),
            field_type: field_type.to_owned(),
            required: false,
            constraints: BTreeMap::new(),
        }
    }

    /// Builds a draft with a step and, optionally, a mutates edge.
    fn draft(id: &str, steps: Vec<DraftFnStep>, edges: Vec<FnSchemaEdge>) -> DraftFnRecord {
        DraftFnRecord {
            id: id.to_owned(),
            kind: "service".to_owned(),
            name: format!("draft {id}"),
            module: None,
            description: None,
            inputs: Vec::new(),
            steps,
            returns: String::new(),
            errors: Vec::new(),
            edges,
        }
    }

    /// Builds a step with an explicit id.
    fn step(id: &str, title: &str) -> DraftFnStep {
        DraftFnStep {
            id: id.to_owned(),
            title: title.to_owned(),
            detail: String::new(),
            ..Default::default()
        }
    }

    /// Builds an edge owned by a draft.
    fn edge(id: &str, draft_id: &str, target: &str, kind: &str, label: &str) -> FnSchemaEdge {
        FnSchemaEdge {
            id: id.to_owned(),
            fn_id: draft_id.to_owned(),
            target_kind: "schema".to_owned(),
            target_id: target.to_owned(),
            kind: kind.to_owned(),
            label: Some(label.to_owned()),
        }
    }

    /// Returns the rules present in a check result.
    fn rules(check: &BlueprintCheck) -> Vec<&str> {
        check
            .findings
            .iter()
            .map(|finding| finding.rule.as_str())
            .collect()
    }

    #[test]
    fn money_as_float_repairs_only_that_field_and_keeps_the_record_complete() {
        let mut wallet_field = field("fld_balance", "balance", "DECIMAL");
        wallet_field
            .constraints
            .insert("min".to_owned(), serde_json::json!(0));
        let snapshot = BlueprintSnapshot {
            blueprint: None,
            schemas: vec![schema(
                "sch_wallet",
                "Wallet",
                vec![wallet_field, field("fld_owner", "owner", "string")],
            )],
            drafts: Vec::new(),
        };
        let check = check_blueprint(&snapshot);
        let found = check
            .findings
            .iter()
            .find(|finding| finding.rule == "money_as_float")
            .expect("money float must fire");
        assert_eq!(found.severity, "warning");
        assert_eq!(found.target_kind, "field");
        assert_eq!(found.target_id, "fld_balance");
        assert_eq!(found.id, "fnd_money_as_float_fld_balance");

        let patch = found.patch.as_ref().expect("money finding carries a patch");
        assert_eq!(patch.resource, "schema");
        assert_eq!(patch.id, "sch_wallet");
        let body: SchemaRecord =
            serde_json::from_value(patch.body.clone()).expect("patch body is a complete schema");
        assert_eq!(body.fields[0].field_type, "integer");
        assert_eq!(body.fields[1].field_type, "string");
        assert_eq!(body.fields[0].constraints["min"], 0);

        // An integer balance or a non-money float stays quiet.
        let quiet = BlueprintSnapshot {
            blueprint: None,
            schemas: vec![schema(
                "sch_wallet",
                "Wallet",
                vec![
                    field("fld_balance", "balance", "integer"),
                    field("fld_ratio", "ratio", "float"),
                ],
            )],
            drafts: Vec::new(),
        };
        assert!(!rules(&check_blueprint(&quiet)).contains(&"money_as_float"));
    }

    #[test]
    fn missing_primary_id_requires_named_id_or_a_unique_field() {
        let snapshot = BlueprintSnapshot {
            blueprint: None,
            schemas: vec![schema(
                "sch_user",
                "User",
                vec![field("fld_email", "email", "string")],
            )],
            drafts: Vec::new(),
        };
        let check = check_blueprint(&snapshot);
        let found = check
            .findings
            .iter()
            .find(|finding| finding.rule == "missing_primary_id")
            .expect("missing id must fire");
        assert_eq!(found.severity, "info");
        assert!(found.patch.is_none());

        let mut unique = field("fld_email", "email", "string");
        unique
            .constraints
            .insert("unique".to_owned(), serde_json::json!(true));
        let quiet = BlueprintSnapshot {
            blueprint: None,
            schemas: vec![schema("sch_user", "User", vec![unique])],
            drafts: Vec::new(),
        };
        assert!(!rules(&check_blueprint(&quiet)).contains(&"missing_primary_id"));
    }

    #[test]
    fn empty_schema_fires_only_for_a_schema_without_fields() {
        let snapshot = BlueprintSnapshot {
            blueprint: None,
            schemas: vec![schema("sch_empty", "Empty", Vec::new())],
            drafts: Vec::new(),
        };
        let check = check_blueprint(&snapshot);
        let found = check
            .findings
            .iter()
            .find(|finding| finding.rule == "empty_schema")
            .expect("empty schema must fire");
        assert_eq!(found.severity, "warning");
        assert_eq!(found.target_kind, "schema");
    }

    #[test]
    fn draft_without_steps_fires_for_an_empty_step_list() {
        let snapshot = BlueprintSnapshot {
            blueprint: None,
            schemas: vec![schema("sch_a", "A", vec![field("fld_id", "id", "uuid")])],
            drafts: vec![draft(
                "dfn_empty",
                Vec::new(),
                vec![edge("fse_1", "dfn_empty", "sch_a", "reads", "loads")],
            )],
        };
        let check = check_blueprint(&snapshot);
        let found = check
            .findings
            .iter()
            .find(|finding| finding.rule == "draft_without_steps")
            .expect("empty draft must fire");
        assert_eq!(found.severity, "warning");
        assert_eq!(found.target_id, "dfn_empty");
    }

    #[test]
    fn mutation_without_error_branch_patches_a_complete_draft() {
        let snapshot = BlueprintSnapshot {
            blueprint: None,
            schemas: vec![schema(
                "sch_order",
                "Order",
                vec![field("fld_id", "id", "uuid")],
            )],
            drafts: vec![draft(
                "dfn_checkout",
                vec![step("stp_charge", "Charge the card")],
                vec![edge(
                    "fse_order",
                    "dfn_checkout",
                    "sch_order",
                    "mutates",
                    "writes",
                )],
            )],
        };
        let check = check_blueprint(&snapshot);
        let found = check
            .findings
            .iter()
            .find(|finding| finding.rule == "mutation_without_error_branch")
            .expect("missing error branch must fire");
        assert_eq!(found.severity, "warning");
        let patch = found.patch.as_ref().expect("mutation finding has a patch");
        assert_eq!(patch.resource, "draft");
        assert_eq!(patch.id, "dfn_checkout");
        let body: DraftFnRecord =
            serde_json::from_value(patch.body.clone()).expect("patch body is a complete draft");
        assert_eq!(body.errors, vec!["UnexpectedError".to_owned()]);
        assert_eq!(body.edges[0].fn_id, "dfn_checkout");
        assert_eq!(body.steps[0].title, "Charge the card");

        let mut quiet_draft = body;
        quiet_draft.errors.push("card declined".to_owned());
        let quiet = BlueprintSnapshot {
            blueprint: None,
            schemas: vec![schema(
                "sch_order",
                "Order",
                vec![field("fld_id", "id", "uuid")],
            )],
            drafts: vec![quiet_draft],
        };
        assert!(!rules(&check_blueprint(&quiet)).contains(&"mutation_without_error_branch"));
    }

    #[test]
    fn multi_mutation_transaction_targets_the_second_write_step() {
        let snapshot = BlueprintSnapshot {
            blueprint: None,
            schemas: vec![schema(
                "sch_order",
                "Order",
                vec![field("fld_id", "id", "uuid")],
            )],
            drafts: vec![draft(
                "dfn_bulk",
                vec![
                    step("stp_first", "Insert the order"),
                    step("stp_read", "Read the receipt"),
                    step("stp_second", "Update the ledger"),
                ],
                vec![edge("fse_1", "dfn_bulk", "sch_order", "mutates", "writes")],
            )],
        };
        let check = check_blueprint(&snapshot);
        let found = check
            .findings
            .iter()
            .find(|finding| finding.rule == "multi_mutation_transaction")
            .expect("multi mutation must fire");
        assert_eq!(found.target_kind, "step");
        assert_eq!(found.target_id, "stp_second");

        let mut wrapped = snapshot;
        wrapped.drafts[0].steps[2].detail = "Runs inside one transaction.".to_owned();
        assert!(!rules(&check_blueprint(&wrapped)).contains(&"multi_mutation_transaction"));
    }

    #[test]
    fn draft_not_wired_fires_when_no_edge_points_at_a_schema() {
        let snapshot = BlueprintSnapshot {
            blueprint: None,
            schemas: vec![schema(
                "sch_order",
                "Order",
                vec![field("fld_id", "id", "uuid")],
            )],
            drafts: vec![draft(
                "dfn_loose",
                vec![step("stp_one", "Read the input")],
                Vec::new(),
            )],
        };
        let check = check_blueprint(&snapshot);
        let found = check
            .findings
            .iter()
            .find(|finding| finding.rule == "draft_not_wired")
            .expect("unwired draft must fire");
        assert_eq!(found.severity, "info");
        assert_eq!(found.target_kind, "draft");
    }

    #[test]
    fn unknown_edge_target_is_an_error_and_known_targets_stay_quiet() {
        let snapshot = BlueprintSnapshot {
            blueprint: None,
            schemas: vec![schema(
                "sch_order",
                "Order",
                vec![field("fld_id", "id", "uuid")],
            )],
            drafts: vec![draft(
                "dfn_ghost",
                vec![step("stp_one", "Read the input")],
                vec![edge("fse_1", "dfn_ghost", "sch_ghost", "reads", "loads")],
            )],
        };
        let check = check_blueprint(&snapshot);
        let found = check
            .findings
            .iter()
            .find(|finding| finding.rule == "unknown_edge_target")
            .expect("unknown target must fire");
        assert_eq!(found.severity, "error");
        assert_eq!(found.target_kind, "draft");
        assert_eq!(check.findings[0].severity, "error", "errors sort first");

        let mut quiet = snapshot;
        quiet.drafts[0].edges[0].target_id = "sch_order".to_owned();
        assert!(!rules(&check_blueprint(&quiet)).contains(&"unknown_edge_target"));
    }

    #[test]
    fn duplicate_edge_reports_the_draft_once() {
        let snapshot = BlueprintSnapshot {
            blueprint: None,
            schemas: vec![schema(
                "sch_order",
                "Order",
                vec![field("fld_id", "id", "uuid")],
            )],
            drafts: vec![draft(
                "dfn_repeat",
                vec![step("stp_one", "Read the input")],
                vec![
                    edge("fse_a", "dfn_repeat", "sch_order", "reads", "loads"),
                    edge("fse_b", "dfn_repeat", "sch_order", "reads", "loads"),
                ],
            )],
        };
        let check = check_blueprint(&snapshot);
        let found: Vec<_> = check
            .findings
            .iter()
            .filter(|finding| finding.rule == "duplicate_edge")
            .collect();
        assert_eq!(
            found.len(),
            1,
            "one finding per draft, not per repeated edge"
        );
        assert_eq!(found[0].target_id, "dfn_repeat");

        let mut quiet = snapshot;
        quiet.drafts[0].edges[1].label = Some("also loads".to_owned());
        assert!(!rules(&check_blueprint(&quiet)).contains(&"duplicate_edge"));
    }

    #[test]
    fn checks_are_deterministic_and_sort_by_severity_target_then_rule() {
        let snapshot = BlueprintSnapshot {
            blueprint: None,
            schemas: vec![
                schema(
                    "sch_wallet",
                    "Wallet",
                    vec![field("fld_balance", "balance", "float")],
                ),
                schema("sch_empty", "Empty", Vec::new()),
            ],
            drafts: vec![draft(
                "dfn_ghost",
                vec![step("stp_one", "Write the row")],
                vec![edge("fse_1", "dfn_ghost", "sch_ghost", "mutates", "writes")],
            )],
        };
        let first = check_blueprint(&snapshot);
        let second = check_blueprint(&snapshot);
        assert_eq!(first, second, "two runs must be identical");
        assert!(first
            .findings
            .windows(2)
            .all(|pair| severity_rank(&pair[0].severity) <= severity_rank(&pair[1].severity)));
        assert_eq!(first.checked.rules, RULE_COUNT);
        assert_eq!(first.checked.schemas, 2);
        assert_eq!(first.checked.drafts, 1);
        assert_eq!(first.checked.edges, 1);
    }

    #[test]
    fn peer_draft_call_edge_is_valid_and_clears_draft_not_wired() {
        let mut caller = draft(
            "dfn_create",
            vec![step("stp_one", "Create reservation")],
            vec![FnSchemaEdge {
                id: "fse_call".to_owned(),
                fn_id: "dfn_create".to_owned(),
                target_kind: "draft".to_owned(),
                target_id: "dfn_validate".to_owned(),
                kind: "calls".to_owned(),
                label: None,
            }],
        );
        caller.errors = vec!["UnexpectedError".to_owned()];
        let mut callee = draft(
            "dfn_validate",
            vec![step("stp_validate", "Validate guest")],
            vec![edge(
                "fse_schema",
                "dfn_validate",
                "sch_guest",
                "reads",
                "guest",
            )],
        );
        callee.errors = vec!["UnexpectedError".to_owned()];
        let snapshot = BlueprintSnapshot {
            blueprint: None,
            schemas: vec![schema(
                "sch_guest",
                "Guest",
                vec![field("fld_id", "id", "string")],
            )],
            drafts: vec![caller, callee],
        };
        let result = check_blueprint(&snapshot);
        let found = rules(&result);
        assert!(!found.contains(&"unknown_edge_target"), "{found:?}");
        assert!(!found.contains(&"draft_not_wired"), "{found:?}");
    }

    #[test]
    fn empty_snapshot_has_no_findings_and_zeroed_counts() {
        let check = check_blueprint(&BlueprintSnapshot::default());
        assert!(check.findings.is_empty());
        assert_eq!(
            check.checked,
            BlueprintCheckCounts {
                schemas: 0,
                drafts: 0,
                edges: 0,
                rules: RULE_COUNT,
            }
        );
    }

    #[test]
    fn finding_ids_replace_every_unsafe_character() {
        let mut unsafe_field = field("fld/bal ance:1", "balance", "float");
        unsafe_field.name = "balance".to_owned();
        let snapshot = BlueprintSnapshot {
            blueprint: None,
            schemas: vec![schema("sch_wallet", "Wallet", vec![unsafe_field])],
            drafts: Vec::new(),
        };
        let check = check_blueprint(&snapshot);
        let found = check
            .findings
            .iter()
            .find(|finding| finding.rule == "money_as_float")
            .expect("money finding");
        assert_eq!(found.id, "fnd_money_as_float_fld_bal_ance_1");
    }
}

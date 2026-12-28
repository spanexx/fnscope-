use super::*;

#[test]
fn schemas_create_list_and_get_in_creation_order() {
    let (_dir, store, target) = project_with_store("schema-crud");
    let created = store
        .create_schema(&target, &sample_schema())
        .expect("create user");
    let user = match created {
        CreateSchemaOutcome::Created(schema) => schema,
        CreateSchemaOutcome::Duplicate => panic!("first create must not be a duplicate"),
    };
    assert!(user.id.starts_with("sch_"));
    assert!(user.fields.iter().all(|field| !field.id.is_empty()));

    let mut wallet = SchemaRecord {
        id: String::new(),
        name: "Wallet".to_owned(),
        description: None,
        fields: vec![SchemaField {
            id: String::new(),
            name: "balance".to_owned(),
            field_type: "money".to_owned(),
            required: true,
            constraints: BTreeMap::new(),
        }],
        relations: vec![SchemaRelation {
            id: String::new(),
            kind: "belongsTo".to_owned(),
            target_schema_id: user.id.clone(),
            source_field: None,
            label: Some("owner".to_owned()),
        }],
        origin: "authored".to_owned(),
        source_file: None,
    };
    wallet.ensure_ids();
    assert!(matches!(
        store
            .create_schema(&target, &wallet)
            .expect("create wallet"),
        CreateSchemaOutcome::Created(_)
    ));

    let listed = store.list_schemas(&target).expect("list");
    assert_eq!(
        listed
            .iter()
            .map(|schema| schema.name.as_str())
            .collect::<Vec<_>>(),
        vec!["User", "Wallet"],
        "schemas must keep creation order"
    );
    assert_eq!(listed[0].fields.len(), 2);
    assert_eq!(listed[1].relations[0].target_schema_id, user.id);
    assert_eq!(
        store.get_schema(&target, &user.id).expect("get"),
        Some(listed[0].clone())
    );
    assert!(store
        .get_schema(&target, "sch_absent")
        .expect("get")
        .is_none());
}

#[test]
fn duplicate_schema_id_is_reported_without_overwriting() {
    let (_dir, store, target) = project_with_store("schema-duplicate");
    let mut schema = sample_schema();
    schema.id = "sch_fixed".to_owned();
    assert!(matches!(
        store.create_schema(&target, &schema).expect("first create"),
        CreateSchemaOutcome::Created(_)
    ));

    schema.name = "Replaced".to_owned();
    assert_eq!(
        store
            .create_schema(&target, &schema)
            .expect("second create"),
        CreateSchemaOutcome::Duplicate
    );
    let listed = store.list_schemas(&target).expect("list");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "User", "duplicate must not overwrite");
}

#[test]
fn upsert_replaces_children_and_keeps_position_and_kept_ids() {
    let (_dir, store, target) = project_with_store("schema-upsert");
    let user = match store
        .create_schema(&target, &sample_schema())
        .expect("create user")
    {
        CreateSchemaOutcome::Created(schema) => schema,
        CreateSchemaOutcome::Duplicate => panic!("first create must not be a duplicate"),
    };
    let mut wallet = SchemaRecord {
        id: "sch_wallet".to_owned(),
        name: "Wallet".to_owned(),
        description: None,
        fields: vec![SchemaField {
            id: "fld_balance".to_owned(),
            name: "balance".to_owned(),
            field_type: "money".to_owned(),
            required: true,
            constraints: BTreeMap::new(),
        }],
        relations: vec![SchemaRelation {
            id: "rel_owner".to_owned(),
            kind: "belongsTo".to_owned(),
            target_schema_id: user.id.clone(),
            source_field: None,
            label: None,
        }],
        origin: "authored".to_owned(),
        source_file: None,
    };
    store
        .create_schema(&target, &wallet)
        .expect("create wallet");

    // Keep the first field id, drop the second field and drop the relation.
    wallet.fields.truncate(1);
    wallet.relations.clear();
    wallet.fields.push(SchemaField {
        id: "fld_created".to_owned(),
        name: "createdAt".to_owned(),
        field_type: "datetime".to_owned(),
        required: true,
        constraints: BTreeMap::new(),
    });
    let updated = store.upsert_schema(&target, &wallet).expect("upsert");
    assert_eq!(updated.fields.len(), 2);
    assert_eq!(updated.fields[0].id, "fld_balance");
    assert!(updated.relations.is_empty());

    let listed = store.list_schemas(&target).expect("list");
    assert_eq!(
        listed
            .iter()
            .map(|schema| schema.name.as_str())
            .collect::<Vec<_>>(),
        vec!["User", "Wallet"],
        "an update must keep creation position"
    );
    assert_eq!(listed[1].relations.len(), 0);
    assert_eq!(
        store.get_schema(&target, "sch_wallet").expect("get"),
        Some(updated)
    );
}

#[test]
fn unknown_relation_target_is_rejected() {
    let (_dir, store, target) = project_with_store("schema-target");
    let mut schema = sample_schema();
    schema.relations.push(SchemaRelation {
        id: "rel_missing".to_owned(),
        kind: "belongsTo".to_owned(),
        target_schema_id: "sch_absent".to_owned(),
        source_field: None,
        label: None,
    });
    let error = store
        .create_schema(&target, &schema)
        .expect_err("unknown target must be rejected");
    assert!(error.to_string().contains("unknown schema"));
    assert!(store.list_schemas(&target).expect("list").is_empty());
}

#[test]
fn delete_is_blocked_by_another_schema_but_not_by_a_self_relation() {
    let (_dir, store, target) = project_with_store("schema-delete");
    let user = match store
        .create_schema(&target, &sample_schema())
        .expect("create user")
    {
        CreateSchemaOutcome::Created(schema) => schema,
        CreateSchemaOutcome::Duplicate => panic!("first create must not be a duplicate"),
    };
    let wallet = SchemaRecord {
        id: "sch_wallet".to_owned(),
        name: "Wallet".to_owned(),
        description: None,
        fields: Vec::new(),
        relations: vec![SchemaRelation {
            id: "rel_owner".to_owned(),
            kind: "belongsTo".to_owned(),
            target_schema_id: user.id.clone(),
            source_field: None,
            label: None,
        }],
        origin: "authored".to_owned(),
        source_file: None,
    };
    store
        .create_schema(&target, &wallet)
        .expect("create wallet");

    match store
        .delete_schema(&target, &user.id)
        .expect("blocked delete")
    {
        DeleteSchemaOutcome::Referenced { schemas, drafts } => {
            assert_eq!(schemas.len(), 1);
            assert_eq!(schemas[0].schema_id, "sch_wallet");
            assert_eq!(schemas[0].relation_ids, vec!["rel_owner"]);
            assert!(drafts.is_empty(), "no draft edges target this schema");
        }
        other => panic!("expected Referenced, got {other:?}"),
    }
    assert_eq!(store.list_schemas(&target).expect("list").len(), 2);

    assert!(matches!(
        store
            .delete_schema(&target, "sch_wallet")
            .expect("delete wallet"),
        DeleteSchemaOutcome::Deleted(_)
    ));
    assert!(matches!(
        store.delete_schema(&target, &user.id).expect("delete user"),
        DeleteSchemaOutcome::Deleted(_)
    ));
    assert!(store.list_schemas(&target).expect("list").is_empty());

    // A self-relation must not prevent deleting its own schema.
    let mut node = sample_schema();
    node.id = "sch_node".to_owned();
    node.name = "Node".to_owned();
    node.relations.push(SchemaRelation {
        id: "rel_parent".to_owned(),
        kind: "hasOne".to_owned(),
        target_schema_id: "sch_node".to_owned(),
        source_field: None,
        label: Some("parent".to_owned()),
    });
    store.create_schema(&target, &node).expect("create node");
    assert!(matches!(
        store
            .delete_schema(&target, "sch_node")
            .expect("delete node"),
        DeleteSchemaOutcome::Deleted(_)
    ));
}

#[test]
fn schema_relation_source_field_round_trips() {
    let (_dir, store, target) = project_with_store("relation-source-field");
    let guest = match store
        .create_schema(&target, &sample_schema())
        .expect("create guest")
    {
        CreateSchemaOutcome::Created(schema) => schema,
        CreateSchemaOutcome::Duplicate => panic!("first create must not be a duplicate"),
    };
    let mut reservation = sample_schema();
    reservation.id = "sch_reservation".to_owned();
    reservation.name = "Reservation".to_owned();
    reservation.relations = vec![SchemaRelation {
        id: String::new(),
        kind: "belongsTo".to_owned(),
        target_schema_id: guest.id.clone(),
        source_field: Some("guestId".to_owned()),
        label: Some("guest".to_owned()),
    }];
    store
        .create_schema(&target, &reservation)
        .expect("create reservation");
    let loaded = store
        .get_schema(&target, "sch_reservation")
        .expect("get schema")
        .expect("stored");
    assert_eq!(loaded.relations[0].source_field.as_deref(), Some("guestId"));
}

#[test]
fn draft_to_draft_edge_round_trips_and_rejects_unknown_target() {
    let (_dir, store, target) = project_with_store("draft-target");
    let validate = DraftFnRecord {
        id: "dfn_validate".to_owned(),
        kind: "function".to_owned(),
        name: "validateGuestInput".to_owned(),
        module: Some("src/validation/hotelValidation.ts".to_owned()),
        description: None,
        inputs: Vec::new(),
        steps: vec![DraftFnStep {
            id: "stp_validate".to_owned(),
            title: "Validate".to_owned(),
            ..Default::default()
        }],
        returns: "boolean".to_owned(),
        errors: Vec::new(),
        edges: Vec::new(),
    };
    store
        .create_draft(&target, &validate)
        .expect("validate draft");
    let mut create = validate.clone();
    create.id = "dfn_create".to_owned();
    create.name = "createReservation".to_owned();
    create.edges = vec![FnSchemaEdge {
        id: String::new(),
        fn_id: String::new(),
        target_kind: "draft".to_owned(),
        target_id: "dfn_validate".to_owned(),
        kind: "calls".to_owned(),
        label: None,
    }];
    store.create_draft(&target, &create).expect("create draft");
    let loaded = store
        .get_draft(&target, "dfn_create")
        .expect("get draft")
        .expect("stored");
    assert_eq!(loaded.edges[0].target_kind, "draft");
    assert_eq!(loaded.edges[0].target_id, "dfn_validate");
    assert_eq!(loaded.edges[0].kind, "calls");

    let mut bad = create.clone();
    bad.id = "dfn_bad".to_owned();
    bad.edges[0].target_id = "dfn_missing".to_owned();
    let error = store
        .create_draft(&target, &bad)
        .expect_err("unknown draft target must be rejected");
    assert!(error.to_string().contains("unknown draft"));
}

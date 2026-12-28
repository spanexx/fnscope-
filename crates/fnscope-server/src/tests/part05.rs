use super::*;

#[tokio::test]
async fn generate_dry_run_is_read_only_and_apply_scans_the_new_function() {
    let dir = std::env::temp_dir().join(format!(
        "fnscope-generate-{}-{}",
        std::process::id(),
        stamp()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir must be creatable");
    let (app, scope_id) = generate_project_app(&dir).await;
    let target = dir.join("demo");

    let schema = call(
        app.clone(),
        schema_request(
            "POST",
            &format!("/api/scopes/{scope_id}/schemas"),
            Some(json!({
                "name": "User",
                "fields": [
                    {"name": "id", "fieldType": "uuid", "required": true},
                    {"name": "email", "fieldType": "string", "required": true}
                ]
            })),
        ),
    )
    .await;
    assert_eq!(schema.status(), StatusCode::OK);
    let draft = call(
        app.clone(),
        schema_request(
            "POST",
            &format!("/api/scopes/{scope_id}/drafts"),
            Some(json!({
                "kind": "function",
                "name": "createUser",
                "module": "accounts",
                "inputs": [{"name": "email", "fieldType": "string", "required": true}],
                "steps": [{"title": "Normalize the email"}],
                "returns": "string"
            })),
        ),
    )
    .await;
    assert_eq!(draft.status(), StatusCode::CREATED);

    let before = body_json(
        call(
            app.clone(),
            schema_request(
                "GET",
                &format!("/api/scopes/{scope_id}/fn-graph.json"),
                None,
            ),
        )
        .await,
    )
    .await;
    assert_eq!(before["functions"].as_array().expect("array").len(), 0);

    let dry = call(
        app.clone(),
        schema_request(
            "POST",
            &format!("/api/scopes/{scope_id}/generate"),
            Some(json!({ "dryRun": true })),
        ),
    )
    .await;
    assert_eq!(dry.status(), StatusCode::OK);
    let plan = body_json(dry).await;
    assert_eq!(plan["applied"], false);
    assert_eq!(plan["created"], 2);
    assert_eq!(plan["blocked"], 0);
    assert!(
        !target.join("src/models.ts").exists(),
        "dry run writes nothing"
    );
    assert!(!target.join("src/accounts/create-user.ts").exists());
    let unchanged_graph = body_json(
        call(
            app.clone(),
            schema_request(
                "GET",
                &format!("/api/scopes/{scope_id}/fn-graph.json"),
                None,
            ),
        )
        .await,
    )
    .await;
    assert_eq!(
        unchanged_graph["functions"]
            .as_array()
            .expect("array")
            .len(),
        0,
        "dry run leaves the graph unchanged"
    );

    let applied = call(
        app.clone(),
        schema_request(
            "POST",
            &format!("/api/scopes/{scope_id}/generate"),
            Some(json!({})),
        ),
    )
    .await;
    assert_eq!(applied.status(), StatusCode::OK);
    let plan = body_json(applied).await;
    assert_eq!(plan["applied"], true);
    assert_eq!(plan["created"], 2);
    assert_eq!(plan["links"].as_array().expect("links").len(), 1);
    assert!(target.join("src/models.ts").exists());
    let draft_body =
        std::fs::read_to_string(target.join("src/accounts/create-user.ts")).expect("draft file");
    assert!(draft_body.starts_with("// fnscope:generated"));

    let graph = body_json(
        call(
            app.clone(),
            schema_request(
                "GET",
                &format!("/api/scopes/{scope_id}/fn-graph.json"),
                None,
            ),
        )
        .await,
    )
    .await;
    assert!(
        graph["functions"]
            .as_array()
            .expect("functions")
            .iter()
            .any(|function| function["name"] == "createUser"),
        "the generated function must be scanned into the graph: {graph}"
    );

    let second = call(
        app.clone(),
        schema_request(
            "POST",
            &format!("/api/scopes/{scope_id}/generate"),
            Some(json!({})),
        ),
    )
    .await;
    let second = body_json(second).await;
    assert_eq!(second["unchanged"], 2);
    assert_eq!(second["created"], 0);

    // An unowned target is blocked; a later overwrite replaces it.
    std::fs::write(target.join("src/models.ts"), "// hand written models\n").expect("plant schema");
    std::fs::write(
        target.join("src/accounts/create-user.ts"),
        "export function createUser() {}\n",
    )
    .expect("plant draft");
    let blocked = call(
        app.clone(),
        schema_request(
            "POST",
            &format!("/api/scopes/{scope_id}/generate"),
            Some(json!({})),
        ),
    )
    .await;
    assert_eq!(blocked.status(), StatusCode::CONFLICT);
    assert_eq!(
        std::fs::read_to_string(target.join("src/accounts/create-user.ts")).expect("blocked file"),
        "export function createUser() {}\n"
    );

    let overwritten = call(
        app,
        schema_request(
            "POST",
            &format!("/api/scopes/{scope_id}/generate"),
            Some(json!({ "overwrite": true })),
        ),
    )
    .await;
    assert_eq!(overwritten.status(), StatusCode::OK);
    let plan = body_json(overwritten).await;
    assert_eq!(plan["updated"], 2);
    assert!(
        std::fs::read_to_string(target.join("src/accounts/create-user.ts"))
            .expect("updated")
            .starts_with("// fnscope:generated")
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn generate_route_maps_bad_bodies_and_unknown_scopes() {
    let dir = std::env::temp_dir().join(format!(
        "fnscope-generate-errors-{}-{}",
        std::process::id(),
        stamp()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir must be creatable");
    let (app, scope_id) = generate_project_app(&dir).await;

    let malformed = call(
        app.clone(),
        Request::builder()
            .method("POST")
            .uri(format!("/api/scopes/{scope_id}/generate"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from("not json"))
            .expect("request"),
    )
    .await;
    assert_eq!(malformed.status(), StatusCode::BAD_REQUEST);

    let missing = call(
        app,
        schema_request("POST", "/api/scopes/absent/generate", Some(json!({}))),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);

    // A database path that is a directory makes the store unavailable.
    let mut config = store_workspace_config(&dir);
    config.db_path = Some(dir.clone());
    config.scopes = vec![workspace::ScopeConfig {
        id: "demo".to_owned(),
        label: "demo".to_owned(),
        note: String::new(),
        scan_root: dir.clone(),
        display_root: ".".to_owned(),
        manifest_path: PathBuf::new(),
        project_root: Some(dir.to_string_lossy().into_owned()),
        default_function_id: None,
        invoke_mode: Some(InvokeMode::Simulate),
    }];
    config.default_scope = "demo".to_owned();
    let unavailable = call(
        workspace::workspace_router(config),
        schema_request("POST", "/api/scopes/demo/generate", Some(json!({}))),
    )
    .await;
    assert_eq!(unavailable.status(), StatusCode::SERVICE_UNAVAILABLE);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn schema_routes_create_list_update_and_delete() {
    let dir =
        std::env::temp_dir().join(format!("fnscope-schema-{}-{}", std::process::id(), stamp()));
    std::fs::create_dir_all(&dir).expect("temp dir must be creatable");
    let (app, scope_id) = schema_project_app(&dir).await;
    let base = format!("/api/scopes/{scope_id}/schemas");

    let created = call(
        app.clone(),
        schema_request(
            "POST",
            &base,
            Some(json!({
                "name": "User",
                "description": "A person with an account.",
                "fields": [
                    {"name": "id", "fieldType": "uuid", "required": true,
                     "constraints": {"unique": true}},
                    {"name": "email", "fieldType": "string", "required": true}
                ],
                "relations": []
            })),
        ),
    )
    .await;
    assert_eq!(created.status(), StatusCode::OK);
    let user = body_json(created).await["schema"].clone();
    let user_id = user["id"].as_str().expect("schema id").to_owned();
    let email_id = user["fields"][1]["id"]
        .as_str()
        .expect("field id")
        .to_owned();
    assert!(user_id.starts_with("sch_"));

    let wallet = call(
            app.clone(),
            schema_request(
                "POST",
                &base,
                Some(json!({
                    "name": "Wallet",
                    "fields": [{"name": "balance", "fieldType": "money", "required": true}],
                    "relations": [{"kind": "belongsTo", "targetSchemaId": user_id.clone(), "label": "owner"}]
                })),
            ),
        )
        .await;
    assert_eq!(wallet.status(), StatusCode::OK);
    let wallet = body_json(wallet).await["schema"].clone();
    let wallet_id = wallet["id"].as_str().expect("wallet id").to_owned();

    let listed = body_json(call(app.clone(), schema_request("GET", &base, None)).await).await;
    let schemas = listed["schemas"].as_array().expect("schema array");
    assert_eq!(schemas.len(), 2);
    assert_eq!(schemas[0]["name"], "User");
    assert_eq!(schemas[1]["name"], "Wallet");
    assert_eq!(schemas[1]["relations"][0]["targetSchemaId"], user_id);

    let updated = call(
            app.clone(),
            schema_request(
                "PUT",
                &format!("{base}/{user_id}"),
                Some(json!({
                    "id": user_id.clone(),
                    "name": "User",
                    "fields": [
                        {"id": user["fields"][0]["id"], "name": "id", "fieldType": "uuid", "required": true},
                        {"id": email_id, "name": "email", "fieldType": "string", "required": true},
                        {"name": "createdAt", "fieldType": "datetime", "required": true}
                    ],
                    "relations": []
                })),
            ),
        )
        .await;
    assert_eq!(updated.status(), StatusCode::OK);
    let updated = body_json(updated).await["schema"].clone();
    assert_eq!(updated["id"], user_id.as_str());
    assert_eq!(updated["fields"][0]["id"], user["fields"][0]["id"]);
    assert_eq!(updated["fields"][1]["id"], email_id.as_str());
    assert_eq!(updated["fields"].as_array().unwrap().len(), 3);

    let blocked = call(
        app.clone(),
        schema_request("DELETE", &format!("{base}/{user_id}"), None),
    )
    .await;
    assert_eq!(blocked.status(), StatusCode::CONFLICT);
    let blocked = body_json(blocked).await;
    assert_eq!(blocked["error"], "schema is still referenced");
    assert_eq!(blocked["referrers"][0]["schemaId"], wallet_id.as_str());

    let deleted_wallet = call(
        app.clone(),
        schema_request("DELETE", &format!("{base}/{wallet_id}"), None),
    )
    .await;
    assert_eq!(deleted_wallet.status(), StatusCode::OK);
    assert_eq!(
        body_json(deleted_wallet).await["deleted"],
        wallet_id.as_str()
    );

    let deleted_user = call(
        app.clone(),
        schema_request("DELETE", &format!("{base}/{user_id}"), None),
    )
    .await;
    assert_eq!(deleted_user.status(), StatusCode::OK);

    let empty = body_json(call(app, schema_request("GET", &base, None)).await).await;
    assert_eq!(empty["schemas"].as_array().expect("array").len(), 0);

    let _ = std::fs::remove_dir_all(&dir);
}

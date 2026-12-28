use super::*;

#[tokio::test]
async fn agent_tool_call_route_rejects_bad_access_and_plan_mutations() {
    let dir = std::env::temp_dir().join(format!(
        "fnscope-agent-tool-call-{}-{}",
        std::process::id(),
        stamp()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir must be creatable");
    let (app, scope_id) = schema_project_app(&dir).await;
    let url = format!("/api/scopes/{scope_id}/agent/tools/call");

    let bad_access = call(
        app.clone(),
        schema_request(
            "POST",
            &url,
            Some(json!({ "name": "goal.list", "arguments": {}, "access": "owner" })),
        ),
    )
    .await;
    assert_eq!(bad_access.status(), StatusCode::BAD_REQUEST);
    assert!(body_json(bad_access).await["error"]
        .as_str()
        .expect("error text")
        .contains("unknown access level"));

    let plan_mutation = call(
        app.clone(),
        schema_request(
            "POST",
            &url,
            Some(json!({
                "name": "workspace.write_file",
                "arguments": { "path": "README.md", "content": "x" },
                "mode": "plan"
            })),
        ),
    )
    .await;
    assert_eq!(plan_mutation.status(), StatusCode::FORBIDDEN);
    assert!(body_json(plan_mutation).await["error"]
        .as_str()
        .expect("error text")
        .contains("plan mode is read-only"));
    assert!(!dir.join("demo").join("README.md").exists());

    let plan_read = call(
        app.clone(),
        schema_request(
            "POST",
            &url,
            Some(json!({ "name": "goal.list", "arguments": {}, "mode": "plan" })),
        ),
    )
    .await;
    assert_eq!(plan_read.status(), StatusCode::OK);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn schema_routes_report_status_codes_for_bad_input() {
    let dir = std::env::temp_dir().join(format!(
        "fnscope-schema-status-{}-{}",
        std::process::id(),
        stamp()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir must be creatable");
    let (app, scope_id) = schema_project_app(&dir).await;
    let base = format!("/api/scopes/{scope_id}/schemas");

    let duplicate_body = json!({
        "id": "sch_fixed",
        "name": "User",
        "fields": [{"name": "email", "fieldType": "string"}]
    });
    assert_eq!(
        call(
            app.clone(),
            schema_request("POST", &base, Some(duplicate_body.clone()))
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_eq!(
        call(
            app.clone(),
            schema_request("POST", &base, Some(duplicate_body))
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );

    let missing_update = call(
        app.clone(),
        schema_request(
            "PUT",
            &format!("{base}/sch_absent"),
            Some(json!({"name": "Ghost", "fields": []})),
        ),
    )
    .await;
    assert_eq!(missing_update.status(), StatusCode::NOT_FOUND);

    let invalid = call(
        app.clone(),
        schema_request(
            "POST",
            &base,
            Some(json!({
                "name": "Broken",
                "fields": [
                    {"name": "a", "fieldType": "string"},
                    {"name": " A ", "fieldType": "integer"}
                ]
            })),
        ),
    )
    .await;
    assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);

    let mismatched = call(
        app.clone(),
        schema_request(
            "PUT",
            &format!("{base}/sch_fixed"),
            Some(json!({"id": "sch_other", "name": "User", "fields": []})),
        ),
    )
    .await;
    assert_eq!(mismatched.status(), StatusCode::BAD_REQUEST);

    let unknown_scope = call(
        app.clone(),
        schema_request("GET", "/api/scopes/not-a-scope/schemas", None),
    )
    .await;
    assert_eq!(unknown_scope.status(), StatusCode::NOT_FOUND);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn draft_routes_wrap_records_and_round_trip_crud() {
    let dir =
        std::env::temp_dir().join(format!("fnscope-draft-{}-{}", std::process::id(), stamp()));
    std::fs::create_dir_all(&dir).expect("temp dir must be creatable");
    let (app, scope_id) = schema_project_app(&dir).await;
    let schemas = format!("/api/scopes/{scope_id}/schemas");
    let drafts = format!("/api/scopes/{scope_id}/drafts");

    let user = body_json(
        call(
            app.clone(),
            schema_request(
                "POST",
                &schemas,
                Some(json!({"name": "Order", "fields": []})),
            ),
        )
        .await,
    )
    .await["schema"]
        .clone();
    let schema_id = user["id"].as_str().expect("schema id").to_owned();

    let created = call(
        app.clone(),
        schema_request(
            "POST",
            &drafts,
            Some(json!({
                "kind": "controller",
                "name": "POST /checkout",
                "inputs": [{"name": "amount", "fieldType": "money", "required": true}],
                "steps": [{"title": "Charge the card"}],
                "edges": [{"targetSchemaId": schema_id, "kind": "mutates"}]
            })),
        ),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let created = body_json(created).await;
    let draft = created["draft"].clone();
    let fn_id = draft["id"].as_str().expect("draft id").to_owned();
    let input_id = draft["inputs"][0]["id"]
        .as_str()
        .expect("input id")
        .to_owned();
    assert!(fn_id.starts_with("dfn_"));
    assert_eq!(draft["edges"][0]["fnId"], fn_id.as_str());
    assert!(
        created.get("ok").is_none(),
        "create body is the draft wrapper"
    );

    let listed = body_json(call(app.clone(), schema_request("GET", &drafts, None)).await).await;
    assert_eq!(listed["drafts"].as_array().expect("array").len(), 1);
    assert!(
        listed.get("ok").is_none(),
        "list body is the drafts wrapper"
    );

    let updated = call(
        app.clone(),
        schema_request(
            "PUT",
            &format!("{drafts}/{fn_id}"),
            Some(json!({
                "id": fn_id.clone(),
                "kind": "controller",
                "name": "POST /checkout v2",
                "inputs": [
                    {"id": input_id.clone(), "name": "amount", "fieldType": "money"},
                    {"name": "currency", "fieldType": "string"}
                ],
                "steps": [],
                "edges": [{"targetSchemaId": schema_id, "kind": "reads"}]
            })),
        ),
    )
    .await;
    assert_eq!(updated.status(), StatusCode::OK);
    let updated = body_json(updated).await["draft"].clone();
    assert_eq!(updated["id"], fn_id.as_str());
    assert_eq!(updated["inputs"][0]["id"], input_id.as_str());
    assert_eq!(updated["inputs"].as_array().expect("inputs").len(), 2);
    assert!(updated["steps"].as_array().expect("steps").is_empty());

    let deleted = call(
        app.clone(),
        schema_request("DELETE", &format!("{drafts}/{fn_id}"), None),
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::OK);
    assert_eq!(body_json(deleted).await["deleted"], fn_id.as_str());

    let empty = body_json(call(app, schema_request("GET", &drafts, None)).await).await;
    assert_eq!(empty["drafts"].as_array().expect("array").len(), 0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn draft_routes_report_status_codes_for_bad_input() {
    let dir = std::env::temp_dir().join(format!(
        "fnscope-draft-status-{}-{}",
        std::process::id(),
        stamp()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir must be creatable");
    let (app, scope_id) = schema_project_app(&dir).await;
    let base = format!("/api/scopes/{scope_id}/drafts");

    let fixed = json!({"id": "dfn_fixed", "kind": "service", "name": "Orders"});
    assert_eq!(
        call(
            app.clone(),
            schema_request("POST", &base, Some(fixed.clone()))
        )
        .await
        .status(),
        StatusCode::CREATED
    );
    assert_eq!(
        call(app.clone(), schema_request("POST", &base, Some(fixed)))
            .await
            .status(),
        StatusCode::CONFLICT
    );

    let missing_update = call(
        app.clone(),
        schema_request(
            "PUT",
            &format!("{base}/dfn_absent"),
            Some(json!({"kind": "service", "name": "Ghost"})),
        ),
    )
    .await;
    assert_eq!(missing_update.status(), StatusCode::NOT_FOUND);

    let invalid = call(
        app.clone(),
        schema_request(
            "POST",
            &base,
            Some(json!({"kind": "service", "name": "   "})),
        ),
    )
    .await;
    assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);

    let mismatched = call(
        app.clone(),
        schema_request(
            "PUT",
            &format!("{base}/dfn_fixed"),
            Some(json!({"id": "dfn_other", "kind": "service", "name": "Orders"})),
        ),
    )
    .await;
    assert_eq!(mismatched.status(), StatusCode::BAD_REQUEST);

    let unknown_scope = call(
        app.clone(),
        schema_request("GET", "/api/scopes/not-a-scope/drafts", None),
    )
    .await;
    assert_eq!(unknown_scope.status(), StatusCode::NOT_FOUND);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn draft_routes_accept_peer_draft_edges_and_reject_unknown_targets() {
    let dir = std::env::temp_dir().join(format!(
        "fnscope-draft-peer-{}-{}",
        std::process::id(),
        stamp()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir must be creatable");
    let (app, scope_id) = schema_project_app(&dir).await;
    let base = format!("/api/scopes/{scope_id}/drafts");

    let validate = call(
        app.clone(),
        schema_request(
            "POST",
            &base,
            Some(json!({"id": "dfn_validate", "kind": "function", "name": "validateGuestInput"})),
        ),
    )
    .await;
    assert_eq!(validate.status(), StatusCode::CREATED);

    let caller = call(
        app.clone(),
        schema_request(
            "POST",
            &base,
            Some(json!({
                "id": "dfn_create",
                "kind": "service",
                "name": "createReservation",
                "edges": [{
                    "targetKind": "draft",
                    "targetId": "dfn_validate",
                    "kind": "calls"
                }]
            })),
        ),
    )
    .await;
    assert_eq!(caller.status(), StatusCode::CREATED);
    let draft = body_json(caller).await["draft"].clone();
    assert_eq!(draft["edges"][0]["targetKind"], "draft");
    assert_eq!(draft["edges"][0]["targetId"], "dfn_validate");
    assert_eq!(draft["edges"][0]["targetDraftId"], "dfn_validate");

    let missing = call(
        app.clone(),
        schema_request(
            "POST",
            &base,
            Some(json!({
                "id": "dfn_bad",
                "kind": "service",
                "name": "badCall",
                "edges": [{"targetDraftId": "dfn_missing", "kind": "calls"}]
            })),
        ),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::BAD_REQUEST);

    let _ = std::fs::remove_dir_all(&dir);
}

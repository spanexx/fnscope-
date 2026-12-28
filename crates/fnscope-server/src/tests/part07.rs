use super::*;

#[tokio::test]
async fn ui_ack_rejects_invalid_image_payloads() {
    let dir = std::env::temp_dir().join(format!(
        "fnscope-ack-image-{}-{}",
        std::process::id(),
        stamp()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir must be creatable");
    let (app, scope_id) = schema_project_app(&dir).await;
    let uri = format!("/api/scopes/{scope_id}/assistant/ui-ack/cmd-test");
    let bad_mime = call(
        app.clone(),
        schema_request(
            "POST",
            &uri,
            Some(json!({
                "ok": true,
                "snapshot": {},
                "image": { "mime": "image/gif", "data": "AAAA" }
            })),
        ),
    )
    .await;
    assert_eq!(bad_mime.status(), StatusCode::BAD_REQUEST);
    let empty = call(
        app,
        schema_request(
            "POST",
            &uri,
            Some(json!({
                "ok": true,
                "snapshot": {},
                "image": { "mime": "image/jpeg", "data": "   " }
            })),
        ),
    )
    .await;
    assert_eq!(empty.status(), StatusCode::BAD_REQUEST);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn schema_delete_reports_draft_referrers() {
    let dir = std::env::temp_dir().join(format!(
        "fnscope-draft-referrer-{}-{}",
        std::process::id(),
        stamp()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir must be creatable");
    let (app, scope_id) = schema_project_app(&dir).await;
    let schemas = format!("/api/scopes/{scope_id}/schemas");
    let drafts = format!("/api/scopes/{scope_id}/drafts");

    let target = body_json(
        call(
            app.clone(),
            schema_request("POST", &schemas, Some(json!({"name": "Order"}))),
        )
        .await,
    )
    .await["schema"]
        .clone();
    let schema_id = target["id"].as_str().expect("schema id").to_owned();

    let draft = body_json(
        call(
            app.clone(),
            schema_request(
                "POST",
                &drafts,
                Some(json!({
                    "kind": "controller",
                    "name": "POST /checkout",
                    "edges": [{"targetSchemaId": schema_id.clone(), "kind": "mutates"}]
                })),
            ),
        )
        .await,
    )
    .await["draft"]
        .clone();
    let fn_id = draft["id"].as_str().expect("draft id").to_owned();
    let edge_id = draft["edges"][0]["id"]
        .as_str()
        .expect("edge id")
        .to_owned();

    let blocked = call(
        app.clone(),
        schema_request("DELETE", &format!("{schemas}/{schema_id}"), None),
    )
    .await;
    assert_eq!(blocked.status(), StatusCode::CONFLICT);
    let blocked = body_json(blocked).await;
    assert_eq!(blocked["error"], "schema is still referenced");
    assert_eq!(blocked["referrers"].as_array().expect("array").len(), 0);
    let referrers = blocked["draftReferrers"].as_array().expect("array");
    assert_eq!(referrers.len(), 1);
    assert_eq!(referrers[0]["fnId"], fn_id.as_str());
    assert_eq!(referrers[0]["name"], "POST /checkout");
    assert_eq!(referrers[0]["edgeIds"][0], edge_id.as_str());

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn schema_links_route_returns_merged_touchpoints() {
    let dir = std::env::temp_dir().join(format!(
        "fnscope-schema-links-{}-{}",
        std::process::id(),
        stamp()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir must be creatable");
    let (app, scope_id) = schema_project_app(&dir).await;
    let target = dir.join("demo");
    let store = fnscope_store::Store::open(dir.join("fnscope.db")).expect("store");
    let schema = fnscope_model::SchemaRecord {
        id: "sch_user".to_owned(),
        name: "User".to_owned(),
        description: None,
        fields: vec![
            fnscope_model::SchemaField {
                id: "fld_id".to_owned(),
                name: "id".to_owned(),
                field_type: "uuid".to_owned(),
                required: true,
                constraints: Default::default(),
            },
            fnscope_model::SchemaField {
                id: "fld_email".to_owned(),
                name: "email".to_owned(),
                field_type: "string".to_owned(),
                required: true,
                constraints: Default::default(),
            },
        ],
        relations: Vec::new(),
        origin: "scanned".to_owned(),
        source_file: Some("models.ts".to_owned()),
    };
    store
        .upsert_scanned_schemas(
            &target,
            &[schema],
            &[fnscope_model::FunctionSchemaLink {
                fn_id: "src-api-findUser".to_owned(),
                schema_id: "sch_user".to_owned(),
                kind: "reads".to_owned(),
            }],
        )
        .expect("merge");

    let response = call(
        app,
        schema_request("GET", &format!("/api/scopes/{scope_id}/schema-links"), None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["links"][0]["fnId"], "src-api-findUser");
    assert_eq!(body["links"][0]["schemaId"], "sch_user");
    assert_eq!(body["links"][0]["kind"], "reads");

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn terminal_routes_create_list_input_resize_output_stream_and_delete() {
    let app = terminal_app();
    let created = call(
        app.clone(),
        terminal_request(
            "POST",
            "/api/terminal/sessions",
            Some(json!({ "owner": "user" })),
        ),
    )
    .await;
    assert_eq!(created.status(), StatusCode::OK);
    let view = body_json(created).await;
    let id = view["id"].as_str().expect("session id").to_owned();
    assert!(id.starts_with("term-"), "id: {id}");
    assert_eq!(view["owner"], "user");
    assert_eq!(view["status"], "idle");
    assert!(view["command"].is_null());

    // Wait for the shell prompt before writing, so a slow shell cannot swallow the input.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let output = body_json(
            call(
                app.clone(),
                terminal_request("GET", &format!("/api/terminal/sessions/{id}/output"), None),
            )
            .await,
        )
        .await;
        if !output["text"].as_str().unwrap_or_default().is_empty() {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "shell produced no prompt"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    let list = body_json(
        call(
            app.clone(),
            terminal_request("GET", "/api/terminal/sessions", None),
        )
        .await,
    )
    .await;
    assert!(list["sessions"]
        .as_array()
        .expect("sessions")
        .iter()
        .any(|item| item["id"] == id.as_str()));

    let resized = call(
        app.clone(),
        terminal_request(
            "POST",
            &format!("/api/terminal/sessions/{id}/resize"),
            Some(json!({ "rows": 40, "cols": 100 })),
        ),
    )
    .await;
    assert_eq!(resized.status(), StatusCode::NO_CONTENT);

    let streamed = call(
        app.clone(),
        terminal_request("GET", &format!("/api/terminal/sessions/{id}/stream"), None),
    )
    .await;
    assert_eq!(streamed.status(), StatusCode::OK);
    let mut events = streamed.into_body().into_data_stream();
    let first = next_sse_chunk(&mut events, Duration::from_secs(5)).await;
    assert!(first.contains("event: status"), "first event: {first}");
    assert!(
        first.contains("\"status\":\"idle\""),
        "first event: {first}"
    );

    let written = call(
        app.clone(),
        terminal_request(
            "POST",
            &format!("/api/terminal/sessions/{id}/input"),
            Some(json!({ "input": "echo route-$((1+1))-ok\r" })),
        ),
    )
    .await;
    assert_eq!(written.status(), StatusCode::NO_CONTENT);

    // The typed text keeps `$((1+1))`; only executed output has `route-2-ok`.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    let mut bytes = Vec::new();
    while !String::from_utf8_lossy(&bytes).contains("route-2-ok") {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        assert!(
            !remaining.is_zero(),
            "no output event carried the command output"
        );
        let chunk = next_sse_chunk(&mut events, remaining).await;
        for line in chunk.lines() {
            if let Some(data) = line.strip_prefix("data: ") {
                if let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(data) {
                    bytes.extend_from_slice(&decoded);
                }
            }
        }
    }
    assert!(String::from_utf8_lossy(&bytes).contains("route-2-ok"));

    let output = body_json(
        call(
            app.clone(),
            terminal_request(
                "GET",
                &format!("/api/terminal/sessions/{id}/output?lines=25"),
                None,
            ),
        )
        .await,
    )
    .await;
    assert_eq!(output["sessionId"], id.as_str());
    assert!(
        output["text"]
            .as_str()
            .unwrap_or_default()
            .contains("route-2-ok"),
        "output: {output}"
    );

    let deleted = call(
        app.clone(),
        terminal_request("DELETE", &format!("/api/terminal/sessions/{id}"), None),
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);

    // The broadcast closes after delete, so the SSE body must end on its own.
    let ended = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(item) = events.next().await {
            if item.is_err() {
                break;
            }
        }
    })
    .await;
    assert!(ended.is_ok(), "stream did not close after delete");

    let list = body_json(
        call(
            app.clone(),
            terminal_request("GET", "/api/terminal/sessions", None),
        )
        .await,
    )
    .await;
    assert!(!list["sessions"]
        .as_array()
        .expect("sessions")
        .iter()
        .any(|item| item["id"] == id.as_str()));
}

#[tokio::test]
async fn terminal_unknown_ids_are_not_found() {
    let app = terminal_app();
    for (method, uri, body) in [
        (
            "POST",
            "/api/terminal/sessions/term-missing/input",
            Some(json!({ "input": "x" })),
        ),
        (
            "POST",
            "/api/terminal/sessions/term-missing/resize",
            Some(json!({ "rows": 24, "cols": 80 })),
        ),
        ("GET", "/api/terminal/sessions/term-missing/output", None),
        ("GET", "/api/terminal/sessions/term-missing/stream", None),
        ("DELETE", "/api/terminal/sessions/term-missing", None),
    ] {
        let response = call(app.clone(), terminal_request(method, uri, body)).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{method} {uri}");
    }
}

#[tokio::test]
async fn terminal_session_cap_is_enforced() {
    let app = terminal_app();
    let mut ids = Vec::new();
    for index in 0..terminal::MAX_SESSIONS {
        let response = call(
            app.clone(),
            terminal_request(
                "POST",
                "/api/terminal/sessions",
                Some(json!({ "owner": "agent", "command": "true" })),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK, "create {index}");
        let body = body_json(response).await;
        ids.push(body["id"].as_str().expect("session id").to_owned());
    }

    let extra = call(
        app.clone(),
        terminal_request(
            "POST",
            "/api/terminal/sessions",
            Some(json!({ "owner": "agent", "command": "true" })),
        ),
    )
    .await;
    assert_eq!(extra.status(), StatusCode::BAD_REQUEST);
    let body = body_json(extra).await;
    assert!(
        body["error"]
            .as_str()
            .unwrap_or_default()
            .contains("too many terminal sessions"),
        "body: {body}"
    );

    for id in ids {
        let deleted = call(
            app.clone(),
            terminal_request("DELETE", &format!("/api/terminal/sessions/{id}"), None),
        )
        .await;
        assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
    }
}

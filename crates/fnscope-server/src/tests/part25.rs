use super::*;

fn mutation_project_app(root: &Path, db: &Path) -> (Arc<AppState>, Router, String) {
    let canonical = fnscope_store::canonical_root(root).expect("canonical root");
    let scope_id = workspace::scope_id_for_root(&canonical);
    let config = workspace::WorkspaceConfig {
        scopes: vec![workspace::ScopeConfig {
            id: scope_id.clone(),
            label: "Demo".to_owned(),
            note: String::new(),
            scan_root: root.to_path_buf(),
            display_root: "demo".to_owned(),
            manifest_path: PathBuf::new(),
            project_root: Some(canonical),
            default_function_id: None,
            invoke_mode: Some(InvokeMode::Simulate),
        }],
        default_scope: scope_id.clone(),
        bind: "127.0.0.1:0".parse().expect("valid socket address"),
        invoke_mode: InvokeMode::Simulate,
        watch: false,
        db_path: Some(db.to_path_buf()),
    };
    let state = Arc::new(AppState::new(config));
    let router = build_router(Arc::clone(&state));
    (state, router, scope_id)
}

fn json_request(method: &str, uri: String, body: serde_json::Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .expect("valid file mutation request")
}

async fn delete_request(app: Router, uri: String) -> Response {
    call(
        app,
        Request::builder()
            .method("DELETE")
            .uri(uri)
            .body(Body::empty())
            .expect("delete request"),
    )
    .await
}

#[tokio::test]
async fn file_routes_create_rename_delete_refresh_inventory_graph_and_guard_escapes() {
    let dir = std::env::temp_dir().join(format!(
        "fnscope-file-manage-{}-{}",
        std::process::id(),
        stamp()
    ));
    let project = dir.join("project");
    std::fs::create_dir_all(project.join("src")).expect("project src");
    std::fs::write(project.join("src/app.ts"), "export const a = 1;\n").expect("source");
    let outside = dir.join("outside");
    std::fs::create_dir_all(&outside).expect("outside");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, project.join("src/escape")).expect("symlink dir");

    let (state, app, scope_id) = mutation_project_app(&project, &dir.join("fnscope.db"));
    let mut events = state.rescan.subscribe(&scope_id);
    let base = format!("/api/scopes/{scope_id}");

    let create_uri = format!("{base}/files");
    let created = json_request(
        "POST",
        create_uri.clone(),
        json!({
            "path": "src/new.ts",
            "content": "export function created() {\n  return 1;\n}\n",
        }),
    );
    let response = call(app.clone(), created).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["ok"], true);
    assert_eq!(body["path"], "src/new.ts");
    assert!(body["hash"].as_str().is_some_and(|value| !value.is_empty()));
    assert_eq!(
        std::fs::read_to_string(project.join("src/new.ts")).expect("created file"),
        "export function created() {\n  return 1;\n}\n"
    );
    let event = tokio::time::timeout(Duration::from_secs(3), events.recv())
        .await
        .expect("create graph event")
        .expect("event");
    assert_eq!(event.source, "editor");
    assert!(event.changed_paths.iter().any(|path| path == "src/new.ts"));
    let (_, listed) = get_json(app.clone(), &format!("{base}/files")).await;
    assert!(listed["files"]
        .as_array()
        .expect("files")
        .iter()
        .any(|entry| entry["path"] == "src/new.ts"));

    let overwrite = json_request(
        "POST",
        create_uri.clone(),
        json!({ "path": "src/new.ts", "content": "nope" }),
    );
    assert_eq!(
        call(app.clone(), overwrite).await.status(),
        StatusCode::CONFLICT
    );
    assert!(std::fs::read_to_string(project.join("src/new.ts"))
        .expect("created file")
        .contains("created"));

    let nested = json_request(
        "POST",
        create_uri.clone(),
        json!({ "path": "src/nested/deep.ts", "content": "export const deep = 1;\n" }),
    );
    assert_eq!(call(app.clone(), nested).await.status(), StatusCode::OK);
    assert!(project.join("src/empty-folder").is_dir() == false);
    let folder_uri = format!("{base}/folders");
    let folder = json_request(
        "POST",
        folder_uri.clone(),
        json!({ "path": "src/empty-folder" }),
    );
    assert_eq!(call(app.clone(), folder).await.status(), StatusCode::OK);
    assert!(project.join("src/empty-folder").is_dir());
    let duplicate_folder = json_request(
        "POST",
        folder_uri.clone(),
        json!({ "path": "src/empty-folder" }),
    );
    assert_eq!(
        call(app.clone(), duplicate_folder).await.status(),
        StatusCode::CONFLICT
    );
    let escaped_folder = json_request("POST", folder_uri, json!({ "path": "../outside-dir" }));
    assert_eq!(
        call(app.clone(), escaped_folder).await.status(),
        StatusCode::BAD_REQUEST
    );
    let (_, listed_with_folder) = get_json(app.clone(), &format!("{base}/files")).await;
    assert!(listed_with_folder["directories"]
        .as_array()
        .expect("directories")
        .iter()
        .any(|entry| entry == "src/empty-folder"));
    let _ = tokio::time::timeout(Duration::from_secs(3), events.recv()).await;

    for bad_path in ["../outside/new.ts", "/tmp/escape.ts", "src/escape/new.ts"] {
        #[cfg(not(unix))]
        if bad_path == "src/escape/new.ts" {
            continue;
        }
        let request = json_request(
            "POST",
            create_uri.clone(),
            json!({ "path": bad_path, "content": "x" }),
        );
        let response = call(app.clone(), request).await;
        assert_eq!(
            response.status(),
            StatusCode::BAD_REQUEST,
            "path {bad_path}"
        );
    }
    assert!(!outside.join("new.ts").exists());
    let binary = json_request(
        "POST",
        create_uri.clone(),
        json!({ "path": "src/bad.png", "content": "x" }),
    );
    assert_eq!(
        call(app.clone(), binary).await.status(),
        StatusCode::UNSUPPORTED_MEDIA_TYPE
    );
    let nul = json_request(
        "POST",
        create_uri.clone(),
        json!({ "path": "src/nul.ts", "content": "a\0b" }),
    );
    assert_eq!(
        call(app.clone(), nul).await.status(),
        StatusCode::UNSUPPORTED_MEDIA_TYPE
    );
    assert!(!project.join("src/nul.ts").exists());

    let file_uri = format!("{base}/file");
    let renamed = json_request(
        "PATCH",
        file_uri.clone(),
        json!({ "path": "src/new.ts", "newPath": "src/moved.ts" }),
    );
    let response = call(app.clone(), renamed).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["ok"], true);
    assert_eq!(body["path"], "src/moved.ts");
    assert_eq!(body["previousPath"], "src/new.ts");
    assert!(!project.join("src/new.ts").exists());
    assert!(project.join("src/moved.ts").is_file());
    let event = tokio::time::timeout(Duration::from_secs(3), events.recv())
        .await
        .expect("rename graph event")
        .expect("event");
    assert_eq!(event.source, "editor");
    assert!(event
        .changed_paths
        .iter()
        .any(|path| path == "src/moved.ts"));

    let conflict = json_request(
        "PATCH",
        file_uri.clone(),
        json!({ "path": "src/moved.ts", "newPath": "src/app.ts" }),
    );
    assert_eq!(
        call(app.clone(), conflict).await.status(),
        StatusCode::CONFLICT
    );
    assert!(project.join("src/app.ts").is_file());
    assert!(project.join("src/moved.ts").is_file());

    let missing = json_request(
        "PATCH",
        file_uri.clone(),
        json!({ "path": "src/missing.ts", "newPath": "src/other.ts" }),
    );
    assert_eq!(
        call(app.clone(), missing).await.status(),
        StatusCode::NOT_FOUND
    );
    let same = json_request(
        "PATCH",
        file_uri.clone(),
        json!({ "path": "src/moved.ts", "newPath": "src/moved.ts" }),
    );
    assert_eq!(
        call(app.clone(), same).await.status(),
        StatusCode::BAD_REQUEST
    );
    let traversal = json_request(
        "PATCH",
        file_uri.clone(),
        json!({ "path": "src/moved.ts", "newPath": "../outside/moved.ts" }),
    );
    assert_eq!(
        call(app.clone(), traversal).await.status(),
        StatusCode::BAD_REQUEST
    );

    let delete_uri = format!("{file_uri}?path={}", encode_query("src/moved.ts"));
    let response = delete_request(app.clone(), delete_uri).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["path"], "src/moved.ts");
    assert!(!project.join("src/moved.ts").exists());
    let event = tokio::time::timeout(Duration::from_secs(3), events.recv())
        .await
        .expect("delete graph event")
        .expect("event");
    assert_eq!(event.source, "editor");
    assert!(event
        .changed_paths
        .iter()
        .any(|path| path == "src/moved.ts"));

    let missing_delete = format!("{file_uri}?path={}", encode_query("src/moved.ts"));
    assert_eq!(
        delete_request(app.clone(), missing_delete).await.status(),
        StatusCode::NOT_FOUND
    );
    let dir_delete = format!("{file_uri}?path={}", encode_query("src"));
    assert_eq!(
        delete_request(app.clone(), dir_delete).await.status(),
        StatusCode::BAD_REQUEST
    );
    let escape_delete = format!("{file_uri}?path={}", encode_query("../outside/x.ts"));
    assert_eq!(
        delete_request(app.clone(), escape_delete).await.status(),
        StatusCode::BAD_REQUEST
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// Polls one session's stripped tail until it contains the expected marker.
async fn wait_for_terminal_output(app: Router, id: &str, expected: &str) -> String {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let body = body_json(
            call(
                app.clone(),
                terminal_request("GET", &format!("/api/terminal/sessions/{id}/output"), None),
            )
            .await,
        )
        .await;
        let output = body["text"].as_str().unwrap_or_default().replace('\\', "/");
        if output.contains(expected) {
            return output;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "expected {expected} in output: {output:?}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

#[tokio::test]
async fn terminal_scope_cwd_starts_a_session_in_the_canonical_scope_root() {
    let dir = std::env::temp_dir().join(format!(
        "fnscope-terminal-scope-cwd-{}-{}",
        std::process::id(),
        stamp()
    ));
    let other = std::env::temp_dir().join(format!(
        "fnscope-terminal-scope-other-{}-{}",
        std::process::id(),
        stamp()
    ));
    std::fs::create_dir_all(&dir).expect("temp scope dir");
    std::fs::create_dir_all(&other).expect("temp override dir");
    let config = workspace::WorkspaceConfig {
        scopes: vec![workspace::ScopeConfig::new(
            "demo",
            &dir,
            dir.join("fn-graph.json"),
        )],
        default_scope: "demo".to_owned(),
        bind: "127.0.0.1:0".parse().expect("valid socket address"),
        invoke_mode: InvokeMode::Simulate,
        watch: false,
        db_path: None,
    };
    let app = build_router(Arc::new(AppState::new(config)));
    let expected = fnscope_store::canonical_root(&dir).expect("canonical scope root");

    let resolved = call(
        app.clone(),
        terminal_request("GET", "/api/terminal/scope-cwd?scopeId=demo", None),
    )
    .await;
    assert_eq!(resolved.status(), StatusCode::OK);
    assert_eq!(body_json(resolved).await["cwd"], expected.as_str());

    for uri in [
        "/api/terminal/scope-cwd",
        "/api/terminal/scope-cwd?scopeId=missing",
    ] {
        let rejected = call(app.clone(), terminal_request("GET", uri, None)).await;
        assert_eq!(rejected.status(), StatusCode::BAD_REQUEST, "{uri}");
    }

    let command = if cfg!(windows) {
        "(Get-Location).Path"
    } else {
        "pwd"
    };
    let created = call(
        app.clone(),
        terminal_request(
            "POST",
            "/api/terminal/sessions",
            Some(json!({
                "owner": "agent",
                "command": command,
                "scopeId": "demo",
                "rows": 24,
                "cols": 200,
            })),
        ),
    )
    .await;
    assert_eq!(created.status(), StatusCode::OK);
    let view = body_json(created).await;
    assert_eq!(view["scopeId"], "demo");
    let id = view["id"].as_str().expect("session id").to_owned();
    let _ = wait_for_terminal_output(app.clone(), &id, &expected).await;
    let _ = call(
        app.clone(),
        terminal_request("DELETE", &format!("/api/terminal/sessions/{id}"), None),
    )
    .await;

    // An explicit cwd still wins over the active scope root.
    let expected_other = fnscope_store::canonical_root(&other).expect("canonical override root");
    let overridden = call(
        app.clone(),
        terminal_request(
            "POST",
            "/api/terminal/sessions",
            Some(json!({
                "owner": "agent",
                "command": command,
                "cwd": other.to_string_lossy(),
                "scopeId": "demo",
                "rows": 24,
                "cols": 200,
            })),
        ),
    )
    .await;
    assert_eq!(overridden.status(), StatusCode::OK);
    let override_view = body_json(overridden).await;
    let override_id = override_view["id"]
        .as_str()
        .expect("override session id")
        .to_owned();
    let _ = wait_for_terminal_output(app.clone(), &override_id, &expected_other).await;
    let _ = call(
        app,
        terminal_request(
            "DELETE",
            &format!("/api/terminal/sessions/{override_id}"),
            None,
        ),
    )
    .await;

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&other);
}

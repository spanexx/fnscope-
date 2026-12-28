use super::*;

fn temp_project(label: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "fnscope-{label}-{}-{}",
        std::process::id(),
        stamp()
    ));
    std::fs::create_dir_all(root.join("src")).expect("temp project");
    root
}

fn file_project_app(root: &Path, db: &Path) -> (Arc<AppState>, Router, String) {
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

#[tokio::test]
async fn file_routes_list_non_function_files_and_reject_escapes_binaries_and_large_files() {
    let dir = temp_project("file-routes");
    let project = dir.join("project");
    std::fs::create_dir_all(project.join("src")).expect("project src");
    std::fs::create_dir_all(project.join("node_modules/pkg")).expect("ignored dir");
    std::fs::create_dir_all(project.join("dist")).expect("ignored dist");
    std::fs::write(
        project.join("src/app.ts"),
        "export function greet() {\n  return 'hi';\n}\n",
    )
    .expect("function file");
    std::fs::write(project.join("README.md"), "# Demo\n").expect("readme");
    std::fs::write(project.join("package.json"), "{\"name\":\"demo\"}\n").expect("package");
    std::fs::write(project.join(".env.example"), "DEBUG=1\n").expect("env example");
    std::fs::write(project.join("node_modules/pkg/index.js"), "ignored()\n").expect("ignored");
    std::fs::write(project.join("dist/out.js"), "ignored()\n").expect("ignored dist");
    std::fs::write(project.join("src/binary.bin"), [0u8, 159, 146, 150]).expect("binary");
    std::fs::write(project.join("src/latin1.txt"), [0xffu8, 0xfe, 0x41]).expect("non utf8");
    let huge = vec![b'a'; 2 * 1024 * 1024 + 1];
    std::fs::write(project.join("src/huge.txt"), &huge).expect("huge");
    let outside_dir = dir.join("outside");
    std::fs::create_dir_all(&outside_dir).expect("outside");
    std::fs::write(outside_dir.join("secret.txt"), "top secret\n").expect("secret");

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(outside_dir.join("secret.txt"), project.join("src/link.txt"))
            .expect("symlink");
    }

    let (_state, app, scope_id) = file_project_app(&project, &dir.join("fnscope.db"));

    let list_uri = format!(
        "/api/scopes/{scope_id}/files?root={}",
        encode_query(&outside_dir.to_string_lossy())
    );
    let (status, listed) = get_json(app.clone(), &list_uri).await;
    assert_eq!(status, StatusCode::OK, "list body: {listed}");
    assert_eq!(listed["ok"], true);
    assert_eq!(listed["truncated"], false);
    let paths: Vec<&str> = listed["files"]
        .as_array()
        .expect("files array")
        .iter()
        .filter_map(|entry| entry["path"].as_str())
        .collect();
    for expected in ["src/app.ts", "README.md", "package.json", ".env.example"] {
        assert!(paths.contains(&expected), "missing {expected}: {paths:?}");
    }
    assert!(!paths.contains(&"node_modules/pkg/index.js"));
    assert!(!paths.contains(&"dist/out.js"));
    assert!(!paths.contains(&"src/binary.bin"));
    assert!(
        !paths.contains(&"src/link.txt"),
        "symlinks are not followed"
    );
    assert!(!paths.iter().any(|path| path.contains("secret.txt")));
    let app_ts = listed["files"]
        .as_array()
        .expect("files array")
        .iter()
        .find(|entry| entry["path"] == "src/app.ts")
        .expect("app entry");
    assert_eq!(app_ts["language"], "TypeScript");
    assert!(app_ts["size"].as_u64().is_some_and(|size| size > 0));
    assert!(app_ts["mtimeMs"].as_u64().is_some());

    let content_uri = format!("/api/scopes/{scope_id}/file/content?path=src/app.ts");
    let (status, content) = get_json(app.clone(), &content_uri).await;
    assert_eq!(status, StatusCode::OK, "content body: {content}");
    assert!(content["content"]
        .as_str()
        .unwrap_or_default()
        .starts_with("export function greet()"));
    assert!(!content["content"]
        .as_str()
        .unwrap_or_default()
        .contains("1  export"));
    assert!(content["hash"]
        .as_str()
        .is_some_and(|hash| !hash.is_empty()));
    assert_eq!(content["readOnly"], false);

    for bad_path in ["../outside/secret.txt", "src/../README.md"] {
        let (status, _) = get_json(
            app.clone(),
            &format!(
                "/api/scopes/{scope_id}/file/content?path={}",
                encode_query(bad_path)
            ),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "path {bad_path}");
    }
    let absolute = outside_dir.join("secret.txt");
    let (status, _) = get_json(
        app.clone(),
        &format!(
            "/api/scopes/{scope_id}/file/content?path={}",
            encode_query(&absolute.to_string_lossy())
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "absolute path");

    let (status, outside_ignored) = get_json(
        app.clone(),
        &format!(
            "/api/scopes/{scope_id}/file/content?path=secret.txt&root={}",
            encode_query(&outside_dir.to_string_lossy())
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(!outside_ignored.to_string().contains("top secret"));

    let (status, peek) = get_json(
        app.clone(),
        &format!(
            "/api/scopes/{scope_id}/file?path=secret.txt&root={}",
            encode_query(&outside_dir.to_string_lossy())
        ),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "peek must ignore unregistered roots: {peek}"
    );

    #[cfg(unix)]
    {
        let (status, _) = get_json(
            app.clone(),
            &format!("/api/scopes/{scope_id}/file/content?path=src/link.txt"),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "symlink escape");
    }

    for (path, expected) in [
        ("src/binary.bin", StatusCode::UNSUPPORTED_MEDIA_TYPE),
        ("src/latin1.txt", StatusCode::UNSUPPORTED_MEDIA_TYPE),
        ("src/huge.txt", StatusCode::PAYLOAD_TOO_LARGE),
    ] {
        let (status, body) = get_json(
            app.clone(),
            &format!(
                "/api/scopes/{scope_id}/file/content?path={}",
                encode_query(path)
            ),
        )
        .await;
        assert_eq!(status, expected, "{path}: {body}");
    }

    let manifest_only = workspace::workspace_router(workspace::WorkspaceConfig::single(
        dir.join("missing-manifest.json"),
        "127.0.0.1:0".parse().expect("valid socket address"),
        InvokeMode::Simulate,
    ));
    let (status, body) = get_json(manifest_only, "/api/scopes/default/files").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"], "scope has no workspace root");

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn file_route_save_checks_base_hash_writes_atomically_and_publishes_graph_changed() {
    let dir = temp_project("file-save");
    let project = dir.join("project");
    std::fs::create_dir_all(project.join("src")).expect("project src");
    let original = "export function greet() {\n  return 'hi';\n}\n";
    std::fs::write(project.join("src/app.ts"), original).expect("source");

    let (state, app, scope_id) = file_project_app(&project, &dir.join("fnscope.db"));
    let mut events = state.rescan.subscribe(&scope_id);

    let (status, loaded) = get_json(
        app.clone(),
        &format!("/api/scopes/{scope_id}/file/content?path=src/app.ts"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let base_hash = loaded["hash"].as_str().expect("hash").to_owned();
    let updated = "export function greet() {\n  return 'hello';\n}\n";

    let request = Request::builder()
        .method("PUT")
        .uri(format!("/api/scopes/{scope_id}/file"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({
                "path": "src/app.ts",
                "content": updated,
                "baseHash": base_hash,
            })
            .to_string(),
        ))
        .expect("valid save request");
    let response = call(app.clone(), request).await;
    assert_eq!(response.status(), StatusCode::OK);
    let saved = body_json(response).await;
    assert_eq!(saved["ok"], true);
    assert_eq!(saved["path"], "src/app.ts");
    assert_eq!(
        std::fs::read_to_string(project.join("src/app.ts")).expect("disk"),
        updated
    );
    assert_ne!(saved["hash"].as_str(), Some(base_hash.as_str()));

    let event = tokio::time::timeout(Duration::from_secs(3), events.recv())
        .await
        .expect("GraphChanged within timeout")
        .expect("GraphChanged event");
    assert_eq!(event.source, "editor");
    assert!(event.changed_paths.iter().any(|path| path == "src/app.ts"));
    assert_eq!(event.added_fn_ids.len() + event.modified_fn_ids.len(), 1);

    let entry_names: Vec<String> = std::fs::read_dir(project.join("src"))
        .expect("src readable")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .collect();
    assert!(
        !entry_names
            .iter()
            .any(|name| name.starts_with(".fnscope-tmp-")),
        "atomic temp files must be cleaned up: {entry_names:?}"
    );

    std::fs::write(project.join("README.md"), "# before\n").expect("readme");
    let (status, readme) = get_json(
        app.clone(),
        &format!("/api/scopes/{scope_id}/file/content?path=README.md"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{readme}");
    let readme_hash = readme["hash"].as_str().expect("readme hash").to_owned();
    let readme_save = Request::builder()
        .method("PUT")
        .uri(format!("/api/scopes/{scope_id}/file"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({
                "path": "README.md",
                "content": "# after\n",
                "baseHash": readme_hash,
            })
            .to_string(),
        ))
        .expect("valid readme save request");
    let response = call(app.clone(), readme_save).await;
    assert_eq!(response.status(), StatusCode::OK);
    let event = tokio::time::timeout(Duration::from_secs(3), events.recv())
        .await
        .expect("file-only GraphChanged within timeout")
        .expect("file-only GraphChanged event");
    assert_eq!(event.source, "editor");
    assert_eq!(event.changed_paths, vec!["README.md".to_owned()]);
    assert!(event.added_fn_ids.is_empty() && event.modified_fn_ids.is_empty());

    let stale_base = saved["hash"].as_str().expect("saved hash").to_owned();
    let external = "export function greet() {\n  return 'external';\n}\n";
    std::fs::write(project.join("src/app.ts"), external).expect("external edit");
    let stale_request = Request::builder()
        .method("PUT")
        .uri(format!("/api/scopes/{scope_id}/file"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({
                "path": "src/app.ts",
                "content": "overwrite attempt",
                "baseHash": stale_base,
            })
            .to_string(),
        ))
        .expect("valid stale save request");
    let response = call(app.clone(), stale_request).await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let conflict = body_json(response).await;
    assert_eq!(conflict["error"], "file changed on disk");
    assert!(conflict["currentHash"]
        .as_str()
        .is_some_and(|hash| !hash.is_empty()));
    assert!(conflict["currentMtimeMs"].as_u64().is_some());
    assert_eq!(
        std::fs::read_to_string(project.join("src/app.ts")).expect("disk"),
        external
    );

    let oversized = "a".repeat(2 * 1024 * 1024 + 1);
    let big_request = Request::builder()
        .method("PUT")
        .uri(format!("/api/scopes/{scope_id}/file"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({
                "path": "src/app.ts",
                "content": oversized,
                "baseHash": stale_base,
            })
            .to_string(),
        ))
        .expect("valid oversized save request");
    let response = call(app.clone(), big_request).await;
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(
        std::fs::read_to_string(project.join("src/app.ts")).expect("disk"),
        external
    );

    let _ = std::fs::remove_dir_all(&dir);
}

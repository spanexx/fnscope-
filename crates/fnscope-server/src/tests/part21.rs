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

fn save_request(scope_id: &str, path: &str, content: &str, base_hash: &str) -> Request<Body> {
    Request::builder()
        .method("PUT")
        .uri(format!("/api/scopes/{scope_id}/file"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({
                "path": path,
                "content": content,
                "baseHash": base_hash,
            })
            .to_string(),
        ))
        .expect("valid save request")
}

#[tokio::test]
async fn file_route_concurrent_saves_serialize_compare_and_swap() {
    let dir = temp_project("file-cas");
    let project = dir.join("project");
    std::fs::create_dir_all(project.join("src")).expect("project src");
    std::fs::write(project.join("src/app.ts"), "export const a = 1;\n").expect("source");
    let (_state, app, scope_id) = file_project_app(&project, &dir.join("fnscope.db"));
    let (_, loaded) = get_json(
        app.clone(),
        &format!("/api/scopes/{scope_id}/file/content?path=src/app.ts"),
    )
    .await;
    let base_hash = loaded["hash"].as_str().expect("hash").to_owned();
    let first = save_request(&scope_id, "src/app.ts", "export const a = 2;\n", &base_hash);
    let second = save_request(&scope_id, "src/app.ts", "export const a = 3;\n", &base_hash);
    let (left, right) = tokio::join!(call(app.clone(), first), call(app.clone(), second));
    let statuses = [left.status(), right.status()];
    assert!(
        statuses.contains(&StatusCode::OK) && statuses.contains(&StatusCode::CONFLICT),
        "exactly one concurrent save wins: {statuses:?}"
    );
    let disk = std::fs::read_to_string(project.join("src/app.ts")).expect("disk");
    if left.status() == StatusCode::OK {
        assert_eq!(disk, "export const a = 2;\n");
    } else {
        assert_eq!(disk, "export const a = 3;\n");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn source_control_route_lists_artifacts_and_reviews_them() {
    let dir = temp_project("source-control-route");
    let project = dir.join("project");
    std::fs::create_dir_all(project.join("src")).expect("project src");
    let (state, app, scope_id) = file_project_app(&project, &dir.join("fnscope.db"));
    state
        .rescan
        .rescan(&scope_id, "manual")
        .expect("register project");
    let store = state.registry.store().expect("store");
    store
        .create_goal(
            &project,
            "Ship orders",
            "Let customers order",
            Vec::new(),
            "",
        )
        .expect("create goal");

    let (status, body) = get_json(
        app.clone(),
        &format!("/api/scopes/{scope_id}/source-control?limit=50"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let artifacts = body["artifacts"].as_array().expect("artifacts array");
    assert!(artifacts
        .iter()
        .any(|row| row["kind"] == "goal" && row["changeKind"] == "added"));
    assert!(body["counts"]["changedBlueprints"].as_u64().unwrap_or(0) >= 1);
    assert!(body["events"].is_array() && body["changes"].is_array());

    let review = Request::builder()
        .method("POST")
        .uri(format!("/api/scopes/{scope_id}/source-control/review"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json!({ "all": true }).to_string()))
        .expect("review request");
    let response = call(app.clone(), review).await;
    assert_eq!(response.status(), StatusCode::OK);
    let reviewed: Value = body_json(response).await;
    assert!(reviewed["reviewed"].as_u64().unwrap_or(0) >= 1);

    let (_, after) = get_json(
        app.clone(),
        &format!("/api/scopes/{scope_id}/source-control?limit=50"),
    )
    .await;
    assert!(after["artifacts"]
        .as_array()
        .expect("artifacts after review")
        .iter()
        .all(|row| row.get("reviewedAt").is_some()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn file_route_line_shift_save_publishes_exactly_one_event() {
    let dir = temp_project("file-line-shift");
    let project = dir.join("project");
    std::fs::create_dir_all(project.join("src")).expect("project src");
    let original = "export function greet() { return 'hi'; }\n";
    std::fs::write(project.join("src/app.ts"), original).expect("source");
    let (state, app, scope_id) = file_project_app(&project, &dir.join("fnscope.db"));
    let mut events = state.rescan.subscribe(&scope_id);
    let (_, loaded) = get_json(
        app.clone(),
        &format!("/api/scopes/{scope_id}/file/content?path=src/app.ts"),
    )
    .await;
    let base_hash = loaded["hash"].as_str().expect("hash").to_owned();
    let first = save_request(&scope_id, "src/app.ts", original, &base_hash);
    assert_eq!(call(app.clone(), first).await.status(), StatusCode::OK);
    let _ = tokio::time::timeout(Duration::from_secs(3), events.recv())
        .await
        .expect("initial graph event");
    let shifted = format!("\n{original}");
    let request = save_request(&scope_id, "src/app.ts", &shifted, &base_hash);
    assert_eq!(call(app.clone(), request).await.status(), StatusCode::OK);
    let event = tokio::time::timeout(Duration::from_secs(3), events.recv())
        .await
        .expect("shifted graph event")
        .expect("event");
    assert_eq!(event.source, "editor");
    assert!(event.changed_paths.iter().any(|path| path == "src/app.ts"));
    assert!(
        events.try_recv().is_err(),
        "line shift must publish exactly one GraphChanged"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn file_routes_reject_nul_content_trailing_slashes_binary_extensions_and_escape_heavy_bodies()
{
    let dir = temp_project("file-edges");
    let project = dir.join("project");
    std::fs::create_dir_all(project.join("src")).expect("project src");
    std::fs::write(project.join("src/app.ts"), "export const a = 1;\n").expect("source");
    std::fs::write(project.join("src/ascii.png"), "not really a png\n").expect("png");
    let huge = "a".repeat(3 * 1024 * 1024);
    std::fs::write(project.join("src/huge.ts"), &huge).expect("huge");
    let (_state, app, scope_id) = file_project_app(&project, &dir.join("fnscope.db"));

    let (status, _) = get_json(
        app.clone(),
        &format!("/api/scopes/{scope_id}/file/content?path=src%2Fapp.ts%2F"),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = get_json(
        app.clone(),
        &format!("/api/scopes/{scope_id}/file/content?path=src%2Fascii.png"),
    )
    .await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);

    let (_, loaded) = get_json(
        app.clone(),
        &format!("/api/scopes/{scope_id}/file/content?path=src/app.ts"),
    )
    .await;
    let base_hash = loaded["hash"].as_str().expect("hash").to_owned();
    let nul_request = save_request(&scope_id, "src/app.ts", "a\0b", &base_hash);
    assert_eq!(
        call(app.clone(), nul_request).await.status(),
        StatusCode::UNSUPPORTED_MEDIA_TYPE
    );

    let huge_request = save_request(&scope_id, "src/huge.ts", "small", &base_hash);
    let response = call(app.clone(), huge_request).await;
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);

    let escaped = "\"".repeat(2 * 1024 * 1024);
    let heavy = save_request(&scope_id, "src/app.ts", &escaped, "fnv1a:stale");
    let response = call(app.clone(), heavy).await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let body = body_json(response).await;
    assert_eq!(body["error"], "file changed on disk");

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn source_control_lists_pending_goal_proposal_until_approved() {
    let dir = temp_project("source-control-goal-proposal");
    let project = dir.join("project");
    std::fs::create_dir_all(project.join("src")).expect("project src");
    let (state, app, scope_id) = file_project_app(&project, &dir.join("fnscope.db"));
    state
        .rescan
        .rescan(&scope_id, "manual")
        .expect("register project");
    let store = state.registry.store().expect("store");
    let goal = store
        .create_goal(
            &project,
            "Ship orders",
            "Let customers order",
            Vec::new(),
            "",
        )
        .expect("create goal");
    let proposal = store
        .propose_goal_edit(
            &project,
            &goal.id,
            None,
            Some("Let customers order and pay"),
            None,
            "reformat",
        )
        .expect("propose")
        .expect("revision");

    let (status, body) = get_json(
        app.clone(),
        &format!("/api/scopes/{scope_id}/source-control?limit=50"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let pending = body["artifacts"]
        .as_array()
        .expect("artifacts")
        .iter()
        .find(|row| row["kind"] == "goal" && row["pendingApproval"] == true)
        .expect("pending goal proposal artifact");
    assert_eq!(pending["changeKind"], "modified");
    assert!(pending["title"].as_str().unwrap_or("").starts_with("Goal"));
    assert!(pending["diffText"]
        .as_str()
        .unwrap_or("")
        .contains("order and pay"));
    assert!(pending["reviewedAt"].is_null());
    assert!(body["counts"]["pending"].as_u64().unwrap_or(0) >= 1);

    let approve = Request::builder()
        .method("POST")
        .uri(format!(
            "/api/scopes/{scope_id}/goals/{}/revisions/{}/approve",
            goal.id, proposal.revision
        ))
        .body(Body::empty())
        .expect("approve request");
    assert_eq!(call(app.clone(), approve).await.status(), StatusCode::OK);
    let (status, after) = get_json(
        app.clone(),
        &format!("/api/scopes/{scope_id}/source-control?limit=50"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let artifacts = after["artifacts"].as_array().expect("artifacts after");
    assert!(!artifacts.iter().any(|row| row["pendingApproval"] == true));
    assert!(artifacts.iter().any(|row| {
        row["kind"] == "goal"
            && row["changeKind"] == "modified"
            && row["pendingApproval"] == false
            && row["source"] == "agent"
    }));
    let _ = std::fs::remove_dir_all(&dir);
}

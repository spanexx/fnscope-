use super::*;

#[tokio::test]
async fn index_route_serves_embedded_shell() {
    let app = router(config(PathBuf::from("absent.json"), InvokeMode::Simulate));
    let response = call(
        app,
        Request::builder()
            .uri("/")
            .body(Body::empty())
            .expect("valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .expect("content type present")
        .to_str()
        .expect("ascii content type");
    assert!(
        content_type.starts_with("text/html"),
        "unexpected content type: {content_type}"
    );
    let body = body_text(response).await;
    for needle in ["<div id=\"root\">", "/theme.js", "/app.js", "/app.css"] {
        assert!(body.contains(needle), "index must contain {needle}");
    }
}

#[tokio::test]
async fn asset_routes_serve_embedded_constants() {
    for (uri, expected, expected_type) in [
        ("/theme.js", THEME_JS, "text/javascript"),
        ("/app.js", APP_JS, "text/javascript"),
        ("/app.css", APP_CSS, "text/css"),
    ] {
        let app = router(config(PathBuf::from("absent.json"), InvokeMode::Simulate));
        let response = call(
            app,
            Request::builder()
                .uri(uri)
                .body(Body::empty())
                .expect("valid request"),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK, "route {uri}");
        let content_type = response
            .headers()
            .get(header::CONTENT_TYPE)
            .expect("content type present")
            .to_str()
            .expect("ascii content type");
        assert_eq!(content_type, expected_type, "route {uri}");
        let cache = response
            .headers()
            .get(header::CACHE_CONTROL)
            .expect("cache control present")
            .to_str()
            .expect("ascii cache control");
        assert_eq!(cache, "no-store, no-cache, must-revalidate", "route {uri}");
        let pragma = response
            .headers()
            .get(header::PRAGMA)
            .expect("pragma present")
            .to_str()
            .expect("ascii pragma");
        assert_eq!(pragma, "no-cache", "route {uri}");
        assert_eq!(body_text(response).await, expected, "route {uri}");
    }
}

#[test]
fn loopback_origin_on_an_ephemeral_port_is_allowed() {
    let bind: SocketAddr = "127.0.0.1:4310".parse().unwrap();
    assert!(authority_allowed("127.0.0.1:54321", bind));
    assert!(origin_allowed("http://127.0.0.1:54321", bind));
    assert!(origin_allowed("http://localhost:54321", bind));
}

#[tokio::test]
async fn health_reports_ok_and_tool() {
    let app = router(config(PathBuf::from("absent.json"), InvokeMode::Simulate));
    let response = call(
        app,
        Request::builder()
            .uri("/api/health")
            .body(Body::empty())
            .expect("valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = serde_json::from_str(&body_text(response).await).expect("valid JSON");
    assert_eq!(body["ok"], true);
    assert_eq!(body["tool"], "fnscope");
    assert_eq!(body["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(body["ui_hash"], ui_build_hash());
    assert_ne!(body["ui_hash"], "unknown");
}

#[tokio::test]
async fn tool_manifest_exposes_schema_origin_and_permission() {
    let app = router(config(PathBuf::from("absent.json"), InvokeMode::Simulate));
    let response = call(
        app,
        Request::builder()
            .uri("/api/tools")
            .body(Body::empty())
            .expect("valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = serde_json::from_str(&body_text(response).await).expect("valid JSON");
    let tools = body["tools"].as_array().expect("tools array");
    let find = |name: &str| {
        tools
            .iter()
            .find(|entry| entry["name"] == name)
            .unwrap_or_else(|| panic!("missing manifest entry {name}"))
    };
    let switch = find("ui.switchView");
    assert_eq!(switch["origin"], "frontend");
    assert_eq!(switch["permission"], "allow");
    let views = switch["schema"]["properties"]["view"]["enum"]
        .as_array()
        .expect("view enum");
    assert!(views.iter().any(|value| value == "node"));
    let apply = find("workspace.applyFix");
    assert_eq!(apply["origin"], "frontend");
    assert_eq!(apply["schema"]["required"], json!(["patch"]));
    let wire = find("blueprint.wireEdge");
    assert!(wire["schema"]["properties"].get("fnId").is_some());
    assert!(wire["schema"]["properties"].get("draftId").is_none());
    let send = find("terminal.send");
    assert_eq!(send["origin"], "frontend");
    assert_eq!(send["permission"], "ask");
    assert_eq!(find("terminal.run")["permission"], "ask");
    let close = find("terminal.close");
    assert_eq!(close["origin"], "backend");
    assert_eq!(close["permission"], "ask");
    assert_eq!(find("workspace.read_file")["origin"], "backend");
}

#[tokio::test]
async fn fn_graph_returns_404_for_missing_manifest() {
    let missing = std::env::temp_dir().join(format!("fnscope-absent-{}.json", stamp()));
    let app = router(config(missing, InvokeMode::Simulate));
    let response = call(
        app,
        Request::builder()
            .uri("/api/fn-graph.json")
            .body(Body::empty())
            .expect("valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let body: Value = serde_json::from_str(&body_text(response).await).expect("valid JSON");
    assert!(body["error"]
        .as_str()
        .expect("error is text")
        .contains("manifest not found"));
}

#[tokio::test]
async fn fn_graph_returns_manifest_functions() {
    let path = write_sample_manifest();
    let app = router(config(path.clone(), InvokeMode::Simulate));
    let response = call(
        app,
        Request::builder()
            .uri("/api/fn-graph.json")
            .body(Body::empty())
            .expect("valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = serde_json::from_str(&body_text(response).await).expect("valid JSON");
    assert_eq!(
        body["functions"].as_array().expect("function array").len(),
        1
    );
    let _ = std::fs::remove_file(&path);
}

#[tokio::test]
async fn simulate_invocation_builds_a_trace() {
    let path = write_sample_manifest();
    let app = router(config(path.clone(), InvokeMode::Simulate));
    let response = call(app, invoke_request("echo-fn", json!({ "x": 7 }))).await;

    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = serde_json::from_str(&body_text(response).await).expect("valid JSON");
    assert_eq!(body["ok"], true);
    assert_eq!(body["fnId"], "echo-fn");
    assert_eq!(body["trace"]["step-1"]["fnId"], "echo-fn");
    assert_eq!(body["trace"]["step-1"]["stepId"], "echo-fn:step-1");
    assert_eq!(body["trace"]["step-1"]["inputIds"][0], "echo-fn:input:x");
    assert_eq!(body["trace"]["step-1"]["status"], "simulated");
    assert_eq!(body["trace"]["step-1"]["output"], "value");
    assert_eq!(body["trace"]["step-2"]["status"], "simulated");
    assert_eq!(body["trace"]["step-2"]["output"], "result");
    assert_eq!(body["data"]["simulated"], true);
    let _ = std::fs::remove_file(&path);
}

#[tokio::test]
async fn unknown_fn_id_returns_an_error() {
    let path = write_sample_manifest();
    let app = router(config(path.clone(), InvokeMode::Simulate));
    let response = call(app, invoke_request("no-such-fn", json!({ "x": 7 }))).await;

    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = serde_json::from_str(&body_text(response).await).expect("valid JSON");
    assert_eq!(body["ok"], false);
    assert!(body["error"]
        .as_str()
        .expect("error is text")
        .contains("no-such-fn"));
    let _ = std::fs::remove_file(&path);
}

#[cfg(target_os = "linux")]
#[test]
fn timed_out_process_tree_is_killed() {
    let dir = std::env::temp_dir().join(format!("fnscope-kill-{}-{}", std::process::id(), stamp()));
    std::fs::create_dir_all(&dir).expect("scratch dir must be creatable");
    let shell_pid_path = dir.join("shell.pid");
    let child_pid_path = dir.join("child.pid");

    let mut command = Command::new("sh");
    command.arg("-c").arg(format!(
        "echo $$ > '{}'; sleep 30 & echo $! > '{}'; wait",
        shell_pid_path.display(),
        child_pid_path.display()
    ));

    let started = Instant::now();
    let limits = runner::RunLimits {
        timeout: Duration::from_millis(700),
        ..runner::RunLimits::default()
    };
    let error = runner::execute_bounded(command, &limits)
        .expect_err("a 30-second tree must hit the 700ms deadline");
    assert!(
        error.contains("did not finish") && error.contains("process tree was killed"),
        "unexpected timeout error: {error}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "the timeout path must stay bounded"
    );

    let shell_pid: i32 = std::fs::read_to_string(&shell_pid_path)
        .expect("shell pid file")
        .trim()
        .parse()
        .expect("numeric shell pid");
    let child_pid: i32 = std::fs::read_to_string(&child_pid_path)
        .expect("child pid file")
        .trim()
        .parse()
        .expect("numeric child pid");

    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline && (process_exists(shell_pid) || process_exists(child_pid)) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        !process_exists(shell_pid),
        "group leader {shell_pid} survived the timeout"
    );
    assert!(
        !process_exists(child_pid),
        "background child {child_pid} survived the group kill"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn node_invocation_runs_a_real_export() {
    if !node_is_available() {
        return;
    }

    let dir = std::env::current_dir()
        .expect("cwd")
        .join("target")
        .join(format!("fnscope-node-{}-{}", std::process::id(), stamp()));
    std::fs::create_dir_all(dir.parent().expect("target parent")).expect("target must exist");
    std::fs::create_dir_all(&dir).expect("scratch dir must be creatable");
    let module_path = dir.join("echo.mjs");
    std::fs::write(
        &module_path,
        "export function echo(args) { console.log('noise'); return { got: args.x }; }\n",
    )
    .expect("module must be writable");

    let graph = FnGraph {
        tool: "fnscope".to_owned(),
        schema_version: "1.0.0".to_owned(),
        generated_at: "2026-11-25T12:00:00Z".to_owned(),
        root_dir: dir.to_string_lossy().into_owned(),
        functions: vec![FnRecord {
            id: "echo-fn".to_owned(),
            name: "echo".to_owned(),
            module: "echo.mjs".to_owned(),
            file_path: "echo.mjs".to_owned(),
            line: 1,
            ast_hash: format!("sha256:{}", "a".repeat(64)),
            runtime: "node24".to_owned(),
            purity: Purity::Pure,
            timeout_ms: 1000,
            description: String::new(),
            returns: ReturnShape {
                type_: "object".to_owned(),
                fields: Vec::new(),
            },
            steps: vec![Step {
                input_ids: Vec::new(),
                id: "step-1".to_owned(),
                kind: StepKind::Transform,
                title: "echo input".to_owned(),
                code: "return { got: args.x }".to_owned(),
                output: "result".to_owned(),
                ..Default::default()
            }],
            ..Default::default()
        }],
    };
    let manifest_path = dir.join("fn-graph.json");
    std::fs::write(
        &manifest_path,
        serde_json::to_vec(&graph).expect("graph serializes"),
    )
    .expect("manifest must be writable");

    let app = router(config(manifest_path.clone(), InvokeMode::Node));
    let response = call(app, invoke_request("echo-fn", json!({ "x": 42 }))).await;

    assert_eq!(response.status(), StatusCode::OK);
    let text = body_text(response).await;
    let body: Value = serde_json::from_str(&text).expect("valid JSON");
    assert_eq!(body["ok"], true, "response: {text}");
    assert_eq!(body["data"]["got"].as_i64(), Some(42), "response: {text}");
    assert!(
        !body["trace"].as_object().expect("trace object").is_empty(),
        "response: {text}"
    );
    assert!(
        body["trace"]["stdout"]["output"]
            .as_str()
            .unwrap_or_default()
            .contains("noise"),
        "console output must be captured: {text}"
    );

    let _ = std::fs::remove_file(&manifest_path);
    let _ = std::fs::remove_file(&module_path);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn python_invocation_runs_a_real_function() {
    if !python_is_available() {
        return;
    }
    let (dir, manifest) = write_python_manifest("add", "runner_app.py", &["a", "b"]);
    let app = router(config(manifest, InvokeMode::Python));
    let response = call(app, invoke_request("add-fn", json!({ "a": 2, "b": 5 }))).await;

    assert_eq!(response.status(), StatusCode::OK);
    let text = body_text(response).await;
    let body: Value = serde_json::from_str(&text).expect("valid JSON");
    assert_eq!(body["ok"], true, "response: {text}");
    assert_eq!(body["data"].as_i64(), Some(7), "response: {text}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn python_receiver_arguments_run_a_stateful_method() {
    if !python_is_available() {
        return;
    }
    let (dir, manifest) = write_python_manifest("scale", "runner_app.py", &["value"]);
    let app = router(config(manifest, InvokeMode::Python));
    let response = call(
        app,
        invoke_request_with_receiver(
            "scale-fn",
            json!({ "value": 4 }),
            "NeedsFactor",
            json!({ "factor": 3 }),
        ),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    let text = body_text(response).await;
    let body: Value = serde_json::from_str(&text).expect("valid JSON");
    assert_eq!(body["ok"], true, "response: {text}");
    assert_eq!(body["data"].as_i64(), Some(12), "response: {text}");

    let _ = std::fs::remove_dir_all(&dir);
}

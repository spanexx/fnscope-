use super::*;

/// Builds a store-backed assistant router plus the canonical root and its temp dir.
pub(super) fn assistant_store_state(
    backend: Option<Arc<dyn assistant::AssistantBackend>>,
) -> (Arc<AppState>, String, PathBuf) {
    let dir = std::env::temp_dir().join(format!(
        "fnscope-assistant-store-{}-{}",
        std::process::id(),
        stamp()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).expect("temp project");
    let manifest = write_assistant_manifest();
    let graph: FnGraph =
        serde_json::from_slice(&std::fs::read(&manifest).expect("read sample assistant manifest"))
            .expect("sample assistant graph");
    let _ = std::fs::remove_file(&manifest);
    let store = fnscope_store::Store::open(dir.join("fnscope.db")).expect("open store");
    let summary = store
        .upsert_graph(&project, "project", "Demo", "", &graph)
        .expect("store graph");
    drop(store);

    let config = workspace::WorkspaceConfig::single_store_labeled(
        dir.join("fnscope.db"),
        summary.root.clone(),
        project,
        "127.0.0.1:0".parse().expect("valid socket address"),
        InvokeMode::Simulate,
        "Demo".to_owned(),
        "project".to_owned(),
        String::new(),
    );
    let mut state = AppState::new(config);
    state.engines.apply_preference("builtin");
    state.ai_config_path = unique_ai_path();
    state.ai = RwLock::new(load_ai_runtime(&state.ai_config_path));
    if let Some(backend) = backend {
        state
            .ai
            .get_mut()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .backend = Some(backend);
    }
    (Arc::new(state), summary.root, dir)
}

pub(super) fn assistant_store_router(
    backend: Option<Arc<dyn assistant::AssistantBackend>>,
) -> (Router, String, PathBuf) {
    let (state, root, dir) = assistant_store_state(backend);
    (build_router(state), root, dir)
}

/// Percent-encodes a query value so a Windows or Linux root both round-trip.
pub(super) fn encode_query(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~' | b'/') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Writes a small graph with a selected function, one caller and one unrelated function.
pub(super) fn write_assistant_manifest() -> PathBuf {
    let graph = FnGraph {
        tool: "fnscope".to_owned(),
        schema_version: "1.0.0".to_owned(),
        generated_at: "2026-12-03T10:00:00Z".to_owned(),
        root_dir: ".".to_owned(),
        functions: vec![
            FnRecord {
                id: "target".to_owned(),
                name: "target".to_owned(),
                module: "src/target.ts".to_owned(),
                file_path: "src/target.ts".to_owned(),
                line: 10,
                ast_hash: format!("sha256:{}", "b".repeat(64)),
                description: "The selected function.".to_owned(),
                source_code: "export function target(x: number): number { return x + 1; }"
                    .to_owned(),
                parameters: vec![Parameter {
                    input_id: String::new(),
                    name: "x".to_owned(),
                    type_: "number".to_owned(),
                    required: true,
                    default_value: None,
                    description: String::new(),
                }],
                returns: ReturnShape {
                    type_: "number".to_owned(),
                    fields: Vec::new(),
                },
                called_by: vec![fnscope_model::CallerRef {
                    fn_id: Some("caller".to_owned()),
                    name: "caller".to_owned(),
                    module: "src/caller.ts".to_owned(),
                    call_site: "src/caller.ts:3".to_owned(),
                }],
                steps: vec![Step {
                    input_ids: Vec::new(),
                    id: "step-1".to_owned(),
                    kind: StepKind::Return,
                    title: "Return x + 1".to_owned(),
                    code: "return x + 1;".to_owned(),
                    output: "number".to_owned(),
                    ..Default::default()
                }],
                ..Default::default()
            },
            FnRecord {
                id: "caller".to_owned(),
                name: "caller".to_owned(),
                module: "src/caller.ts".to_owned(),
                file_path: "src/caller.ts".to_owned(),
                line: 1,
                ast_hash: format!("sha256:{}", "c".repeat(64)),
                source_code: "export function caller() { return target(1); }".to_owned(),
                returns: ReturnShape {
                    type_: "number".to_owned(),
                    fields: Vec::new(),
                },
                ..Default::default()
            },
            FnRecord {
                id: "unrelated".to_owned(),
                name: "unrelated".to_owned(),
                module: "src/unrelated.ts".to_owned(),
                file_path: "src/unrelated.ts".to_owned(),
                line: 1,
                ast_hash: format!("sha256:{}", "d".repeat(64)),
                source_code: "export function unrelated() { return 0; }".to_owned(),
                ..Default::default()
            },
        ],
    };
    let path = std::env::temp_dir().join(format!(
        "fnscope-assistant-{}-{}.json",
        std::process::id(),
        stamp()
    ));
    std::fs::write(&path, serde_json::to_vec(&graph).expect("graph serializes"))
        .expect("temp manifest must be writable");
    path
}

/// Posts one agent-loop assistant turn (optionally carrying an inbox delivery).
pub(super) fn assistant_loop_request(
    uri: &str,
    question: &str,
    delivery: Option<&str>,
) -> Request<Body> {
    let mut body = json!({
        "fnId": "target",
        "question": question,
        "include": [],
        "agentLoop": true,
        "mode": "build",
        "access": "full",
    });
    if let Some(delivery) = delivery {
        body["delivery"] = json!(delivery);
    }
    Request::builder()
        .method("POST")
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .expect("valid assistant loop request")
}

/// Posts one assistant question to a route.
pub(super) fn assistant_request(
    uri: &str,
    fn_id: &str,
    question: &str,
    include: Vec<&str>,
) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({
                "fnId": fn_id,
                "question": question,
                "include": include,
            })
            .to_string(),
        ))
        .expect("valid assistant request")
}

/// Posts one assistant question with a viewport image.
pub(super) fn assistant_request_with_image(uri: &str, fn_id: &str, image: &str) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({
                "fnId": fn_id,
                "question": "What is clipped here?",
                "include": [],
                "image": image,
            })
            .to_string(),
        ))
        .expect("valid assistant request")
}

/// Writes one effective model so the route can derive its vision capability.
pub(super) fn write_ai_model(path: &Path, model: &str) -> PathBuf {
    std::fs::write(
        path,
        serde_json::to_vec(&json!({
            "baseUrl": "http://127.0.0.1:9/v1",
            "model": model,
            "enrichScans": false,
        }))
        .expect("settings serialize"),
    )
    .expect("temporary AI config must be writable");
    path.to_path_buf()
}

/// Builds a JSON request for the AI setup routes.
pub(super) fn ai_request(method: &str, uri: &str, body: Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .expect("valid AI request")
}

/// Builds a `/api/workspace/blueprint` URI with a query-encoded local path.
pub(super) fn blueprint_uri(path: &Path) -> String {
    let encoded = path
        .to_string_lossy()
        .replace('\\', "/")
        .replace(' ', "%20");
    format!("/api/workspace/blueprint?path={encoded}")
}

/// Builds an empty store-backed workspace config rooted at a temp database.
pub(super) fn store_workspace_config(dir: &Path) -> workspace::WorkspaceConfig {
    workspace::WorkspaceConfig {
        scopes: Vec::new(),
        default_scope: DEFAULT_SCOPE.to_owned(),
        bind: "127.0.0.1:0".parse().expect("valid socket address"),
        invoke_mode: InvokeMode::Simulate,
        watch: false,
        db_path: Some(dir.join("fnscope.db")),
    }
}

/// Builds a request with an optional JSON body for the schema routes.
pub(super) fn schema_request(method: &str, uri: &str, body: Option<Value>) -> Request<Body> {
    let builder = Request::builder().method(method).uri(uri);
    match body {
        Some(body) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .expect("valid schema request"),
        None => builder.body(Body::empty()).expect("valid schema request"),
    }
}

/// Creates an empty stored project and returns the router plus its scope id.
pub(super) async fn schema_project_app(dir: &Path) -> (Router, String) {
    let app = workspace::workspace_router(store_workspace_config(dir));
    let target = dir.join("demo");
    let response = call(
        app.clone(),
        schema_request(
            "POST",
            "/api/workspace/create",
            Some(json!({
                "path": target.to_string_lossy(),
                "name": "demo",
                "language": "Rust",
            })),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    let scope_id = body["scopeId"]
        .as_str()
        .expect("create returns a scope id")
        .to_owned();
    (app, scope_id)
}

/// Creates an empty TypeScript project so generation paths are the TS defaults.
pub(super) async fn generate_project_app(dir: &Path) -> (Router, String) {
    let app = workspace::workspace_router(store_workspace_config(dir));
    let target = dir.join("demo");
    let response = call(
        app.clone(),
        schema_request(
            "POST",
            "/api/workspace/create",
            Some(json!({
                "path": target.to_string_lossy(),
                "name": "demo",
                "language": "TypeScript",
            })),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    let scope_id = body["scopeId"]
        .as_str()
        .expect("create returns a scope id")
        .to_owned();
    (app, scope_id)
}

/// Builds a loopback router for the terminal route tests.
pub(super) fn terminal_app() -> Router {
    workspace::workspace_router(workspace::WorkspaceConfig {
        scopes: Vec::new(),
        default_scope: DEFAULT_SCOPE.to_owned(),
        bind: "127.0.0.1:0".parse().expect("valid socket address"),
        invoke_mode: InvokeMode::Simulate,
        watch: false,
        db_path: Some(std::env::temp_dir().join(format!(
            "fnscope-terminal-routes-{}-{}",
            std::process::id(),
            stamp()
        ))),
    })
}

/// Builds a request with an optional JSON body for the terminal routes.
pub(super) fn terminal_request(method: &str, uri: &str, body: Option<Value>) -> Request<Body> {
    let builder = Request::builder().method(method).uri(uri);
    match body {
        Some(body) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .expect("valid terminal request"),
        None => builder.body(Body::empty()).expect("valid terminal request"),
    }
}

/// Reads one SSE chunk, failing the test on timeout or a dead body.
pub(super) async fn next_sse_chunk(
    events: &mut axum::body::BodyDataStream,
    wait: Duration,
) -> String {
    let chunk = tokio::time::timeout(wait, events.next())
        .await
        .expect("SSE event within the timeout")
        .expect("SSE stream item")
        .expect("SSE body chunk");
    String::from_utf8_lossy(&chunk).into_owned()
}

/// Picks one native `workspace.list_dir` call before a final answer.
pub(super) struct ListDirAssistant {
    pub(super) calls: std::sync::atomic::AtomicUsize,
}

impl assistant::AssistantBackend for ListDirAssistant {
    fn answer(
        &self,
        _system: &str,
        _history: &[assistant::AssistantMessage],
        _prompt: &str,
        _image: Option<&str>,
    ) -> Result<String, String> {
        Err("native path should be used".to_owned())
    }

    fn answer_with_tools(
        &self,
        _system: &str,
        _history: &[assistant::AssistantMessage],
        _prompt: &str,
        _image: Option<&str>,
        _tools: &[Value],
    ) -> Result<assistant::BackendReply, String> {
        let phase = self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if phase == 0 {
            return Ok(assistant::BackendReply::ToolCalls {
                reasoning: None,
                text: "Checking the folder.".to_owned(),
                calls: vec![assistant::NativeToolCall {
                    id: "call-list".to_owned(),
                    name: "workspace.list_dir".to_owned(),
                    arguments: json!({ "path": "." }),
                }],
            });
        }
        Ok(assistant::BackendReply::Text {
            reasoning: None,
            text: "The folder is empty.".to_owned(),
        })
    }
}

/// Blocks the first main call until released, then answers follow-up calls.
pub(super) struct GatedAssistant {
    pub(super) calls: std::sync::Arc<std::sync::Mutex<usize>>,
    pub(super) entered: std::sync::Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>,
    pub(super) release: std::sync::Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>,
}

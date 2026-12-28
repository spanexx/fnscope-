use super::*;

/// Sends a request through the router without opening a socket.
pub(super) async fn call(app: Router, request: Request<Body>) -> Response {
    app.oneshot(request).await.expect("router must not fail")
}

/// Builds a config whose manifest path need not exist.
pub(super) fn config(manifest_path: PathBuf, mode: InvokeMode) -> ServerConfig {
    ServerConfig {
        manifest_path,
        bind: "127.0.0.1:0".parse().expect("valid socket address"),
        invoke_mode: mode,
    }
}

/// Returns a process-unique timestamp for scratch file names.
pub(super) fn stamp() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
}

/// Reads a response body as UTF-8 text.
pub(super) async fn body_text(response: Response) -> String {
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body must be readable");
    String::from_utf8(bytes.to_vec()).expect("body must be UTF-8")
}

/// Parses a response body as JSON for the route assertions.
pub(super) async fn body_json(response: Response) -> Value {
    serde_json::from_str(&body_text(response).await).expect("body must be JSON")
}

/// Sends a POST /api/invoke request with a JSON body.
pub(super) fn invoke_request(fn_id: &str, args: Value) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri("/api/invoke")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "fnId": fn_id, "args": args }).to_string(),
        ))
        .expect("valid invoke request")
}

/// Sends an invoke request with an explicit method receiver.
pub(super) fn invoke_request_with_receiver(
    fn_id: &str,
    args: Value,
    class_name: &str,
    receiver_args: Value,
) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri("/api/invoke")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({
                "fnId": fn_id,
                "args": args,
                "className": class_name,
                "receiverArgs": receiver_args,
            })
            .to_string(),
        ))
        .expect("valid invoke request")
}

/// Creates a two-step manifest in a unique temp file.
pub(super) fn write_sample_manifest() -> PathBuf {
    let graph = FnGraph {
        tool: "fnscope".to_owned(),
        schema_version: "1.0.0".to_owned(),
        generated_at: "2026-11-25T12:00:00Z".to_owned(),
        root_dir: ".".to_owned(),
        functions: vec![FnRecord {
            id: "echo-fn".to_owned(),
            name: "echo".to_owned(),
            module: "echo.js".to_owned(),
            file_path: "echo.js".to_owned(),
            line: 1,
            ast_hash: format!("sha256:{}", "a".repeat(64)),
            runtime: "node20".to_owned(),
            purity: Purity::Pure,
            timeout_ms: 1000,
            description: String::new(),
            returns: ReturnShape {
                type_: "object".to_owned(),
                fields: Vec::new(),
            },
            steps: vec![
                Step {
                    id: "step-1".to_owned(),
                    kind: StepKind::Transform,
                    title: "read input".to_owned(),
                    code: "const value = args.x".to_owned(),
                    output: "value".to_owned(),
                    input_ids: vec!["echo-fn:input:x".to_owned()],
                    ..Default::default()
                },
                Step {
                    id: "step-2".to_owned(),
                    kind: StepKind::Return,
                    title: "return value".to_owned(),
                    code: "return value".to_owned(),
                    output: "result".to_owned(),
                    ..Default::default()
                },
            ],
            parameters: vec![Parameter {
                name: "x".to_owned(),
                input_id: "echo-fn:input:x".to_owned(),
                ..Default::default()
            }],
            ..Default::default()
        }],
    };

    let path = std::env::temp_dir().join(format!(
        "fnscope-manifest-{}-{}.json",
        std::process::id(),
        stamp()
    ));
    std::fs::write(&path, serde_json::to_vec(&graph).expect("graph serializes"))
        .expect("temp manifest must be writable");
    path
}

/// Returns the major version reported by a Node executable, if it answers.
pub(super) fn node_major_version(node: &std::ffi::OsStr) -> Option<u32> {
    let output = Command::new(node).arg("--version").output().ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    text.trim()
        .trim_start_matches('v')
        .split('.')
        .next()?
        .parse()
        .ok()
}

/// Reports whether the default Node or `FNSCOPE_NODE` is new enough for these tests.
pub(super) fn node_is_available() -> bool {
    let major = node_major_version(std::ffi::OsStr::new("node")).unwrap_or(0);
    if major >= 22 {
        return true;
    }
    match std::env::var_os("FNSCOPE_NODE") {
        Some(value) if !value.is_empty() => {
            if node_major_version(&value).unwrap_or(0) >= 22 {
                true
            } else {
                eprintln!("SKIP node-mode test: FNSCOPE_NODE points to Node < 22");
                false
            }
        }
        _ => {
            eprintln!("SKIP node-mode test: Node < 22 and FNSCOPE_NODE unset");
            false
        }
    }
}

/// Reports whether a pid is still present, used to prove a group kill reached descendants.
#[cfg(target_os = "linux")]
pub(super) fn process_exists(pid: i32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

/// Reports whether a Python 3 interpreter is reachable for the live tests.
pub(super) fn python_is_available() -> bool {
    let python = std::env::var_os("FNSCOPE_PYTHON")
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| std::ffi::OsString::from("python3"));
    match Command::new(&python)
        .arg("-c")
        .arg("import sys; raise SystemExit(0 if sys.version_info[0] == 3 else 1)")
        .output()
    {
        Ok(output) if output.status.success() => true,
        _ => {
            eprintln!("SKIP python-mode test: no Python 3 (set FNSCOPE_PYTHON)");
            false
        }
    }
}

/// Writes a one-function manifest that points at a fixture Python module.
pub(super) fn write_python_manifest(
    function: &str,
    file: &str,
    params: &[&str],
) -> (PathBuf, PathBuf) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/python_runner")
        .canonicalize()
        .expect("python fixture must exist");
    let dir = std::env::current_dir()
        .expect("cwd")
        .join("target")
        .join(format!("fnscope-python-{}-{}", std::process::id(), stamp()));
    std::fs::create_dir_all(dir.parent().expect("target parent")).expect("target must exist");
    std::fs::create_dir_all(&dir).expect("scratch dir must be creatable");

    let graph = FnGraph {
        tool: "fnscope".to_owned(),
        schema_version: "1.0.0".to_owned(),
        generated_at: "2026-12-06T12:00:00Z".to_owned(),
        root_dir: root.to_string_lossy().into_owned(),
        functions: vec![FnRecord {
            id: format!("{function}-fn"),
            name: function.to_owned(),
            module: file.to_owned(),
            file_path: file.to_owned(),
            line: 1,
            ast_hash: format!("sha256:{}", "b".repeat(64)),
            runtime: "python3".to_owned(),
            purity: Purity::Pure,
            timeout_ms: 5000,
            parameters: params
                .iter()
                .map(|name| Parameter {
                    input_id: String::new(),
                    name: (*name).to_owned(),
                    type_: "any".to_owned(),
                    required: true,
                    default_value: None,
                    description: String::new(),
                })
                .collect(),
            ..Default::default()
        }],
    };
    let manifest_path = dir.join("fn-graph.json");
    std::fs::write(
        &manifest_path,
        serde_json::to_vec(&graph).expect("graph serializes"),
    )
    .expect("manifest must be writable");
    (dir, manifest_path)
}

/// Records every prompt so a test can prove what context reached the model.
pub(super) struct MockAssistant {
    pub(super) prompts: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

impl assistant::AssistantBackend for MockAssistant {
    fn answer(
        &self,
        _system: &str,
        _history: &[assistant::AssistantMessage],
        prompt: &str,
        _image: Option<&str>,
    ) -> Result<String, String> {
        self.prompts
            .lock()
            .expect("prompt log")
            .push(prompt.to_owned());
        Ok("The selected function reads its input and returns a value.".to_owned())
    }
}

/// Records the history layers so a test can prove the archive replaced browser history.
pub(super) struct HistoryMockAssistant {
    pub(super) histories: std::sync::Arc<std::sync::Mutex<Vec<Vec<assistant::AssistantMessage>>>>,
    pub(super) calls: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl assistant::AssistantBackend for HistoryMockAssistant {
    fn answer(
        &self,
        _system: &str,
        history: &[assistant::AssistantMessage],
        _prompt: &str,
        _image: Option<&str>,
    ) -> Result<String, String> {
        self.histories
            .lock()
            .expect("history log")
            .push(history.to_vec());
        let call = self
            .calls
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Ok(format!("archive answer {call}"))
    }
}

/// Returns plain prose for the scope-level route test.
pub(super) struct ActionMockAssistant {
    pub(super) prompts: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

impl assistant::AssistantBackend for ActionMockAssistant {
    fn answer(
        &self,
        _system: &str,
        _history: &[assistant::AssistantMessage],
        prompt: &str,
        _image: Option<&str>,
    ) -> Result<String, String> {
        self.prompts
            .lock()
            .expect("prompt log")
            .push(prompt.to_owned());
        Ok("Creating the schema.".to_owned())
    }
}

/// Fails every call so the archive can prove the interrupted status.
pub(super) struct FailingMockAssistant;

impl assistant::AssistantBackend for FailingMockAssistant {
    fn answer(
        &self,
        _system: &str,
        _history: &[assistant::AssistantMessage],
        _prompt: &str,
        _image: Option<&str>,
    ) -> Result<String, String> {
        Err("provider is down".to_owned())
    }
}

/// Records the image that reached the backend, or `None` for a text turn.
pub(super) struct ImageMockAssistant {
    pub(super) seen: std::sync::Arc<std::sync::Mutex<Vec<Option<String>>>>,
}

impl assistant::AssistantBackend for ImageMockAssistant {
    fn answer(
        &self,
        _system: &str,
        _history: &[assistant::AssistantMessage],
        _prompt: &str,
        image: Option<&str>,
    ) -> Result<String, String> {
        self.seen
            .lock()
            .expect("image log")
            .push(image.map(str::to_owned));
        Ok("I can see the viewport.".to_owned())
    }
}

/// Temporary AI config path so tests never touch the developer's real file.
pub(super) fn unique_ai_path() -> PathBuf {
    static NEXT_AI_PATH: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    std::env::temp_dir().join(format!(
        "fnscope-ai-test-{}-{}-{}.json",
        std::process::id(),
        stamp(),
        NEXT_AI_PATH.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ))
}

/// Builds a router whose assistant uses the supplied mock backend.
pub(super) fn assistant_router(
    manifest: PathBuf,
    backend: Option<Arc<dyn assistant::AssistantBackend>>,
) -> Router {
    assistant_router_with_ai(manifest, backend, unique_ai_path())
}

/// Builds a router with an explicit AI config path for settings tests.
pub(super) fn assistant_router_with_ai(
    manifest: PathBuf,
    backend: Option<Arc<dyn assistant::AssistantBackend>>,
    ai_path: PathBuf,
) -> Router {
    let config = workspace::WorkspaceConfig::single(
        manifest,
        "127.0.0.1:0".parse().expect("valid socket address"),
        InvokeMode::Simulate,
    );
    let mut state = AppState::new(config);
    state.engines.apply_preference("builtin");
    state.ai_config_path = ai_path;
    state.ai = RwLock::new(load_ai_runtime(&state.ai_config_path));
    if let Some(backend) = backend {
        state
            .ai
            .get_mut()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .backend = Some(backend);
    }
    build_router(Arc::new(state))
}

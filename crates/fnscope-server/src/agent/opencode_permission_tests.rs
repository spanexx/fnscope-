use super::*;
use std::net::TcpListener;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_store(label: &str) -> (PathBuf, Store) {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let root = env::temp_dir().join(format!(
        "fnscope-opencode-perm-{label}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&root).expect("temp dir");
    let store = Store::open(root.join("fnscope.db")).expect("store");
    (root, store)
}

#[test]
fn limited_opencode_ask_fails_closed_without_a_live_ui() {
    let _lock = stream::test_sse_lock();
    let (root, store) = temp_store("permission-unavailable");
    let store = Arc::new(store);
    let session = store
        .get_or_create_assistant_session(&root.to_string_lossy())
        .expect("session");
    // A stream attached for another session must not make this session's
    // prompt answerable (regression for the old process-global counter).
    let foreign_session = format!("as_opencode_foreign_{}", std::process::id());
    let _foreign_ui = stream::attach_sse_client(&foreign_session);
    assert!(stream::has_live_sse_client(&foreign_session));
    assert!(!stream::has_live_sse_client(&session.id));
    let config = crate::workspace::WorkspaceConfig {
        scopes: vec![crate::workspace::ScopeConfig {
            id: "s1".to_owned(),
            label: "OpenCode test".to_owned(),
            note: String::new(),
            scan_root: root.clone(),
            display_root: ".".to_owned(),
            manifest_path: root.join("fnscope.json"),
            project_root: None,
            default_function_id: None,
            invoke_mode: None,
        }],
        default_scope: "s1".to_owned(),
        bind: "127.0.0.1:0".parse().expect("addr"),
        invoke_mode: crate::InvokeMode::Simulate,
        watch: false,
        db_path: None,
    };
    let registry = Arc::new(crate::workspace::ScopeRegistry::new(config));
    let rescan = crate::rescan::RescanCoordinator::new(Some(Arc::clone(&store)), registry);
    // One-shot mock OpenCode reply endpoint: captures the permission reply body.
    let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
    let port = listener.local_addr().expect("addr").port();
    let (sender, receiver) = mpsc::channel::<String>();
    let server = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().expect("accept");
        let mut data = Vec::new();
        let mut buffer = [0u8; 1024];
        loop {
            let read = socket.read(&mut buffer).expect("read request");
            if read == 0 {
                break;
            }
            data.extend_from_slice(&buffer[..read]);
            let text = String::from_utf8_lossy(&data);
            if let Some(head) = text.find("\r\n\r\n") {
                let length = text[..head]
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().ok())
                            .flatten()
                    })
                    .unwrap_or(0);
                if data.len() >= head + 4 + length {
                    let _ = sender.send(text[head + 4..head + 4 + length].to_owned());
                    let _ = socket.write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}",
                        );
                    break;
                }
            }
        }
    });
    let client = OpenCodeClient::new(format!("http://127.0.0.1:{port}"));
    let input = OpencodeTurnInput {
        store: Arc::clone(&store),
        session_id: session.id.clone(),
        assistant_seq: 1,
        project_scope_id: "project-1".to_owned(),
        mcp_base_url: "http://127.0.0.1:1".to_owned(),
        root: root.clone(),
        mode: "build".to_owned(),
        access: "limited".to_owned(),
        question: String::new(),
        context: String::new(),
        provider: None,
        thinking: None,
        watcher_id: None,
        allowed_tools: Vec::new(),
        read_only: false,
        cancel: CancelToken::new(),
        rescan,
        retry_on_transport_failure: false,
    };
    let mut emitter = Emitter::new(Arc::clone(&store), session.id.clone(), "s1".to_owned());
    let mut handled = HashSet::new();
    let event = json!({
        "type": "permission.asked",
        "properties": { "id": "req1", "permission": "bash", "patterns": ["echo hi"] }
    });
    let started = Instant::now();
    handle_permission_event(
        &event,
        "ses_test",
        &client,
        &input,
        "s1",
        started + Duration::from_secs(600),
        &mut handled,
        &mut emitter,
        None,
    );
    let body = receiver
        .recv_timeout(Duration::from_secs(5))
        .expect("permission reply");
    server.join().expect("mock server");
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "fail closed must not wait for the approval deadline"
    );
    let reply: Value = serde_json::from_str(&body).expect("reply json");
    assert_eq!(reply["reply"], "reject", "{body}");
    assert_eq!(reply["message"], "permission_unavailable", "{body}");
    let events = store
        .list_agent_events(&session.id, "s1", 0)
        .unwrap_or_default();
    assert!(
        events.iter().all(|event| event.kind != "PermissionAsked"),
        "no unanswerable prompt is recorded"
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn watcher_opencode_permission_bridge_denies_bash_even_in_build_mode() {
    let _lock = stream::test_sse_lock();
    let (root, store) = temp_store("watcher-permission");
    let store = Arc::new(store);
    let session = store
        .get_or_create_assistant_session(&root.to_string_lossy())
        .expect("session");
    let config = crate::workspace::WorkspaceConfig {
        scopes: vec![crate::workspace::ScopeConfig {
            id: "s1".to_owned(),
            label: "OpenCode watcher test".to_owned(),
            note: String::new(),
            scan_root: root.clone(),
            display_root: ".".to_owned(),
            manifest_path: root.join("fnscope.json"),
            project_root: None,
            default_function_id: None,
            invoke_mode: None,
        }],
        default_scope: "s1".to_owned(),
        bind: "127.0.0.1:0".parse().expect("addr"),
        invoke_mode: crate::InvokeMode::Simulate,
        watch: false,
        db_path: None,
    };
    let registry = Arc::new(crate::workspace::ScopeRegistry::new(config));
    let rescan = crate::rescan::RescanCoordinator::new(Some(Arc::clone(&store)), registry);
    let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
    let port = listener.local_addr().expect("addr").port();
    let (sender, receiver) = mpsc::channel::<String>();
    let server = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().expect("accept");
        let mut data = Vec::new();
        let mut buffer = [0u8; 1024];
        loop {
            let read = socket.read(&mut buffer).expect("read request");
            if read == 0 {
                break;
            }
            data.extend_from_slice(&buffer[..read]);
            let text = String::from_utf8_lossy(&data);
            if let Some(head) = text.find("\r\n\r\n") {
                let length = text[..head]
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().ok())
                            .flatten()
                    })
                    .unwrap_or(0);
                if data.len() >= head + 4 + length {
                    let _ = sender.send(text[head + 4..head + 4 + length].to_owned());
                    let _ = socket.write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}",
                        );
                    break;
                }
            }
        }
    });
    let client = OpenCodeClient::new(format!("http://127.0.0.1:{port}"));
    let input = OpencodeTurnInput {
        store: Arc::clone(&store),
        session_id: session.id.clone(),
        assistant_seq: 1,
        project_scope_id: "project-1".to_owned(),
        mcp_base_url: "http://127.0.0.1:1".to_owned(),
        root: root.clone(),
        // Even in build/full the watcher policy stays read-only.
        mode: "build".to_owned(),
        access: "full".to_owned(),
        question: String::new(),
        context: String::new(),
        provider: None,
        thinking: None,
        watcher_id: Some("wat_isolated".to_owned()),
        allowed_tools: vec!["workspace.read_file".to_owned()],
        read_only: true,
        cancel: CancelToken::new(),
        rescan,
        retry_on_transport_failure: false,
    };
    let mut emitter = Emitter::new(Arc::clone(&store), session.id.clone(), "s1".to_owned());
    let mut handled = HashSet::new();
    let event = json!({
        "type": "permission.asked",
        "properties": { "id": "req_wat", "permission": "bash", "patterns": ["rm -rf project"] }
    });
    let started = Instant::now();
    handle_permission_event(
        &event,
        "ses_test",
        &client,
        &input,
        "s1",
        started + Duration::from_secs(600),
        &mut handled,
        &mut emitter,
        None,
    );
    let body = receiver
        .recv_timeout(Duration::from_secs(5))
        .expect("permission reply");
    server.join().expect("mock server");
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "watcher denial must not wait for the approval deadline"
    );
    let reply: Value = serde_json::from_str(&body).expect("reply json");
    assert_eq!(reply["reply"], "reject", "{body}");
    assert_eq!(
        reply["message"], "fnscope policy denies this action",
        "{body}"
    );

    // Unknown non-mutation asks fail closed immediately (no UI can answer).
    let (sender2, receiver2) = mpsc::channel::<String>();
    let listener2 = TcpListener::bind("127.0.0.1:0").expect("listener2");
    let port2 = listener2.local_addr().expect("addr2").port();
    let server2 = std::thread::spawn(move || {
        let (mut socket, _) = listener2.accept().expect("accept2");
        let mut data = Vec::new();
        let mut buffer = [0u8; 1024];
        loop {
            let read = socket.read(&mut buffer).expect("read2");
            if read == 0 {
                break;
            }
            data.extend_from_slice(&buffer[..read]);
            let text = String::from_utf8_lossy(&data);
            if let Some(head) = text.find("\r\n\r\n") {
                let length = text[..head]
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().ok())
                            .flatten()
                    })
                    .unwrap_or(0);
                if data.len() >= head + 4 + length {
                    let _ = sender2.send(text[head + 4..head + 4 + length].to_owned());
                    let _ = socket.write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}",
                        );
                    break;
                }
            }
        }
    });
    let client2 = OpenCodeClient::new(format!("http://127.0.0.1:{port2}"));
    let mut handled2 = HashSet::new();
    let ask = json!({
        "type": "permission.asked",
        "properties": { "id": "req_wat_ask", "permission": "webfetch", "patterns": ["https://example.com"] }
    });
    let started2 = Instant::now();
    handle_permission_event(
        &ask,
        "ses_test",
        &client2,
        &input,
        "s1",
        started2 + Duration::from_secs(600),
        &mut handled2,
        &mut emitter,
        None,
    );
    let body2 = receiver2
        .recv_timeout(Duration::from_secs(5))
        .expect("permission reply 2");
    server2.join().expect("mock server 2");
    assert!(
        started2.elapsed() < Duration::from_secs(2),
        "watcher ask must fail closed instead of hanging"
    );
    let reply2: Value = serde_json::from_str(&body2).expect("reply2 json");
    assert_eq!(reply2["reply"], "reject", "{body2}");
    assert_eq!(
        reply2["message"], "fnscope policy denies this action",
        "{body2}"
    );
    let _ = fs::remove_dir_all(&root);
}

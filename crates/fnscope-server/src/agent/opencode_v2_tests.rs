use super::opencode_v2::{
    normalize_v2_messages, normalize_v2_provider_catalog, sidecar_url_from_line,
};
use super::opencode_v2_events::V2EventNormalizer;
use super::*;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::{SystemTime, UNIX_EPOCH};

fn unique_temp(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = env::temp_dir().join(format!(
        "fnscope-opencode-v2-{label}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("temp dir");
    dir
}

#[test]
fn version_basic_auth_password_and_url_parsing_cover_v2_handshake() {
    assert_eq!(normalize_version("opencode v2.7.0"), "2.7.0");
    assert_eq!(normalize_version("v2.7.0\n"), "2.7.0");
    assert_eq!(normalize_version("2.7.0-beta.1"), "2.7.0-beta.1");
    assert!(normalize_version("no version").is_empty());

    let header = basic_auth_header("secret");
    assert_eq!(header, "Basic b3BlbmNvZGU6c2VjcmV0");
    let first = generate_sidecar_password();
    let second = generate_sidecar_password();
    assert!(!first.is_empty());
    assert_ne!(first, second);

    assert_eq!(
        sidecar_url_from_line(r#"{"url":"http://127.0.0.1:4321"}"#).as_deref(),
        Some("http://127.0.0.1:4321")
    );
    assert!(sidecar_url_from_line("server listening on 127.0.0.1").is_none());
    assert!(sidecar_url_from_line(r#"{"url":"not-a-url"}"#).is_none());
}

#[test]
fn normalize_v2_messages_builds_legacy_snapshots_with_tools_and_tokens() {
    let raw = vec![
        json!({ "id": "msg_user", "type": "user", "text": "hi" }),
        json!({
            "id": "msg_a",
            "type": "assistant",
            "model": { "id": "deepseek-v4.1-flash", "providerID": "fnscope" },
            "tokens": {
                "input": 10,
                "output": 4,
                "reasoning": 2,
                "cache": { "read": 5, "write": 0 }
            },
            "content": [
                { "type": "reasoning", "text": "Plan it", "time": { "created": 100, "completed": 150 } },
                { "type": "text", "text": "Done." },
                {
                    "type": "tool",
                    "id": "call_1",
                    "name": "fnscope_workspace_write_file",
                    "state": {
                        "status": "completed",
                        "input": { "path": "src/a.ts" },
                        "content": [{ "type": "text", "text": "{\"summary\":\"Wrote src/a.ts\"}" }],
                        "metadata": { "filepath": "src/a.ts" }
                    },
                    "time": { "created": 100, "ran": 110, "completed": 120 }
                }
            ],
            "finish": "stop"
        }),
    ];
    let snapshots = normalize_v2_messages("ses_1", &raw);
    assert_eq!(snapshots.len(), 1);
    let snapshot = &snapshots[0];
    assert_eq!(snapshot["info"]["id"], "msg_a");
    assert_eq!(snapshot["info"]["role"], "assistant");
    assert_eq!(snapshot["info"]["providerID"], "fnscope");
    assert_eq!(snapshot["info"]["modelID"], "deepseek-v4.1-flash");
    assert_eq!(snapshot["info"]["tokens"]["total"], 21);
    let parts = snapshot["parts"].as_array().expect("parts");
    assert_eq!(parts[0]["type"], "reasoning");
    assert_eq!(parts[0]["time"]["end"], 150);
    assert_eq!(parts[1]["type"], "text");
    assert_eq!(parts[1]["text"], "Done.");
    assert_eq!(parts[2]["type"], "tool");
    assert_eq!(parts[2]["tool"], "fnscope_workspace_write_file");
    assert_eq!(parts[2]["callID"], "call_1");
    assert_eq!(parts[2]["state"]["status"], "completed");
    assert_eq!(parts[2]["state"]["input"]["path"], "src/a.ts");
    assert!(parts[2]["state"]["output"]
        .as_str()
        .unwrap_or("")
        .contains("Wrote src/a.ts"));
    assert_eq!(parts[2]["state"]["time"]["start"], 110);
    assert_eq!(parts[2]["state"]["time"]["end"], 120);
    assert_eq!(parts[3]["type"], "step-finish");
    assert_eq!(parts[3]["reason"], "stop");
}

#[test]
fn v2_event_normalizer_maps_stream_tools_permissions_and_idle() {
    let mut normalizer = V2EventNormalizer::default();
    let event = |kind: &str, data: Value| json!({ "type": kind, "data": data });
    let events = [
        event(
            "session.step.started",
            json!({
                "sessionID": "ses_1",
                "assistantMessageID": "msg_a",
                "model": { "id": "deepseek-v4.1-flash", "providerID": "fnscope" }
            }),
        ),
        event(
            "session.reasoning.delta",
            json!({ "sessionID": "ses_1", "assistantMessageID": "msg_a", "ordinal": 0, "delta": "Think" }),
        ),
        event(
            "session.reasoning.ended",
            json!({ "sessionID": "ses_1", "assistantMessageID": "msg_a", "ordinal": 0, "text": "Think" }),
        ),
        event(
            "session.text.delta",
            json!({ "sessionID": "ses_1", "assistantMessageID": "msg_a", "ordinal": 0, "delta": "Hello" }),
        ),
        event(
            "session.text.ended",
            json!({ "sessionID": "ses_1", "assistantMessageID": "msg_a", "ordinal": 0, "text": "Hello" }),
        ),
        event(
            "session.tool.input.started",
            json!({
                "sessionID": "ses_1",
                "assistantMessageID": "msg_a",
                "id": "call_1",
                "name": "fnscope_workspace_read_file"
            }),
        ),
        event(
            "session.tool.input.ended",
            json!({
                "sessionID": "ses_1",
                "assistantMessageID": "msg_a",
                "id": "call_1",
                "text": "{\"path\":\"src/a.ts\"}"
            }),
        ),
        event(
            "session.tool.called",
            json!({
                "sessionID": "ses_1",
                "assistantMessageID": "msg_a",
                "id": "call_1",
                "input": { "path": "src/a.ts" },
                "executed": true
            }),
        ),
        event(
            "session.tool.success",
            json!({
                "sessionID": "ses_1",
                "assistantMessageID": "msg_a",
                "id": "call_1",
                "content": [{ "type": "text", "text": "{\"summary\":\"Read src/a.ts\"}" }],
                "executed": true
            }),
        ),
        event(
            "session.step.ended",
            json!({
                "sessionID": "ses_1",
                "assistantMessageID": "msg_a",
                "finish": "stop",
                "tokens": { "input": 1, "output": 2, "reasoning": 0, "cache": { "read": 0, "write": 0 } }
            }),
        ),
        event("session.execution.started", json!({ "sessionID": "ses_1" })),
        event(
            "session.execution.succeeded",
            json!({ "sessionID": "ses_1" }),
        ),
        event(
            "permission.asked",
            json!({
                "id": "req_1",
                "sessionID": "ses_1",
                "action": "shell",
                "resources": ["npm test"]
            }),
        ),
    ];
    let mut out = Vec::new();
    for input in &events {
        out.extend(normalizer.normalize(input));
    }
    let types: Vec<&str> = out
        .iter()
        .filter_map(|event| event.get("type").and_then(Value::as_str))
        .collect();
    assert_eq!(
        types
            .iter()
            .filter(|kind| **kind == "message.updated")
            .count(),
        1
    );
    assert!(types.iter().any(|kind| *kind == "message.part.delta"));
    assert!(types.iter().any(|kind| *kind == "session.status"));
    assert!(types.iter().any(|kind| *kind == "session.idle"));
    let tool_success = out
        .iter()
        .filter(|event| {
            event.get("type").and_then(Value::as_str) == Some("message.part.updated")
                && event
                    .pointer("/properties/part/state/status")
                    .and_then(Value::as_str)
                    == Some("completed")
        })
        .next_back()
        .expect("tool completed event");
    assert_eq!(
        tool_success
            .pointer("/properties/part/tool")
            .and_then(Value::as_str),
        Some("fnscope_workspace_read_file")
    );
    let permission = out
        .iter()
        .find(|event| event.get("type").and_then(Value::as_str) == Some("permission.asked"))
        .expect("permission event");
    assert_eq!(
        permission
            .pointer("/properties/permission")
            .and_then(Value::as_str),
        Some("shell")
    );
    assert_eq!(
        permission
            .pointer("/properties/patterns/0")
            .and_then(Value::as_str),
        Some("npm test")
    );
    assert_eq!(
        permission
            .pointer("/properties/sessionID")
            .and_then(Value::as_str),
        Some("ses_1")
    );
}

#[test]
fn v2_event_normalizer_maps_errors_and_file_changes() {
    let mut normalizer = V2EventNormalizer::default();
    let failed = normalizer.normalize(&json!({
        "type": "session.execution.failed",
        "data": {
            "sessionID": "ses_1",
            "error": { "type": "ProviderAuthError", "message": "bad key", "status": 401 }
        }
    }));
    assert_eq!(failed[0]["type"], "session.error");
    assert_eq!(failed[1]["type"], "session.idle");
    let changed = normalizer.normalize(&json!({
        "type": "filesystem.changed",
        "data": { "file": "src/a.ts", "event": "change" }
    }));
    assert_eq!(changed[0]["type"], "file.edited");
    assert_eq!(changed[0]["properties"]["file"], "src/a.ts");
}

#[test]
fn v2_provider_catalog_groups_models_and_variants() {
    let providers = json!({ "data": [{ "id": "opencode", "name": "OpenCode" }] });
    let models = json!({ "data": [{
        "id": "deepseek-v4.1-flash",
        "modelID": "deepseek-v4.1-flash",
        "providerID": "opencode",
        "name": "DeepSeek V4.1 Flash",
        "variants": [{ "id": "low" }, { "id": "high" }]
    }] });
    let catalog = normalize_v2_provider_catalog(&providers, &models);
    let provider = &catalog["providers"][0];
    assert_eq!(provider["id"], "opencode");
    assert_eq!(provider["name"], "OpenCode");
    assert_eq!(
        provider["models"]["deepseek-v4.1-flash"]["name"],
        "DeepSeek V4.1 Flash"
    );
    assert_eq!(
        crate::agent::curated::opencode_variants(Some(&catalog), "deepseek-v4.1-flash"),
        vec!["low".to_owned(), "high".to_owned()]
    );
}

#[test]
fn cleanup_manager_owned_engines_removes_only_managed_pin_directory() {
    let root = unique_temp("engines");
    let engines = root.join("engines");
    let pinned = engines.join("opencode").join("1.19.5");
    fs::create_dir_all(&pinned).expect("pinned dir");
    fs::write(pinned.join("opencode.exe"), "old").expect("old binary");
    fs::write(engines.join("codex.json"), "{}").expect("user adapter");
    assert!(cleanup_manager_owned_engines(&engines));
    assert!(!engines.join("opencode").exists());
    assert!(engines.join("codex.json").exists());
    assert!(!cleanup_manager_owned_engines(&engines));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn failed_spawn_removes_entire_sidecar_temp_directory() {
    let root = unique_temp("spawn-fail");
    let key = format!("spawn-fail-{}-{}", std::process::id(), 11);
    let missing = root.join("missing-opencode-binary");
    let error = spawn_sidecar(
        &missing,
        &key,
        "project-1",
        &root,
        "http://127.0.0.1:1",
        None,
        "{}",
        "mcp",
        "build",
        "full",
        None,
        None,
    )
    .err()
    .expect("missing binary must fail");
    assert!(error
        .to_string()
        .contains("could not start OpenCode sidecar"));
    let dir = env::temp_dir()
        .join(SIDECAR_TEMP_DIR)
        .join(sanitize_component(&key));
    assert!(!dir.exists(), "failed spawn must remove its temp directory");
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn startup_process_exit_removes_sidecar_temp_directory() {
    let root = unique_temp("startup-exit");
    let key = format!("startup-exit-{}-{}", std::process::id(), 13);
    let error = spawn_sidecar(
        Path::new("/bin/false"),
        &key,
        "project-1",
        &root,
        "http://127.0.0.1:1",
        None,
        "{}",
        "mcp",
        "build",
        "full",
        None,
        None,
    )
    .err()
    .expect("/bin/false must exit during startup");
    assert!(error.to_string().contains("exited during startup"));
    let dir = env::temp_dir()
        .join(SIDECAR_TEMP_DIR)
        .join(sanitize_component(&key));
    assert!(!dir.exists(), "startup exit must remove its temp directory");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn v2_permission_reply_uses_session_endpoint_and_decision_body() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
    let port = listener.local_addr().expect("addr").port();
    let server = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().expect("accept");
        let mut data = Vec::new();
        let mut buffer = [0u8; 2048];
        loop {
            let read = socket.read(&mut buffer).expect("read");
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
                    let _ = socket.write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
                    );
                    return text.into_owned();
                }
            }
        }
        String::new()
    });
    let client = OpenCodeClient::v2(format!("http://127.0.0.1:{port}"), "pw");
    client
        .reply_permission(
            "ses_1",
            "req_1",
            &PermissionReply::Reject(Some("no".to_owned())),
        )
        .expect("reply");
    let request = server.join().expect("server");
    assert!(request.starts_with("POST /api/session/ses_1/permission/req_1/reply "));
    assert!(request
        .to_ascii_lowercase()
        .contains("authorization: basic "));
    let body = request
        .split_once("\r\n\r\n")
        .map(|(_, body)| body)
        .unwrap_or("");
    let body: Value = serde_json::from_str(body).expect("json");
    assert_eq!(body["decision"], "reject");
    assert_eq!(body["message"], "no");
}

#[test]
fn v2_prompt_body_prepends_shared_system_guidance() {
    let body = v2_prompt_body("System rules", "User request");
    assert_eq!(body["text"], "System rules\n\nUser request");
    assert_eq!(v2_prompt_body("", "Only request")["text"], "Only request");
}

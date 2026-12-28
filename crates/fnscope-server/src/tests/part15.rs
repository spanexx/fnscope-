use super::*;

#[cfg(unix)]
#[tokio::test]
async fn external_adapter_watcher_requires_read_only_manifest_and_passes_policy() {
    use std::os::unix::fs::PermissionsExt;

    let (assistant, _replies, _calls) =
        ScriptedAssistant::new(vec![Ok("Main answer done.".to_owned())]);
    let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
    let app = build_router(Arc::clone(&state));
    let scope_id = state.registry.default_scope();
    let engines = state.engines.engines_dir().to_path_buf();
    std::fs::create_dir_all(&engines).expect("engines dir");
    let script = dir.join("watcher-adapter.sh");
    std::fs::write(
            &script,
            r#"#!/bin/sh
read line
case "$line" in
  *'"readOnly":true'*) ;;
  *) printf '%s\n' '{"type":"final","content":"{\"verdict\":\"halt\",\"rationale\":\"bad readOnly\",\"findings\":[]}"}'; exit 0;;
esac
case "$line" in
  *'"allowedTools":["workspace.read_file"]'*) ;;
  *) printf '%s\n' '{"type":"final","content":"{\"verdict\":\"halt\",\"rationale\":\"bad allowedTools\",\"findings\":[]}"}'; exit 0;;
esac
case "$line" in
  *'"mcpUrl":"http://127.0.0.1:'*'?watcher=wat_ext"'*) ;;
  *) printf '%s\n' '{"type":"final","content":"{\"verdict\":\"halt\",\"rationale\":\"bad mcpUrl\",\"findings\":[]}"}'; exit 0;;
esac
printf '%s\n' '{"type":"final","content":"{\"verdict\":\"complete\",\"rationale\":\"all good\",\"findings\":[]}"}'
"#,
        )
        .expect("write adapter");
    let mut permissions = std::fs::metadata(&script).expect("meta").permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(&script, permissions).expect("chmod");
    std::fs::write(
        engines.join("mock_ext.json"),
        json!({
            "id": "mock_ext",
            "name": "Mock Read-only Adapter",
            "command": script.to_string_lossy(),
            "args": [],
            "protocol": "fnscope-agent-v1",
            "capabilities": { "readOnly": true }
        })
        .to_string(),
    )
    .expect("write compliant manifest");
    let marker = dir.join("noncompliant-ran");
    let bad_script = dir.join("bad-adapter.sh");
    std::fs::write(
            &bad_script,
            format!(
                "#!/bin/sh\ntouch '{}'\nprintf '%s\\n' '{{\"type\":\"final\",\"content\":\"{{\\\"verdict\\\":\\\"complete\\\",\\\"rationale\\\":\\\"ran\\\",\\\"findings\\\":[]}}\"}}'\n",
                marker.display()
            ),
        )
        .expect("write bad adapter");
    let mut permissions = std::fs::metadata(&bad_script).expect("meta").permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(&bad_script, permissions).expect("chmod bad");
    std::fs::write(
        engines.join("mock_no_ro.json"),
        json!({
            "id": "mock_no_ro",
            "name": "Mock Ignoring Read-only",
            "command": bad_script.to_string_lossy(),
            "args": [],
            "protocol": "fnscope-agent-v1"
        })
        .to_string(),
    )
    .expect("write noncompliant manifest");
    state.engines.refresh_manifests();

    let mut compliant = watcher_profile("wat_ext", "mock_ext", "audit_only", 5);
    compliant.allowed_tools_json = json!(["workspace.read_file"]).to_string();
    seed_watcher(&state, &scope_id, &compliant);
    let response = call(
        app.clone(),
        ai_request(
            "POST",
            &format!("/api/scopes/{scope_id}/watchers/wat_ext/run"),
            json!({}),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let run = body_json(response).await;
    assert_eq!(run["verdict"], "complete", "{run}");
    assert_eq!(run["rationale"], "all good", "{run}");
    let session_id = run["sessionId"].as_str().expect("watcher session id");
    let store = state.registry.store().expect("store");
    let sessions = store
        .list_agent_sessions(&scope_id)
        .expect("agent sessions");
    assert!(
        sessions
            .iter()
            .any(|session| session.id == session_id && session.engine_id == "mock_ext"),
        "watcher session records the external engine id: {sessions:?}"
    );

    let noncompliant = watcher_profile("wat_no_ro", "mock_no_ro", "audit_only", 5);
    seed_watcher(&state, &scope_id, &noncompliant);
    let response = call(
        app,
        ai_request(
            "POST",
            &format!("/api/scopes/{scope_id}/watchers/wat_no_ro/run"),
            json!({}),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let blocked = body_json(response).await;
    assert_eq!(blocked["verdict"], "halt", "{blocked}");
    assert!(blocked["rationale"]
        .as_str()
        .is_some_and(|text| text.contains("readOnly")));
    assert!(blocked["findings"]
        .as_array()
        .expect("findings")
        .iter()
        .any(|finding| finding["key"] == watchers::ENGINE_BLOCKED_KEY));
    assert!(
        !marker.exists(),
        "an adapter without readOnly support must not be spawned"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn watcher_mcp_query_enforces_read_only_allowlist() {
    let (assistant, _replies, _calls) = ScriptedAssistant::new(Vec::new());
    let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
    let app = build_router(Arc::clone(&state));
    let scope_id = state.registry.default_scope();
    let mut profile = watcher_profile("wat_mcp_policy", "builtin", "audit_only", 5);
    profile.allowed_tools_json = json!(["workspace.list_dir"]).to_string();
    seed_watcher(&state, &scope_id, &profile);

    let denied = call(
        app.clone(),
        ai_request(
            "POST",
            &format!("/api/scopes/{scope_id}/agent/mcp?watcher=wat_mcp_policy"),
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": "workspace.write_file",
                    "arguments": { "path": "watcher-write.txt", "content": "bad" }
                }
            }),
        ),
    )
    .await;
    assert_eq!(denied.status(), StatusCode::OK);
    let denied = body_json(denied).await;
    assert_eq!(denied["result"]["isError"], true, "{denied}");
    let scope = state.registry.scope(&scope_id).expect("scope");
    assert!(!std::path::Path::new(&scope.scan_root)
        .join("watcher-write.txt")
        .exists());

    let allowed = call(
        app,
        ai_request(
            "POST",
            &format!("/api/scopes/{scope_id}/agent/mcp?watcher=wat_mcp_policy"),
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "workspace.list_dir",
                    "arguments": { "path": "." }
                }
            }),
        ),
    )
    .await;
    assert_eq!(allowed.status(), StatusCode::OK);
    let allowed = body_json(allowed).await;
    assert_eq!(allowed["result"]["isError"], false, "{allowed}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn watcher_manual_run_preserves_enablement_streak_cancels_countdown_and_clears_stop() {
    let complete =
        Ok("{\"verdict\":\"complete\",\"rationale\":\"All clear\",\"findings\":[]}".to_owned());
    let (assistant, _replies, _calls) = ScriptedAssistant::new(vec![complete.clone(), complete]);
    let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
    let app = build_router(Arc::clone(&state));
    let scope_id = state.registry.default_scope();
    let store = state.registry.store().expect("store");

    let off_profile = watcher_profile("wat_off", "builtin", "nudge", 5);
    store
        .create_watcher_profile(&off_profile)
        .expect("create off profile");
    let on_profile = watcher_profile("wat_on", "builtin", "auto_continue", 5);
    seed_watcher(&state, &scope_id, &on_profile);
    store
        .record_watcher_scope_run(&scope_id, "wat_on", Some("old_session"), 2, Some("old"))
        .expect("seed streak");
    state
        .watcher_presence
        .schedule(&scope_id, &on_profile, "stale prompt", 30);
    state
        .watcher_presence
        .record_stop(&scope_id, "wat_on", "turn_limit", "stale stop");
    let blocked_profile = watcher_profile("wat_blocked", "missing_engine", "nudge", 5);
    store
        .create_watcher_profile(&blocked_profile)
        .expect("create blocked profile");

    let response = call(
        app.clone(),
        ai_request(
            "POST",
            &format!("/api/scopes/{scope_id}/watchers/wat_off/run"),
            json!({}),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["verdict"], "complete");
    let off_state = store
        .get_watcher_scope_state(&scope_id, "wat_off")
        .expect("state")
        .expect("row");
    assert!(
        !off_state.enabled,
        "a manual check must not enable an off watcher"
    );
    assert_eq!(off_state.consecutive_turns, 0);
    assert!(off_state.last_session_id.is_some());
    assert!(off_state
        .last_finding
        .as_deref()
        .is_some_and(|text| text.contains("complete")));

    let response = call(
        app.clone(),
        ai_request(
            "POST",
            &format!("/api/scopes/{scope_id}/watchers/wat_on/run"),
            json!({}),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["verdict"], "complete");
    let on_state = store
        .get_watcher_scope_state(&scope_id, "wat_on")
        .expect("state")
        .expect("row");
    assert!(
        on_state.enabled,
        "manual check keeps an enabled watcher enabled"
    );
    assert_eq!(
        on_state.consecutive_turns, 2,
        "manual check leaves the automatic streak unchanged"
    );
    let (countdowns, stops) = state.watcher_presence.snapshot(&scope_id);
    assert!(
        !countdowns.contains_key("wat_on"),
        "manual check cancels that watcher's pending countdown"
    );
    assert!(
        !stops.contains_key("wat_on"),
        "a successful manual check clears the stop/cancel notice"
    );

    let response = call(
        app,
        ai_request(
            "POST",
            &format!("/api/scopes/{scope_id}/watchers/wat_blocked/run"),
            json!({}),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["verdict"], "halt");
    let blocked_state = store
        .get_watcher_scope_state(&scope_id, "wat_blocked")
        .expect("state")
        .expect("row");
    assert!(
        !blocked_state.enabled,
        "a blocked manual check must not enable the watcher either"
    );
    assert_eq!(blocked_state.consecutive_turns, 0);

    let _ = std::fs::remove_dir_all(&dir);
}

use super::*;

#[tokio::test]
async fn terminal_session_cap_evicts_the_oldest_exited_session() {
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
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        let list = body_json(
            call(
                app.clone(),
                terminal_request("GET", "/api/terminal/sessions", None),
            )
            .await,
        )
        .await;
        let all_exited = list["sessions"]
            .as_array()
            .expect("sessions")
            .iter()
            .all(|row| row["status"] == "exited");
        if all_exited {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "sessions never exited"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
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
    assert_eq!(extra.status(), StatusCode::OK);
    let new_id = body_json(extra).await["id"]
        .as_str()
        .expect("new session id")
        .to_owned();
    let list = body_json(
        call(
            app.clone(),
            terminal_request("GET", "/api/terminal/sessions", None),
        )
        .await,
    )
    .await;
    let sessions = list["sessions"].as_array().expect("sessions");
    assert_eq!(sessions.len(), terminal::MAX_SESSIONS);
    assert!(!sessions.iter().any(|row| row["id"] == ids[0].as_str()));
    assert!(sessions.iter().any(|row| row["id"] == ids[1].as_str()));
    assert!(sessions.iter().any(|row| row["id"] == new_id.as_str()));

    for id in ids.into_iter().skip(1).chain(std::iter::once(new_id)) {
        let deleted = call(
            app.clone(),
            terminal_request("DELETE", &format!("/api/terminal/sessions/{id}"), None),
        )
        .await;
        assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
    }
}

#[tokio::test]
async fn terminal_session_cap_refuses_when_every_session_is_live() {
    let app = terminal_app();
    let command = if cfg!(windows) {
        "Start-Sleep -Seconds 30"
    } else {
        "sleep 30"
    };
    let mut ids = Vec::new();
    for index in 0..terminal::MAX_SESSIONS {
        let response = call(
            app.clone(),
            terminal_request(
                "POST",
                "/api/terminal/sessions",
                Some(json!({ "owner": "agent", "command": command })),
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

fn sleep_command() -> &'static str {
    if cfg!(windows) {
        "Start-Sleep -Seconds 30"
    } else {
        "sleep 30"
    }
}

#[tokio::test]
async fn removing_a_project_kills_its_owned_terminal_sessions() {
    let (state, root, dir) = assistant_store_state(None);
    let id = state.registry.default_scope();
    let created = state
        .terminal
        .create(terminal::session::CreateRequest {
            owner: "agent".to_owned(),
            title: None,
            command: Some(sleep_command().to_owned()),
            cwd: Some(root.clone()),
            scope_id: Some(id.clone()),
            rows: Some(24),
            cols: Some(80),
        })
        .expect("terminal session");
    let session = state.terminal.get(&created.id).expect("live session");

    let response = remove_scope(State(Arc::clone(&state)), AxumPath(id)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(session.is_done(), "project terminal process must be killed");
    assert!(
        state.terminal.get(&created.id).is_none(),
        "project terminal session must leave the registry"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn shutting_down_the_server_kills_owned_terminal_sessions() {
    let dir = std::env::temp_dir().join(format!(
        "fnscope-terminal-shutdown-{}-{}",
        std::process::id(),
        stamp()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let config = workspace::WorkspaceConfig {
        scopes: Vec::new(),
        default_scope: DEFAULT_SCOPE.to_owned(),
        bind: "127.0.0.1:0".parse().expect("valid socket address"),
        invoke_mode: InvokeMode::Simulate,
        watch: false,
        db_path: Some(dir.join("fnscope.db")),
    };
    let server = workspace::WorkspaceServer::start(config)
        .await
        .expect("server");
    let registry = Arc::clone(&server.state.terminal);
    let created = registry
        .create(terminal::session::CreateRequest {
            owner: "agent".to_owned(),
            title: None,
            command: Some(sleep_command().to_owned()),
            cwd: None,
            scope_id: None,
            rows: Some(24),
            cols: Some(80),
        })
        .expect("terminal session");
    let session = registry.get(&created.id).expect("live session");
    server.shutdown().await;
    assert!(
        session.is_done(),
        "shutdown must kill terminal process trees"
    );
    assert!(registry.list().is_empty(), "shutdown must clear sessions");
    let _ = std::fs::remove_dir_all(&dir);
}

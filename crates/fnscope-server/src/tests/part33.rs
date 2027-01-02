//! Code Mode REPL worker and snapshot lifecycle cleanup tests.

use super::*;

#[tokio::test]
async fn session_reset_evicts_repl_workers_and_deletes_snapshots() {
    let (state, root, dir) = assistant_store_state(None);
    let app = build_router(Arc::clone(&state));
    let store = state.registry.store().expect("store");
    let scope_id = state.registry.default_scope();
    let scope = state.registry.scope(&scope_id).expect("scope");
    let session_key = session_scope_key(&scope);
    let session = store
        .get_or_create_assistant_session(&session_key)
        .expect("session");
    store
        .put_repl_snapshot(&session.id, &scope.id, "builtin", r#"{"x":1}"#)
        .expect("builtin snapshot");
    store
        .put_repl_snapshot(
            &format!("mcp:{}", session.id),
            &scope.id,
            "mcp",
            r#"{"y":2}"#,
        )
        .expect("mcp snapshot");
    crate::agent::code_repl::seed_idle_worker_for_test("builtin", &session.id, &scope.id);
    crate::agent::code_repl::seed_idle_worker_for_test("mcp", &session.id, &scope.id);
    assert!(crate::agent::code_repl::has_worker_for_test(
        "builtin",
        &session.id
    ));

    let response = call(
        app,
        Request::builder()
            .method("POST")
            .uri(format!(
                "/api/assistant/session/reset?scopeId={}",
                encode_query(&root)
            ))
            .body(Body::empty())
            .expect("valid reset request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(store.get_repl_snapshot(&session.id).expect("get").is_none());
    assert!(store
        .get_repl_snapshot(&format!("mcp:{}", session.id))
        .expect("get")
        .is_none());
    assert!(!crate::agent::code_repl::has_worker_for_test(
        "builtin",
        &session.id
    ));
    assert!(!crate::agent::code_repl::has_worker_for_test(
        "mcp",
        &session.id
    ));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn watcher_reset_evicts_repl_worker_and_deletes_snapshots() {
    let (state, _root, dir) = assistant_store_state(None);
    let app = build_router(Arc::clone(&state));
    let store = state.registry.store().expect("store");
    let scope_id = state.registry.default_scope();
    let scope = state.registry.scope(&scope_id).expect("scope");
    let session_key = session_scope_key(&scope);
    let owner = watchers::session_owner("wat_repl_cleanup");
    let session = store
        .get_or_create_assistant_session_for_owner(&session_key, &owner)
        .expect("watcher session");
    store
        .put_repl_snapshot(&session.id, &scope.id, "builtin", r#"{"x":1}"#)
        .expect("builtin snapshot");
    store
        .put_repl_snapshot(
            &format!("mcp:{}", session.id),
            &scope.id,
            "mcp",
            r#"{"y":2}"#,
        )
        .expect("mcp snapshot");
    crate::agent::code_repl::seed_idle_worker_for_test("builtin", &session.id, &scope.id);
    assert!(crate::agent::code_repl::has_worker_for_test(
        "builtin",
        &session.id
    ));

    let response = call(
        app,
        Request::builder()
            .method("POST")
            .uri(format!(
                "/api/scopes/{scope_id}/watchers/wat_repl_cleanup/reset"
            ))
            .body(Body::empty())
            .expect("valid reset request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(store
        .get_assistant_session_for_owner(&session_key, &owner)
        .expect("read session")
        .is_none());
    assert!(store.get_repl_snapshot(&session.id).expect("get").is_none());
    assert!(store
        .get_repl_snapshot(&format!("mcp:{}", session.id))
        .expect("get")
        .is_none());
    assert!(!crate::agent::code_repl::has_worker_for_test(
        "builtin",
        &session.id
    ));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn project_removal_evicts_repl_worker_and_deletes_snapshots() {
    let (state, root, dir) = assistant_store_state(None);
    let store = state.registry.store().expect("store");
    let scope_id = state.registry.default_scope();
    let root_key = fnscope_store::canonical_root(std::path::Path::new(&root)).expect("root key");
    let derived_scope = fnscope_store::scope_id_for_root(&root_key);
    store
        .put_repl_snapshot(
            "as_project_cleanup",
            &derived_scope,
            "builtin",
            r#"{"x":1}"#,
        )
        .expect("snapshot");
    crate::agent::code_repl::seed_idle_worker_for_test("builtin", "as_project_cleanup", &scope_id);
    assert!(crate::agent::code_repl::has_worker_for_test(
        "builtin",
        "as_project_cleanup"
    ));

    let response = remove_scope(State(Arc::clone(&state)), AxumPath(scope_id)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(store
        .get_repl_snapshot("as_project_cleanup")
        .expect("get")
        .is_none());
    assert!(!crate::agent::code_repl::has_worker_for_test(
        "builtin",
        "as_project_cleanup"
    ));
    let _ = std::fs::remove_dir_all(&dir);
}

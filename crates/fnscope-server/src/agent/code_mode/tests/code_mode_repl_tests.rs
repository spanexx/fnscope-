use super::*;

#[test]
fn code_mode_repl_keeps_helpers_and_variables_across_calls() {
    let harness = CodeHarness::build("build", "full");
    let first = harness.run("const base = 40;\nfunction addTwo(n) { return n + 2; }\nreturn base;");
    assert!(first.ok, "{}", first.summary);
    assert_eq!(first.data["result"], 40);
    let second = harness.run("return addTwo(base);");
    assert!(second.ok, "{}", second.summary);
    assert_eq!(second.data["result"], 42);
    let snapshot = harness
        .store
        .get_repl_snapshot(&harness.session_id)
        .expect("snapshot")
        .expect("persisted snapshot");
    assert!(snapshot.snapshot_json.contains("\"base\":40"));
    let _ = std::fs::remove_dir_all(&harness.root);
}

#[test]
fn code_mode_repl_preserves_template_file_contents() {
    let harness = CodeHarness::build("build", "full");
    let script = "const content = `line one\nconst inner = 1;\nfunction helper() {\n  let y = 2;\n  return y;\n}\n`;\nawait fnscope.workspace.write_file({ path: 'src/template.txt', content });\nreturn content;";
    let result = harness.run(script);
    assert!(result.ok, "{}", result.summary);
    let written = std::fs::read_to_string(harness.root.join("src/template.txt")).expect("written");
    assert_eq!(
        written,
        "line one\nconst inner = 1;\nfunction helper() {\n  let y = 2;\n  return y;\n}\n"
    );
    let _ = std::fs::remove_dir_all(&harness.root);
}

#[test]
fn code_mode_repl_restores_helpers_after_worker_restart_with_non_finite_globals() {
    let harness = CodeHarness::build("build", "full");
    let first = harness.run(
        "const helper = 41;\nconst nanValue = 0 / 0;\nconst infValue = 1 / 0;\nreturn helper;",
    );
    assert!(first.ok, "{}", first.summary);
    assert_eq!(first.data["result"], 41);
    let snapshot = harness
        .store
        .get_repl_snapshot(&harness.session_id)
        .expect("snapshot")
        .expect("persisted snapshot");
    assert!(snapshot.snapshot_json.contains("\"helper\":41"));
    assert!(!snapshot.snapshot_json.contains("nanValue"));
    assert!(!snapshot.snapshot_json.contains("infValue"));
    crate::agent::code_repl::poison_worker_for_test("builtin", &harness.session_id);
    let second = harness.run("return helper;");
    assert!(second.ok, "{}", second.summary);
    assert_eq!(second.data["result"], 41);
    let _ = std::fs::remove_dir_all(&harness.root);
}

#[test]
fn code_mode_repl_isolates_builtin_and_mcp_workers_for_one_session() {
    let harness = CodeHarness::build("build", "full");
    let headless = CodeTool::new(
        &harness.scope_id,
        harness.root.clone(),
        std::sync::Arc::new(crate::terminal::SessionRegistry::new()),
        std::sync::Arc::clone(&harness.store),
        "build",
        std::sync::Arc::new(MockBridge::new(Vec::<MockResponse>::new())),
        CancelToken::new(),
        CodeContext {
            session_id: harness.session_id.clone(),
            access: "full".to_owned(),
            rescan: None,
            project_scope_id: String::new(),
            headless: true,
            allowed_tools: Vec::new(),
            read_only: false,
        },
    );
    let first = harness.run("const builtinOnly = 1; return builtinOnly;");
    assert!(first.ok, "{}", first.summary);
    let isolated = run_code(&headless, "return typeof builtinOnly;");
    assert!(isolated.ok, "{}", isolated.summary);
    assert_eq!(isolated.data["result"], "undefined");
    let headless_set = run_code(&headless, "const mcpOnly = 2; return mcpOnly;");
    assert!(headless_set.ok, "{}", headless_set.summary);
    let still_isolated = harness.run("return typeof mcpOnly;");
    assert!(still_isolated.ok, "{}", still_isolated.summary);
    assert_eq!(still_isolated.data["result"], "undefined");
    crate::agent::code_repl::evict_session(&harness.session_id);
    let _ = std::fs::remove_dir_all(&harness.root);
}

#[test]
fn code_mode_repl_skips_oversized_snapshots_and_keeps_worker_warm() {
    let harness = CodeHarness::build("build", "full");
    let first = harness.run("const kept = 7; return kept;");
    assert!(first.ok, "{}", first.summary);
    let before = harness
        .store
        .get_repl_snapshot(&harness.session_id)
        .expect("snapshot")
        .expect("persisted snapshot");
    assert!(before.snapshot_json.contains("\"kept\":7"));

    let oversized = fnscope_store::MAX_REPL_SNAPSHOT_BYTES + 1024;
    let script = format!("const huge = 'x'.repeat({oversized}); return typeof huge;");
    let second = harness.run(&script);
    assert!(second.ok, "{}", second.summary);
    assert_eq!(second.data["result"], "string");
    let after = harness
        .store
        .get_repl_snapshot(&harness.session_id)
        .expect("snapshot")
        .expect("previous snapshot kept");
    assert_eq!(
        after.snapshot_json, before.snapshot_json,
        "oversized snapshot must not overwrite the stored row"
    );
    assert!(after.snapshot_json.len() <= fnscope_store::MAX_REPL_SNAPSHOT_BYTES);

    let third = harness.run("return kept;");
    assert!(third.ok, "{}", third.summary);
    assert_eq!(third.data["result"], 7);
    crate::agent::code_repl::evict_session(&harness.session_id);
    let _ = std::fs::remove_dir_all(&harness.root);
}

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

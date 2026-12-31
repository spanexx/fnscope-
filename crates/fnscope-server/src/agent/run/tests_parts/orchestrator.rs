use super::*;

#[test]
pub(super) fn orchestrator_registry_exposes_question_tool_to_discovery() {
    let root = temp_root();
    let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
    let terminal = Arc::new(crate::terminal::SessionRegistry::new());
    let ui: Arc<dyn UiBridgeTransport> = Arc::new(MockBridge::new(Vec::<MockResponse>::new()));
    let cancel = fnscope_agent::CancelToken::new();
    let orchestrator = crate::agent::orchestrator_tools::OrchestratorTools {
        store: Arc::clone(&store),
        project_scope_id: root.to_string_lossy().into_owned(),
        session_id: "as_test".to_owned(),
        turn_id: None,
        scope_id: "s2".to_owned(),
        subagent: None,
    };
    let registry = build_registry_with_orchestrator(
        "s2",
        &root,
        &terminal,
        &store,
        "build",
        "code",
        false,
        None,
        ui,
        &cancel,
        Some(orchestrator),
    );
    assert!(registry.contains("question.ask"));
    assert!(registry.contains("wait.for"));
    let _ = std::fs::remove_dir_all(root);
}

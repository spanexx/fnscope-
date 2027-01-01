use crate::agent::opencode::OpencodeManager;
use crate::agent::process::hide_console;
use crate::agent::run::AgentTurnResult;
use crate::agent::trace::Tracer;
use fnscope_agent::AgentEvent;
use fnscope_store::Store;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use super::core::*;
use super::details::*;
use super::helpers::*;
use super::runtime::*;

/// Builds an `AgentEvent` payload snapshot for tests and adapters.
pub fn event_payload(event: &AgentEvent) -> Value {
    event.payload()
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use fnscope_store::Store;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let count = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root = env::temp_dir().join(format!(
            "fnscope-engine-{label}-{}-{nanos}-{count}",
            std::process::id()
        ));
        fs::create_dir_all(&root).expect("temp dir");
        root
    }

    fn registry_with_engines(root: &Path) -> EngineRegistry {
        let engines_dir = root.join("engines");
        fs::create_dir_all(&engines_dir).expect("engines dir");
        EngineRegistry::new(Arc::new(OpencodeManager::from_env()), engines_dir)
    }

    #[test]
    fn preference_normalization_accepts_external_ids() {
        assert_eq!(normalize_preference("auto"), "auto");
        assert_eq!(normalize_preference(" Builtin "), "builtin");
        assert_eq!(normalize_preference("OPENCODE"), "opencode");
        assert_eq!(normalize_preference("codex"), "codex");
        assert_eq!(normalize_preference("claude-code_2"), "claude-code_2");
        assert_eq!(normalize_preference("Bad Id!"), "auto");
        assert_eq!(normalize_preference(""), "auto");
        let long = "a".repeat(65);
        assert_eq!(normalize_preference(&long), "auto");
    }

    #[test]
    fn manifests_load_and_reserved_or_malformed_entries_are_ignored() {
        let root = temp_dir("manifests");
        let engines = root.join("engines");
        fs::create_dir_all(&engines).expect("engines");
        fs::write(
            engines.join("codex.json"),
            json!({
                "id": "codex",
                "name": "Codex CLI",
                "version": "0.1.0",
                "command": "sh",
                "args": ["-c", "true"],
                "protocol": "fnscope-agent-v1",
                "capabilities": { "streaming": true, "permissions": false }
            })
            .to_string(),
        )
        .expect("write codex");
        fs::write(
            engines.join("bad-id.json"),
            json!({ "id": "opencode", "name": "Fake", "command": "sh" }).to_string(),
        )
        .expect("write reserved");
        fs::write(engines.join("broken.json"), "{not json").expect("write broken");
        let registry = EngineRegistry::new(Arc::new(OpencodeManager::from_env()), engines.clone());
        let list = registry.list();
        let ids: Vec<&str> = list
            .engines
            .iter()
            .map(|engine| engine.id.as_str())
            .collect();
        assert_eq!(ids, vec!["builtin", "opencode", "codex"]);
        let builtin = list
            .engines
            .iter()
            .find(|engine| engine.id == "builtin")
            .expect("builtin descriptor");
        assert!(builtin.capabilities.subagents);
        assert!(builtin.capabilities.images);
        let opencode = list
            .engines
            .iter()
            .find(|engine| engine.id == "opencode")
            .expect("opencode descriptor");
        assert!(opencode.capabilities.subagents);
        assert!(!opencode.capabilities.images);
        let codex = list
            .engines
            .iter()
            .find(|engine| engine.id == "codex")
            .expect("codex descriptor");
        assert_eq!(codex.name, "Codex CLI");
        assert_eq!(codex.source, "external");
        assert!(codex.available, "sh resolves on PATH");
        assert!(codex.capabilities.streaming);
        assert!(!codex.capabilities.permissions);

        // Refresh picks up newly added manifests without a restart.
        fs::write(
            engines.join("claude.json"),
            json!({ "id": "claude", "name": "Claude Code", "command": "sh" }).to_string(),
        )
        .expect("write claude");
        registry.refresh_manifests();
        assert!(registry.external("claude").is_some());
        assert_eq!(registry.active_id(), {
            // No external preference yet: auto selects OpenCode when available, else builtin.
            if registry.opencode().status().available {
                "opencode".to_owned()
            } else {
                "builtin".to_owned()
            }
        });
        registry.apply_preference("claude");
        assert_eq!(registry.preference(), "claude");
        assert_eq!(registry.active_id(), "claude");
        let active: Vec<String> = registry
            .descriptors()
            .into_iter()
            .filter(|engine| engine.active)
            .map(|engine| engine.id)
            .collect();
        assert_eq!(active, vec!["claude".to_owned()]);
    }

    #[cfg(unix)]
    #[test]
    fn external_adapter_turn_streams_events_session_and_final() {
        let root = temp_dir("external-adapter");
        let engines = root.join("engines");
        fs::create_dir_all(&engines).expect("engines");
        let script = root.join("adapter.sh");
        fs::write(
            &script,
            r#"#!/bin/sh
echo started > /tmp/adapter_started.txt
read line
case "$line" in
  *'"system":"You are fnscope'*'Mode: build'*) ;;
  *) printf '%s\n' '{"type":"error","message":"missing native system guidance"}'; exit 0;;
esac
case "$line" in
  *'"toolTransport":"mcp"'*) ;;
  *) printf '%s\n' '{"type":"error","message":"missing tool transport"}'; exit 0;;
esac
case "$line" in
  *'"allowedTools":[]'*) ;;
  *) printf '%s\n' '{"type":"error","message":"missing allowedTools"}'; exit 0;;
esac
case "$line" in
  *'"image":null'*) ;;
  *) printf '%s\n' '{"type":"error","message":"missing image field"}'; exit 0;;
esac
case "$line" in
  *'"parentActionId":null'*'"parentSessionId":null'*'"readOnly":false'*) ;;
  *) printf '%s\n' '{"type":"error","message":"missing watcher policy fields"}'; exit 0;;
esac
printf '%s\n' '{"type":"trace","stage":"adapter.start","message":"adapter saw turn"}'
printf '%s\n' '{"type":"session","id":"thread_42"}'
printf '%s\n' '{"type":"event","event":{"kind":"ThoughtDelta","payload":{"step":1,"text":"Think"}}}'
printf '%s\n' '{"type":"event","event":{"kind":"ThoughtCompleted","payload":{"step":1,"durationMs":5,"summary":"Think","fullText":"Think hard"}}}'
printf '%s\n' '{"type":"event","event":{"kind":"ActionProposed","callId":"call-1","payload":{"callId":"call-1","tool":"fnscope_workspace_read_file","argsPreview":"{}","risk":"unknown"}}}'
printf '%s\n' '{"type":"event","event":{"kind":"Observation","callId":"call-1","payload":{"callId":"call-1","ok":true,"summary":"read","simulated":false}}}'
printf '%s\n' '{"type":"final","content":"external done"}'
"#,
        )
        .expect("write adapter");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut permissions = fs::metadata(&script).expect("meta").permissions();
            permissions.set_mode(0o755);
            fs::set_permissions(&script, permissions).expect("chmod");
        }
        fs::write(
            engines.join("mock.json"),
            json!({
                "id": "mock",
                "name": "Mock Agent",
                "command": script.to_string_lossy(),
                "args": [],
                "protocol": "fnscope-agent-v1"
            })
            .to_string(),
        )
        .expect("write manifest");
        let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
        let session = store
            .get_or_create_assistant_session(&root.to_string_lossy())
            .expect("session");
        let placeholder = store
            .append_assistant_message(&session.id, "assistant", "", "streaming", None, None)
            .expect("placeholder");
        let registry = EngineRegistry::new(Arc::new(OpencodeManager::from_env()), engines.clone());
        let engine = registry.external("mock").expect("manifest");
        let result = run_external_turn(
            &registry,
            ExternalTurnInput {
                store: Arc::clone(&store),
                session_id: session.id.clone(),
                assistant_seq: placeholder.seq,
                project_scope_id: "project-test".to_owned(),
                mcp_base_url: "http://127.0.0.1:9999".to_owned(),
                root: root.clone(),
                mode: "build".to_owned(),
                access: "full".to_owned(),
                question: "do it".to_owned(),
                context: String::new(),
                image: None,
                cancel: fnscope_agent::CancelToken::new(),
                tool_transport: None,
                engine: &engine,
                read_only: false,
                allowed_tools: Vec::new(),
                watcher_id: None,
                parent_session_id: None,
                parent_action_id: None,
                rescan: None,
            },
        )
        .expect("external turn");
        assert_eq!(result.status, "complete");
        assert_eq!(result.answer, "external done");
        assert_eq!(result.reason, "final");
        assert_eq!(
            store
                .engine_session_id("mock", &session.id)
                .expect("binding"),
            Some("thread_42".to_owned())
        );
        let events = store
            .list_agent_events(&session.id, &result.scope_id, 0)
            .expect("events");
        let kinds: Vec<&str> = events.iter().map(|event| event.kind.as_str()).collect();
        assert!(kinds.contains(&"ScopeOpened"));
        assert!(kinds.contains(&"ThoughtDelta"));
        assert!(kinds.contains(&"ActionProposed"));
        assert!(kinds.contains(&"Observation"));
        assert!(kinds.contains(&"FinalReply"));
        assert!(kinds.contains(&"ScopeSealed"));
        let traces = store
            .list_agent_traces(&session.id, &result.scope_id, 0)
            .expect("traces");
        assert!(traces.iter().any(|trace| trace.stage == "adapter.start"));
        assert!(traces.iter().any(|trace| trace.stage == "session.bind"));
        assert!(traces
            .iter()
            .any(|trace| trace.stage == "turn.start" && trace.message.contains("runtime=mock")));
        assert!(registry.active_tracer("project-test").is_none());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn active_tracer_registry_is_per_project_scope() {
        let root = temp_dir("active-tracer");
        let registry = registry_with_engines(&root);
        let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
        let session = store
            .get_or_create_assistant_session(&root.to_string_lossy())
            .expect("session");
        store
            .open_agent_scope("s1", &session.id, 1, None, "build", "Execution Scope")
            .expect("scope");
        let tracer = Arc::new(Tracer::new(
            Arc::clone(&store),
            session.id.clone(),
            "s1",
            None,
        ));
        registry.set_active_tracer("project-a", Arc::clone(&tracer));
        assert!(registry.active_tracer("project-a").is_some());
        assert!(registry.active_tracer("project-b").is_none());
        registry.clear_active_tracer("project-a");
        assert!(registry.active_tracer("project-a").is_none());
        let _ = fs::remove_dir_all(&root);
    }
}

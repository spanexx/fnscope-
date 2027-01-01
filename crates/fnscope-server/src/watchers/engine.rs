//! Engine adapter seam for one bounded read-only watcher turn.

use super::types::{WatcherEngine, WatcherWakeDeps};
use crate::agent::engine::ExternalTurnInput;
use crate::workspace::ScopeConfig;
use fnscope_store::WatcherProfile;
use std::path::PathBuf;
use std::sync::Arc;

/// Clears the live stream turn binding when a watcher turn finishes.
pub(super) struct ScopeTurnBinding {
    session_id: String,
    scope_id: String,
}

impl Drop for ScopeTurnBinding {
    fn drop(&mut self) {
        crate::agent::stream::unbind_scope_turn(&self.session_id, &self.scope_id);
    }
}

/// Binds one watcher turn to its archived messages and live stream frames.
pub(super) fn bind_turn_scope(
    deps: &WatcherWakeDeps,
    session_id: &str,
    user_seq: i64,
    assistant_seq: i64,
) -> Option<ScopeTurnBinding> {
    let turn_id = deps.turn_id.as_deref()?;
    let scope_id = format!("s{assistant_seq}");
    let _ = deps
        .store
        .bind_turn(turn_id, session_id, user_seq, assistant_seq, &scope_id);
    crate::agent::stream::bind_scope_turn(session_id, &scope_id, turn_id);
    Some(ScopeTurnBinding {
        session_id: session_id.to_owned(),
        scope_id,
    })
}

/// Inputs for one bounded read-only watcher engine turn.
pub(super) struct WatcherEngineTurnInput {
    pub(super) session_id: String,
    pub(super) assistant_seq: i64,
    pub(super) question: String,
    pub(super) system: String,
    pub(super) standing: String,
    pub(super) history: Vec<crate::assistant::AssistantMessage>,
    pub(super) context: String,
    pub(super) allowed_tools: Vec<String>,
}

/// Executes one bounded read-only watcher turn on the resolved watcher engine.
pub(super) fn run_watcher_engine(
    deps: &WatcherWakeDeps,
    scope: &ScopeConfig,
    profile: &WatcherProfile,
    root: &str,
    input: WatcherEngineTurnInput,
) -> anyhow::Result<crate::agent::run::AgentTurnResult> {
    let run_root = fnscope_store::canonical_root(&scope.scan_root).unwrap_or_default();
    let run_scope = format!("watcher:{}:s{}", profile.id, input.assistant_seq);
    let cancel = deps.cancel.clone();
    if !run_root.is_empty() {
        deps.runs.register(&run_root, &run_scope, cancel.clone());
    }
    let ran = match &deps.engine {
        WatcherEngine::Builtin { backend } => {
            let input = crate::agent::run::TurnInput {
                store: Arc::clone(&deps.store),
                session_id: input.session_id,
                assistant_seq: input.assistant_seq,
                scan_root: scope.scan_root.clone(),
                terminal: Arc::clone(&deps.terminal),
                mode: "plan".to_owned(),
                access: "limited".to_owned(),
                allowed_tools: input.allowed_tools,
                read_only: true,
                tool_mode: "code".to_owned(),
                backend: Arc::clone(backend),
                system: format!("{}\n\n{}", input.system, input.standing),
                history: input.history,
                context: input.context,
                question: input.question,
                image: None,
                cancel: cancel.clone(),
                rescan: Some(Arc::clone(&deps.rescan)),
                project_scope_id: scope.id.clone(),
            };
            crate::agent::run::run_turn_with_ui(input, deps.ui.clone())
        }
        WatcherEngine::External {
            registry,
            engine_id,
        } => {
            let Some(engine) = registry.external(engine_id) else {
                if !run_root.is_empty() {
                    deps.runs.end(&run_root, &run_scope, &cancel);
                }
                return Err(anyhow::anyhow!(
                    "watcher engine `{engine_id}` is not registered"
                ));
            };
            let input = ExternalTurnInput {
                store: Arc::clone(&deps.store),
                session_id: input.session_id,
                assistant_seq: input.assistant_seq,
                project_scope_id: scope.id.clone(),
                mcp_base_url: deps.mcp_base_url.clone(),
                root: PathBuf::from(root),
                mode: "plan".to_owned(),
                access: "limited".to_owned(),
                question: input.question,
                context: format!("{}\n\n{}", input.context, input.standing),
                image: None,
                cancel: cancel.clone(),
                tool_transport: None,
                engine: &engine,
                read_only: true,
                allowed_tools: input.allowed_tools,
                watcher_id: Some(profile.id.clone()),
                parent_session_id: None,
                parent_action_id: None,
                rescan: Some(Arc::clone(&deps.rescan)),
            };
            crate::agent::engine::run_external_turn(registry, input)
        }
        WatcherEngine::Opencode {
            manager,
            provider,
            thinking,
        } => {
            let input = crate::agent::opencode::OpencodeTurnInput {
                store: Arc::clone(&deps.store),
                session_id: input.session_id,
                assistant_seq: input.assistant_seq,
                project_scope_id: scope.id.clone(),
                mcp_base_url: deps.mcp_base_url.clone(),
                root: PathBuf::from(root),
                mode: "plan".to_owned(),
                access: "limited".to_owned(),
                question: input.question,
                context: format!("{}\n\n{}", input.context, input.standing),
                provider: provider.clone(),
                thinking: thinking.clone(),
                watcher_id: Some(profile.id.clone()),
                allowed_tools: input.allowed_tools,
                read_only: true,
                cancel: cancel.clone(),
                rescan: Arc::clone(&deps.rescan),
                retry_on_transport_failure: false,
            };
            crate::agent::opencode::run_turn(manager, input)
        }
    };
    if !run_root.is_empty() {
        deps.runs.end(&run_root, &run_scope, &cancel);
    }
    ran
}

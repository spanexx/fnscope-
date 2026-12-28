//! Bounded read-only watcher wake and direct-chat entry points.

use super::checks::{run_checks, verdict_for};
use super::context::{build_watcher_context, failed_turn_verdict, watcher_question};
use super::engine::{bind_turn_scope, run_watcher_engine, WatcherEngineTurnInput};
use super::instructions::{
    chat_standing_instructions, resolve_allowed_tools, session_owner, standing_instructions,
};
use super::persistence::persist_verdict;
use super::types::{WatcherRun, WatcherTrigger, WatcherWakeDeps};
use super::verdict::{auto_verdict_history, parse_verdict, previous_auto_next_prompt};
use crate::assistant_memory;
use crate::workspace::ScopeConfig;
use fnscope_store::{AgentSession, WatcherProfile};
use std::path::Path;

/// Runs deterministic checks and one bounded read-only turn in the watcher session.
pub fn wake_watcher(
    deps: &WatcherWakeDeps,
    scope: &ScopeConfig,
    profile: &WatcherProfile,
    trigger: WatcherTrigger,
) -> anyhow::Result<WatcherRun> {
    let Some(root) = scope.project_root.as_deref() else {
        anyhow::bail!("watchers require a stored project scope");
    };
    let root_path = Path::new(root);
    let manual = matches!(&trigger, WatcherTrigger::Manual);
    // Deterministic checks always run first and spend zero tokens.
    let deterministic_findings = run_checks(&deps.store, root_path, profile)?;
    let deterministic = verdict_for(profile, &deterministic_findings);
    let question = watcher_question(&trigger);
    let context = build_watcher_context(
        &deps.store,
        scope,
        root_path,
        profile,
        &trigger,
        &deterministic_findings,
    );
    let session_key = crate::session_scope_key(scope);
    let owner = session_owner(&profile.id);
    let session = deps
        .store
        .get_or_create_assistant_session_for_owner_with_defaults(
            &session_key,
            &owner,
            deps.token_ceiling,
            &deps.compaction_mode,
        )?;
    let user = deps.store.append_assistant_message(
        &session.id,
        "user",
        &question,
        "complete",
        None,
        None,
    )?;
    let placeholder = deps.store.append_assistant_message(
        &session.id,
        "assistant",
        "",
        "streaming",
        None,
        Some(&user.id),
    )?;
    // Automatic wake turns are watcher-authored, so both rows carry the owner stamp.
    deps.store
        .set_assistant_origin(&session.id, user.seq, Some(&owner))?;
    deps.store
        .set_assistant_origin(&session.id, placeholder.seq, Some(&owner))?;
    let _turn_scope = bind_turn_scope(deps, &session.id, user.seq, placeholder.seq);
    let messages = deps
        .store
        .list_assistant_messages(&session.id, crate::MAX_SESSION_MESSAGES)?;
    let automatic_wake = !matches!(trigger, WatcherTrigger::HumanChat { .. });
    let previous_auto_prompt =
        if matches!(trigger, WatcherTrigger::FinalSeal { .. }) && profile.mode == "auto_continue" {
            previous_auto_next_prompt(&messages, &owner)
        } else {
            None
        };
    let verdict_history = if automatic_wake {
        auto_verdict_history(&messages, &owner)
    } else {
        messages.clone()
    };
    let ceiling = session.token_ceiling.max(1) as usize;
    let layers = assistant_memory::build_layers(
        &session,
        &verdict_history,
        &session.culture_notes,
        &[],
        &context,
        &[],
        None,
        &question,
        user.seq,
        ceiling,
    );
    // Standing instructions live in the ambient system slot, stable across turns.
    let standing = standing_instructions(profile);
    let now = chrono::Utc::now().to_rfc3339();
    let agent_session = deps.store.register_agent_session(&AgentSession {
        id: String::new(),
        project_scope_id: scope.id.clone(),
        session_kind: "watcher".to_owned(),
        parent_session_id: None,
        parent_action_id: None,
        owner_key: Some(owner),
        engine_id: deps.engine.engine_id().to_owned(),
        external_session_id: None,
        event_scope_id: format!("s{}", placeholder.seq),
        label: profile.name.clone(),
        interaction_mode: "supervised".to_owned(),
        model: deps.model.clone(),
        thinking: deps.thinking.clone(),
        status: "running".to_owned(),
        created_at: now.clone(),
        updated_at: now,
    })?;
    let allowed_tools = resolve_allowed_tools(profile);
    let ran = run_watcher_engine(
        deps,
        scope,
        profile,
        root,
        WatcherEngineTurnInput {
            session_id: session.id.clone(),
            assistant_seq: placeholder.seq,
            question: question.clone(),
            system: layers.system,
            standing,
            history: layers.history,
            context,
            allowed_tools,
        },
    );
    let result = match ran {
        Ok(result) => result,
        Err(error) => {
            let _ = deps.store.update_agent_session(
                &scope.id,
                &agent_session.id,
                Some("failed"),
                None,
                None,
                None,
            );
            let text = format!("watcher turn failed: {error}");
            let _ = deps.store.update_assistant_message(
                &session.id,
                placeholder.seq,
                "interrupted",
                Some(&text),
                None,
            );
            let parsed = failed_turn_verdict("error", &text);
            return persist_verdict(
                &deps.store,
                scope,
                profile,
                &deterministic,
                &parsed,
                None,
                Some(&agent_session.id),
                manual,
            );
        }
    };
    let session_status = match result.reason {
        "final" => "completed",
        "cancelled" => "cancelled",
        _ => "failed",
    };
    deps.store.update_agent_session(
        &scope.id,
        &agent_session.id,
        Some(session_status),
        None,
        None,
        None,
    )?;
    let parsed = if result.reason == "final" {
        if result.wrote {
            failed_turn_verdict(
                "read_only_violation",
                "The watcher engine reported a workspace write during a read-only turn; its verdict was refused.",
            )
        } else {
            parse_verdict(&result.answer, profile)
        }
    } else {
        failed_turn_verdict(
            result.reason,
            &format!(
                "The watcher model turn sealed with reason `{}` instead of final; no verdict was accepted.",
                result.reason
            ),
        )
    };
    persist_verdict(
        &deps.store,
        scope,
        profile,
        &deterministic,
        &parsed,
        previous_auto_prompt.as_deref(),
        Some(&agent_session.id),
        manual,
    )
}

/// Runs one bounded read-only human chat turn in the watcher's own session.
///
/// Chat rows stay unstamped (human-initiated); no verdict is parsed, no finding is
/// stored and the watcher's scope state is left untouched.
/// Runs one bounded read-only human chat turn in the watcher's own session.
///
/// Chat rows stay unstamped (human-initiated); no verdict is parsed, no finding is
/// stored and the watcher's scope state is left untouched.
pub fn chat_watcher(
    deps: &WatcherWakeDeps,
    scope: &ScopeConfig,
    profile: &WatcherProfile,
    message: &str,
) -> anyhow::Result<String> {
    let Some(root) = scope.project_root.as_deref() else {
        anyhow::bail!("watchers require a stored project scope");
    };
    let root_path = Path::new(root);
    let deterministic_findings = run_checks(&deps.store, root_path, profile)?;
    let trigger = WatcherTrigger::HumanChat {
        message: message.to_owned(),
    };
    let context = build_watcher_context(
        &deps.store,
        scope,
        root_path,
        profile,
        &trigger,
        &deterministic_findings,
    );
    let session_key = crate::session_scope_key(scope);
    let owner = session_owner(&profile.id);
    let session = deps
        .store
        .get_or_create_assistant_session_for_owner_with_defaults(
            &session_key,
            &owner,
            deps.token_ceiling,
            &deps.compaction_mode,
        )?;
    let user = deps.store.append_assistant_message(
        &session.id,
        "user",
        message,
        "complete",
        None,
        None,
    )?;
    let placeholder = deps.store.append_assistant_message(
        &session.id,
        "assistant",
        "",
        "streaming",
        None,
        Some(&user.id),
    )?;
    let _turn_scope = bind_turn_scope(deps, &session.id, user.seq, placeholder.seq);
    let messages = deps
        .store
        .list_assistant_messages(&session.id, crate::MAX_SESSION_MESSAGES)?;
    let ceiling = session.token_ceiling.max(1) as usize;
    let layers = assistant_memory::build_layers(
        &session,
        &messages,
        &session.culture_notes,
        &[],
        &context,
        &[],
        None,
        message,
        user.seq,
        ceiling,
    );
    let standing = chat_standing_instructions(profile);
    let now = chrono::Utc::now().to_rfc3339();
    let agent_session = deps.store.register_agent_session(&AgentSession {
        id: String::new(),
        project_scope_id: scope.id.clone(),
        session_kind: "watcher".to_owned(),
        parent_session_id: None,
        parent_action_id: None,
        owner_key: Some(owner),
        engine_id: deps.engine.engine_id().to_owned(),
        external_session_id: None,
        event_scope_id: format!("s{}", placeholder.seq),
        label: profile.name.clone(),
        interaction_mode: "supervised".to_owned(),
        model: deps.model.clone(),
        thinking: deps.thinking.clone(),
        status: "running".to_owned(),
        created_at: now.clone(),
        updated_at: now,
    })?;
    let ran = run_watcher_engine(
        deps,
        scope,
        profile,
        root,
        WatcherEngineTurnInput {
            session_id: session.id.clone(),
            assistant_seq: placeholder.seq,
            question: message.to_owned(),
            system: layers.system,
            standing,
            history: layers.history,
            context,
            allowed_tools: resolve_allowed_tools(profile),
        },
    );
    let result = match ran {
        Ok(result) => result,
        Err(error) => {
            let _ = deps.store.update_agent_session(
                &scope.id,
                &agent_session.id,
                Some("failed"),
                None,
                None,
                None,
            );
            let text = format!("watcher chat turn failed: {error}");
            let _ = deps.store.update_assistant_message(
                &session.id,
                placeholder.seq,
                "interrupted",
                Some(&text),
                None,
            );
            return Err(anyhow::anyhow!(text));
        }
    };
    let session_status = match result.reason {
        "final" => "completed",
        "cancelled" => "cancelled",
        _ => "failed",
    };
    deps.store.update_agent_session(
        &scope.id,
        &agent_session.id,
        Some(session_status),
        None,
        None,
        None,
    )?;
    if result.reason != "final" {
        return Err(anyhow::anyhow!(
            "watcher chat turn ended with `{}` instead of final",
            result.reason
        ));
    }
    if result.wrote {
        let text = "The watcher engine reported a workspace write during a read-only chat turn; its reply was refused.";
        let _ = deps.store.update_assistant_message(
            &session.id,
            placeholder.seq,
            "interrupted",
            Some(text),
            None,
        );
        deps.store.update_agent_session(
            &scope.id,
            &agent_session.id,
            Some("failed"),
            None,
            None,
            None,
        )?;
        return Err(anyhow::anyhow!(text));
    }
    Ok(result.answer)
}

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
use super::extras::*;
use super::helpers::*;

/// Kills an adapter process, escalating only if it ignores a bounded wait.
pub(super) fn kill_adapter(child: &mut Child) {
    let _ = child.kill();
    let deadline = Instant::now() + ADAPTER_EXIT_GRACE;
    while Instant::now() < deadline {
        if let Ok(Some(_)) = child.try_wait() {
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let _ = child.wait();
}

/// Runs one turn through an external NDJSON engine adapter.
pub fn run_external_turn(
    registry: &EngineRegistry,
    input: ExternalTurnInput<'_>,
) -> anyhow::Result<AgentTurnResult> {
    let engine = input.engine;
    let engine_id = engine.manifest.id.clone();
    let started = Instant::now();
    let scope_id = format!("s{}", input.assistant_seq);
    input.store.open_agent_scope(
        &scope_id,
        &input.session_id,
        input.assistant_seq,
        None,
        &input.mode,
        "Execution Scope",
    )?;
    let trace_path = external_trace_path(&engine_id, &input.project_scope_id);
    if let Some(parent) = trace_path.parent() {
        let _ = fs::create_dir_all(parent);
        let _ = fnscope_agent::temp_owner::write_owner(parent);
    }
    let _spill_guard = fnscope_agent::spill::TurnScopeGuard::new(&scope_id);
    let tracer = Arc::new(Tracer::new(
        Arc::clone(&input.store),
        input.session_id.clone(),
        scope_id.clone(),
        Some(trace_path),
    ));
    tracer.record(
        "turn.start",
        format!(
            "runtime={engine_id} session={} project={} mode={} access={}",
            input.session_id, input.project_scope_id, input.mode, input.access
        ),
        Some(json!({
            "runtime": engine_id,
            "engineId": engine_id,
            "source": "external",
            "assistantSessionId": input.session_id,
            "projectScopeId": input.project_scope_id,
            "assistantSeq": input.assistant_seq,
            "root": input.root.to_string_lossy(),
            "mcpBaseUrl": input.mcp_base_url,
            "questionChars": input.question.chars().count(),
            "contextChars": input.context.chars().count(),
        })),
    );
    registry.set_active_tracer(&input.project_scope_id, Arc::clone(&tracer));
    let mut wrote = false;
    let emitted_open = emit_raw(
        &input.store,
        &tracer,
        &input.session_id,
        &scope_id,
        "ScopeOpened",
        None,
        &json!({
            "scopeId": scope_id,
            "assistantSeq": input.assistant_seq,
            "mode": input.mode,
            "title": "Execution Scope",
        }),
        &mut wrote,
    );
    if let Err(error) = emitted_open {
        registry.clear_active_tracer(&input.project_scope_id);
        return Err(error);
    }

    let outcome = drive_external_adapter(&engine_id, engine, &input, &tracer, &mut wrote);
    registry.clear_active_tracer(&input.project_scope_id);
    let (reason, answer) = match outcome {
        Ok((reason, answer)) => {
            tracer.record(
                "turn.finish",
                format!("reason={reason} answerChars={}", answer.chars().count()),
                None,
            );
            (reason, answer)
        }
        Err(error) => {
            tracer.record(
                "turn.error",
                clip(&error.to_string(), 600),
                Some(json!({ "error": error.to_string() })),
            );
            (
                "error",
                format!("Agent engine `{engine_id}` failed: {error}"),
            )
        }
    };
    let status = if reason == "final" {
        "complete"
    } else {
        "interrupted"
    };
    // Adapters may have mutated files through native tools; sync before sealing.
    if wrote {
        if let Some(rescan) = input.rescan.as_ref() {
            let _ = rescan.rescan(&input.project_scope_id, "agent");
        }
    }
    input.store.update_assistant_message(
        &input.session_id,
        input.assistant_seq,
        status,
        Some(&answer),
        None,
    )?;
    input.store.set_assistant_message_meta(
        &input.session_id,
        input.assistant_seq,
        Some(&engine_id),
        None,
        Some(started.elapsed().as_millis() as i64),
    )?;
    emit_raw(
        &input.store,
        &tracer,
        &input.session_id,
        &scope_id,
        "ScopeSealed",
        None,
        &json!({ "reason": reason }),
        &mut wrote,
    )?;
    input
        .store
        .seal_agent_scope(&input.session_id, &scope_id, "sealed", reason)?;
    tracer.record(
        "turn.seal",
        format!("status={status} reason={reason} wrote={wrote}"),
        None,
    );
    Ok(AgentTurnResult {
        scope_id,
        answer,
        status: status.to_owned(),
        reason: match reason {
            "final" => "final",
            "cancelled" => "cancelled",
            "step_limit" => "step_limit",
            _ => "error",
        },
        wrote,
        model: Some(engine_id),
        usage: None,
        duration_ms: started.elapsed().as_millis() as i64,
    })
}

/// Clips one text value for a trace message.
pub(super) fn clip(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        text.to_owned()
    } else {
        format!(
            "{}…",
            text.chars()
                .take(limit.saturating_sub(1))
                .collect::<String>()
        )
    }
}

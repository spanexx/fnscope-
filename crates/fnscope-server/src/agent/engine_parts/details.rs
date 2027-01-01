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
use super::extras::*;
use super::helpers::*;
use super::runtime::*;

/// Spawns the adapter, sends the turn request and maps its NDJSON output.
pub(super) fn drive_external_adapter(
    engine_id: &str,
    engine: &ExternalEngine,
    input: &ExternalTurnInput<'_>,
    tracer: &Tracer,
    wrote: &mut bool,
) -> anyhow::Result<(&'static str, String)> {
    let program = engine.resolved.clone().ok_or_else(|| {
        anyhow::anyhow!("engine command `{}` was not found", engine.manifest.command)
    })?;
    let scope_id = format!("s{}", input.assistant_seq);
    let mcp_url = match input
        .watcher_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
    {
        Some(watcher_id) => format!(
            "{}/api/scopes/{}/agent/mcp?watcher={}",
            input.mcp_base_url.trim_end_matches('/'),
            input.project_scope_id,
            watcher_id
        ),
        None => format!(
            "{}/api/scopes/{}/agent/mcp",
            input.mcp_base_url.trim_end_matches('/'),
            input.project_scope_id
        ),
    };
    let tool_transport = input
        .tool_transport
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("mcp");
    let mut command = Command::new(&program);
    command
        .args(&engine.manifest.args)
        .current_dir(&input.root)
        .env("FNSCOPE_ENGINE_ID", engine_id)
        .env("FNSCOPE_PROJECT_ROOT", &input.root)
        .env("FNSCOPE_MCP_URL", &mcp_url)
        .env("FNSCOPE_TOOL_TRANSPORT", tool_transport)
        .env(
            "FNSCOPE_CLI_COMMAND",
            env::var("FNSCOPE_CLI_COMMAND").unwrap_or_else(|_| "fnscope".to_owned()),
        )
        .env("FNSCOPE_ASSISTANT_SESSION_ID", &input.session_id)
        .env("FNSCOPE_EXECUTION_SCOPE_ID", &scope_id)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    hide_console(&mut command);
    let mut child = command.spawn().map_err(|error| {
        anyhow::anyhow!("could not start adapter `{}`: {error}", program.display())
    })?;
    tracer.record(
        "engine.spawn",
        format!("spawned pid {} ({})", child.id(), program.display()),
        None,
    );
    let stderr = child.stderr.take();
    let stderr_handle = std::thread::spawn(move || {
        let mut tail = Vec::new();
        if let Some(stderr) = stderr {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                tail.push(line);
                if tail.len() > 40 {
                    tail.remove(0);
                }
            }
        }
        tail.join("\n")
    });
    let subagent_mode = if engine.manifest.capabilities.subagents {
        crate::agent::guidance::SubagentMode::Native
    } else {
        crate::agent::guidance::SubagentMode::None
    };
    let request = json!({
        "type": "turn",
        "protocol": EXTERNAL_PROTOCOL,
        "engineId": engine_id,
        "assistantSessionId": input.session_id,
        "assistantSeq": input.assistant_seq,
        "engineScopeId": scope_id,
        "projectScopeId": input.project_scope_id,
        "question": input.question,
        "context": input.context,
        "image": input.image,
        "system": crate::agent::guidance::native_guidance_for_engine(
            &input.mode,
            subagent_mode,
            crate::agent::guidance::ToolMode::from_setting(tool_transport),
        ),
        "mode": input.mode,
        "access": input.access,
        "root": input.root.to_string_lossy(),
        "mcpUrl": mcp_url,
        "toolTransport": tool_transport,
        "cliCommand": env::var("FNSCOPE_CLI_COMMAND").unwrap_or_else(|_| "fnscope".to_owned()),
        "readOnly": input.read_only,
        "allowedTools": input.allowed_tools,
        "parentSessionId": input.parent_session_id,
        "parentActionId": input.parent_action_id,
    });
    if let Some(mut stdin) = child.stdin.take() {
        let line = format!("{}\n", request);
        if let Err(error) = stdin.write_all(line.as_bytes()).and_then(|_| stdin.flush()) {
            tracer.record("engine.stdin_failed", error.to_string(), None);
        }
        // Dropping stdin after the request lets one-shot adapters finish reading.
    }
    let stdout = child.stdout.take();
    let (sender, receiver) = mpsc::channel::<String>();
    let reader = std::thread::spawn(move || {
        if let Some(stdout) = stdout {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    break;
                }
            }
        }
    });
    let deadline = Instant::now() + EXTERNAL_TURN_TIMEOUT;
    let mut answer: Option<String> = None;
    let mut engine_error: Option<String> = None;
    let mut exited: Option<String> = None;
    let mut finish_reason = "error";
    let mut pending: Option<String> = None;
    loop {
        if input.cancel.is_cancelled() {
            finish_reason = "cancelled";
            break;
        }
        if Instant::now() >= deadline {
            engine_error = Some("external engine turn timed out before a final reply".to_owned());
            break;
        }
        let line = match pending.take() {
            Some(line) => Some(line),
            None => match receiver.recv_timeout(Duration::from_millis(100)) {
                Ok(line) => Some(line),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    exited = Some("output closed".to_owned());
                    None
                }
            },
        };
        let Some(line) = line else {
            if exited.is_some() {
                break;
            }
            continue;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let message: Value = match serde_json::from_str(trimmed) {
            Ok(value) => value,
            Err(error) => {
                tracer.record(
                    "engine.bad_line",
                    clip(trimmed, 300),
                    Some(json!({ "error": error.to_string() })),
                );
                continue;
            }
        };
        match message.get("type").and_then(Value::as_str).unwrap_or("") {
            "session" => {
                if let Some(id) = message
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|id| !id.trim().is_empty())
                {
                    let directory = message
                        .get("directory")
                        .and_then(Value::as_str)
                        .filter(|value| !value.trim().is_empty())
                        .map(str::to_owned)
                        .unwrap_or_else(|| input.root.to_string_lossy().into_owned());
                    input
                        .store
                        .set_engine_session(engine_id, &input.session_id, id, &directory)?;
                    tracer.record(
                        "session.bind",
                        format!("bound external session {id}"),
                        Some(json!({ "engineId": engine_id, "externalSessionId": id, "directory": directory })),
                    );
                }
            }
            "event" => {
                if let Some(event) = message.get("event") {
                    let kind = event
                        .get("kind")
                        .and_then(Value::as_str)
                        .or_else(|| message.get("kind").and_then(Value::as_str))
                        .unwrap_or("");
                    let call_id = event
                        .get("callId")
                        .and_then(Value::as_str)
                        .or_else(|| message.get("callId").and_then(Value::as_str));
                    let payload = event
                        .get("payload")
                        .cloned()
                        .or_else(|| message.get("payload").cloned())
                        .unwrap_or_else(|| json!({}));
                    emit_raw(
                        &input.store,
                        tracer,
                        &input.session_id,
                        &scope_id,
                        kind,
                        call_id,
                        &payload,
                        wrote,
                    )?;
                    if kind == "FinalReply" {
                        if let Some(content) = payload.get("content").and_then(Value::as_str) {
                            answer = Some(content.to_owned());
                            finish_reason = "final";
                        }
                    }
                }
            }
            "trace" => {
                let stage = message
                    .get("stage")
                    .and_then(Value::as_str)
                    .unwrap_or("engine.trace");
                let text = message.get("message").and_then(Value::as_str).unwrap_or("");
                let data = message.get("data").cloned();
                tracer.record(stage, text, data);
            }
            "final" => {
                let content = message
                    .get("content")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let _ = emit_raw(
                    &input.store,
                    tracer,
                    &input.session_id,
                    &scope_id,
                    "FinalReply",
                    None,
                    &json!({ "content": content }),
                    wrote,
                );
                answer = Some(content);
                finish_reason = "final";
                break;
            }
            "error" => {
                let message_text = message
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("external engine returned an error")
                    .to_owned();
                let _ = emit_raw(
                    &input.store,
                    tracer,
                    &input.session_id,
                    &scope_id,
                    "ActionFailed",
                    None,
                    &json!({ "callId": "engine", "error": message_text, "retryable": false }),
                    wrote,
                );
                engine_error = Some(message_text);
                break;
            }
            other => {
                tracer.record(
                    "engine.unknown_message",
                    format!("ignored type `{other}`"),
                    Some(json!({ "type": other })),
                );
            }
        }
    }
    if finish_reason != "final" {
        kill_adapter(&mut child);
    } else if !matches!(child.try_wait(), Ok(Some(_))) {
        // A final reply is authoritative; give the adapter a short moment to exit.
        let wait_deadline = Instant::now() + Duration::from_secs(1);
        while Instant::now() < wait_deadline && matches!(child.try_wait(), Ok(None)) {
            std::thread::sleep(Duration::from_millis(20));
        }
        if matches!(child.try_wait(), Ok(None)) {
            kill_adapter(&mut child);
        }
    }
    let _ = reader.join();
    let stderr_tail = stderr_handle.join().unwrap_or_default();
    if !stderr_tail.trim().is_empty() {
        tracer.record(
            "engine.stderr",
            clip(&stderr_tail, 1200),
            Some(json!({ "tail": stderr_tail })),
        );
    }
    match finish_reason {
        "final" => Ok(("final", answer.unwrap_or_default())),
        "cancelled" => Ok(("cancelled", String::new())),
        _ => {
            let reason = engine_error.unwrap_or_else(|| {
                format!(
                    "external engine `{engine_id}` ended without a final reply ({})",
                    exited.unwrap_or_else(|| "unknown exit".to_owned())
                )
            });
            let full = if stderr_tail.trim().is_empty() {
                reason
            } else {
                format!("{reason}; stderr: {}", clip(stderr_tail.trim(), 1000))
            };
            Ok(("error", full))
        }
    }
}

/// Keeps the trait-like kernel driver boundary explicit for callers.
pub trait EngineDriver {
    /// Stable engine id.
    fn id(&self) -> &str;
    /// Descriptor reported by the registry.
    fn descriptor(&self, active: bool) -> EngineDescriptor;
}

/// Built-in Rust controller driver marker.
pub struct BuiltinDriver;

impl EngineDriver for BuiltinDriver {
    fn id(&self) -> &str {
        "builtin"
    }

    fn descriptor(&self, active: bool) -> EngineDescriptor {
        EngineDescriptor {
            id: "builtin".to_owned(),
            name: "Built-in".to_owned(),
            source: "builtin".to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            active,
            available: true,
            binary: None,
            reason: None,
            capabilities: EngineCapabilities {
                streaming: true,
                thoughts: true,
                permissions: true,
                ui_tools: true,
                images: true,
                resume: true,
                subagents: true,
                read_only: true,
            },
        }
    }
}

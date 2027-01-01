//! Automatic MCP-vs-CLI A/B runner for external agent adapters.
//!
//! The same prompt and fixture are executed twice in isolated scratch projects:
//! once with the fnscope MCP bridge attached and once with the adapter pointed at
//! the `fnscope` CLI. The report compares validity, failures, tool volume and
//! latency so an engine decision is evidence-based instead of a pasted sample.

use super::engine::{run_external_turn, EngineRegistry, ExternalEngine, ExternalTurnInput};
use fnscope_store::Store;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// One A/B request; the runner owns isolation and executes both transports.
#[derive(Clone, Debug)]
pub struct AbRequest {
    /// External engine adapter id (built-in/OpenCode are not external adapters).
    pub engine_id: String,
    /// Prompt sent to both arms.
    pub question: String,
    /// Rendered project context sent to both arms.
    pub context: String,
    /// `plan` or `build`.
    pub mode: String,
    /// `full` or `limited`.
    pub access: String,
    /// Local fnscope server base URL hosting the MCP bridge.
    pub mcp_base_url: String,
    /// Optional source fixture copied into each arm's isolated root.
    pub fixture_root: Option<PathBuf>,
}

/// Measured outcome of one transport arm.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AbArm {
    /// `mcp` or `cli`.
    pub transport: String,
    /// True when the adapter finished with a final answer.
    pub ok: bool,
    /// Adapter terminal reason (`final`, `error`, etc.).
    pub reason: String,
    /// Final answer length in characters.
    pub answer_chars: usize,
    /// Tools proposed by the adapter.
    pub tool_calls: usize,
    /// Tools that failed in the adapter's event stream.
    pub failed_calls: usize,
    /// Streamed reasoning delta events observed.
    pub thought_deltas: usize,
    /// Wall-clock duration of the isolated turn.
    pub elapsed_ms: u64,
    /// Diagnostic trace rows persisted for the scope.
    pub trace_events: usize,
    /// Setup or adapter error, when any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Complete A/B comparison returned by the endpoint and unit tests.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AbReport {
    /// External engine adapter id.
    pub engine_id: String,
    /// Prompt both arms received.
    pub question: String,
    /// MCP-bridge arm measurement.
    pub mcp: AbArm,
    /// CLI arm measurement.
    pub cli: AbArm,
    /// `mcp`, `cli` or `tie` according to the deterministic comparison rule.
    pub winner: String,
}

/// Runs the MCP and CLI arms sequentially and returns their comparison.
pub fn run_ab(registry: &EngineRegistry, request: &AbRequest) -> anyhow::Result<AbReport> {
    let engine_id = request.engine_id.trim();
    if engine_id.is_empty() {
        anyhow::bail!("engineId is required");
    }
    let engine = registry.external(engine_id).ok_or_else(|| {
        anyhow::anyhow!(
            "engine `{engine_id}` is not a registered external adapter; A/B supports external engines"
        )
    })?;
    let mcp = run_arm(registry, &engine, request, "mcp");
    let cli = run_arm(registry, &engine, request, "cli");
    let winner = winner(&mcp, &cli).to_owned();
    Ok(AbReport {
        engine_id: engine.manifest.id.clone(),
        question: request.question.clone(),
        mcp,
        cli,
        winner,
    })
}

/// Deterministic rule: valid beats invalid, fewer failures, then lower latency.
fn winner(mcp: &AbArm, cli: &AbArm) -> &'static str {
    if mcp.ok != cli.ok {
        return if mcp.ok { "mcp" } else { "cli" };
    }
    if mcp.failed_calls != cli.failed_calls {
        return if mcp.failed_calls < cli.failed_calls {
            "mcp"
        } else {
            "cli"
        };
    }
    if mcp.elapsed_ms != cli.elapsed_ms {
        return if mcp.elapsed_ms < cli.elapsed_ms {
            "mcp"
        } else {
            "cli"
        };
    }
    "tie"
}

/// Runs one isolated arm in its own temp project and store.
fn run_arm(
    registry: &EngineRegistry,
    engine: &ExternalEngine,
    request: &AbRequest,
    transport: &str,
) -> AbArm {
    let started = Instant::now();
    let mut arm = AbArm {
        transport: transport.to_owned(),
        ok: false,
        reason: "error".to_owned(),
        answer_chars: 0,
        tool_calls: 0,
        failed_calls: 0,
        thought_deltas: 0,
        elapsed_ms: 0,
        trace_events: 0,
        error: None,
    };
    let temp = match TempRoot::new(engine.manifest.id.as_str(), transport) {
        Ok(temp) => temp,
        Err(error) => {
            arm.error = Some(error);
            arm.elapsed_ms = started.elapsed().as_millis() as u64;
            return arm;
        }
    };
    if let Some(fixture) = &request.fixture_root {
        if let Err(error) = copy_fixture(fixture, temp.path()) {
            arm.error = Some(error);
            arm.elapsed_ms = started.elapsed().as_millis() as u64;
            return arm;
        }
    }
    let store = match Store::open(temp.path().join("fnscope.db")) {
        Ok(store) => Arc::new(store),
        Err(error) => {
            arm.error = Some(format!("could not open isolated store: {error}"));
            arm.elapsed_ms = started.elapsed().as_millis() as u64;
            return arm;
        }
    };
    let root_text = temp.path().to_string_lossy().into_owned();
    let session = match store.get_or_create_assistant_session(&root_text) {
        Ok(session) => session,
        Err(error) => {
            arm.error = Some(format!("could not create isolated session: {error}"));
            arm.elapsed_ms = started.elapsed().as_millis() as u64;
            return arm;
        }
    };
    let placeholder =
        match store.append_assistant_message(&session.id, "assistant", "", "streaming", None, None)
        {
            Ok(message) => message,
            Err(error) => {
                arm.error = Some(format!("could not archive isolated turn: {error}"));
                arm.elapsed_ms = started.elapsed().as_millis() as u64;
                return arm;
            }
        };
    let project_scope_id = format!(
        "ab-{}-{}-{}",
        engine.manifest.id,
        transport,
        started.elapsed().as_nanos()
    );
    let input = ExternalTurnInput {
        store: Arc::clone(&store),
        session_id: session.id.clone(),
        assistant_seq: placeholder.seq,
        project_scope_id: project_scope_id.clone(),
        mcp_base_url: request.mcp_base_url.clone(),
        root: temp.path().to_path_buf(),
        mode: request.mode.clone(),
        access: request.access.clone(),
        question: request.question.clone(),
        context: request.context.clone(),
        image: None,
        cancel: fnscope_agent::CancelToken::new(),
        tool_transport: Some(transport.to_owned()),
        engine,
        read_only: false,
        allowed_tools: Vec::new(),
        watcher_id: None,
        parent_session_id: None,
        parent_action_id: None,
        rescan: None,
    };
    let scope_id = format!("s{}", placeholder.seq);
    let outcome = run_external_turn(registry, input);
    let elapsed_ms = started.elapsed().as_millis() as u64;
    match outcome {
        Ok(result) => {
            arm.ok = result.reason == "final";
            arm.reason = result.reason.to_owned();
            arm.answer_chars = result.answer.chars().count();
        }
        Err(error) => {
            arm.error = Some(error.to_string());
        }
    }
    if let Ok(events) = store.list_agent_events(&session.id, &scope_id, 0) {
        for event in events {
            match event.kind.as_str() {
                "ActionProposed" => arm.tool_calls += 1,
                "ActionFailed" => arm.failed_calls += 1,
                "ThoughtDelta" => arm.thought_deltas += 1,
                _ => {}
            }
        }
    }
    if let Ok(traces) = store.list_agent_traces(&session.id, &scope_id, 0) {
        arm.trace_events = traces.len();
    }
    arm.elapsed_ms = elapsed_ms;
    registry.cleanup_project(&project_scope_id);
    arm
}

/// Owns a temporary scratch directory and removes it on drop.
struct TempRoot {
    path: PathBuf,
}

impl TempRoot {
    fn new(engine_id: &str, transport: &str) -> Result<Self, String> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "fnscope-ab-{}-{}-{}-{nanos}",
            engine_id,
            transport,
            std::process::id()
        ));
        fs::create_dir_all(&path)
            .map_err(|error| format!("could not create scratch root: {error}"))?;
        Ok(Self { path })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// Copies a fixture tree into a scratch root, skipping build/cache artifacts.
fn copy_fixture(source: &Path, target: &Path) -> Result<(), String> {
    if !source.is_dir() {
        return Err(format!(
            "fixture root is not a directory: {}",
            source.display()
        ));
    }
    fs::create_dir_all(target)
        .map_err(|error| format!("could not prepare scratch root: {error}"))?;
    for entry in fs::read_dir(source).map_err(|error| format!("could not read fixture: {error}"))? {
        let entry = entry.map_err(|error| format!("could not read fixture entry: {error}"))?;
        let name = entry.file_name();
        let name_text = name.to_string_lossy();
        if matches!(
            name_text.as_ref(),
            ".git" | "node_modules" | "target" | "__pycache__"
        ) || name_text.starts_with("fnscope.db")
        {
            continue;
        }
        let from = entry.path();
        let to = target.join(&name);
        if from.is_dir() {
            copy_fixture(&from, &to)?;
        } else if from.is_file() {
            fs::copy(&from, &to).map_err(|error| {
                format!("could not copy fixture file {}: {error}", from.display())
            })?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::engine::EngineRegistry;
    use crate::agent::opencode::OpencodeManager;
    use serde_json::json;

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "fnscope-ab-test-{label}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&root).expect("temp dir");
        root
    }

    #[cfg(unix)]
    #[test]
    fn ab_runner_runs_both_transports_on_isolated_fixtures() {
        use std::os::unix::fs::PermissionsExt;
        let root = temp_dir("runner");
        let engines = root.join("engines");
        fs::create_dir_all(&engines).expect("engines");
        let fixture = root.join("fixture");
        fs::create_dir_all(&fixture).expect("fixture");
        fs::write(fixture.join("marker.txt"), "same fixture").expect("marker");
        let script = root.join("adapter.sh");
        fs::write(
            &script,
            r#"#!/bin/sh
IFS= read -r line
case "$line" in
  *'"system"'*'fnscope runtime rules'*'Mode: build'*) ;;
  *) printf '%s\n' '{"type":"error","message":"missing guidance"}'; exit 0;;
esac
[ -f marker.txt ] || { printf '%s\n' '{"type":"error","message":"fixture missing"}'; exit 0; }
if [ "$FNSCOPE_TOOL_TRANSPORT" = "mcp" ]; then
  printf '%s\n' '{"type":"session","id":"ab_mcp_session"}'
  printf '%s\n' '{"type":"event","event":{"kind":"ActionProposed","callId":"c1","payload":{"tool":"workspace.read_file","callId":"c1"}}}'
  printf '%s\n' '{"type":"event","event":{"kind":"Observation","callId":"c1","payload":{"ok":true,"summary":"read"}}}'
  printf '%s\n' '{"type":"final","content":"mcp answer"}'
else
  printf '%s\n' '{"type":"session","id":"ab_cli_session"}'
  printf '%s\n' '{"type":"event","event":{"kind":"ActionProposed","callId":"c2","payload":{"tool":"terminal.run","callId":"c2"}}}'
  printf '%s\n' '{"type":"event","event":{"kind":"ActionFailed","callId":"c2","payload":{"error":"cli failed"}}}'
  printf '%s\n' '{"type":"final","content":"cli answer"}'
fi
"#,
        )
        .expect("write adapter");
        let mut permissions = fs::metadata(&script).expect("meta").permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&script, permissions).expect("chmod");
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
        .expect("manifest");
        let registry = EngineRegistry::new(Arc::new(OpencodeManager::from_env()), engines);
        let report = run_ab(
            &registry,
            &AbRequest {
                engine_id: "mock".to_owned(),
                question: "compare".to_owned(),
                context: String::new(),
                mode: "build".to_owned(),
                access: "full".to_owned(),
                mcp_base_url: "http://127.0.0.1:9".to_owned(),
                fixture_root: Some(fixture),
            },
        )
        .expect("ab report");
        assert!(report.mcp.ok, "{:?}", report.mcp);
        assert_eq!(report.mcp.reason, "final");
        assert_eq!(report.mcp.tool_calls, 1);
        assert_eq!(report.mcp.failed_calls, 0);
        assert_eq!(report.mcp.answer_chars, "mcp answer".len());
        assert!(report.cli.ok, "{:?}", report.cli);
        assert_eq!(report.cli.tool_calls, 1);
        assert_eq!(report.cli.failed_calls, 1);
        assert_eq!(report.winner, "mcp");
        assert!(report.mcp.error.is_none(), "{:?}", report.mcp.error);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn winner_prefers_valid_then_fewer_failures_then_latency() {
        let arm = |transport: &str, ok: bool, failed: usize, elapsed: u64| AbArm {
            transport: transport.to_owned(),
            ok,
            reason: if ok { "final" } else { "error" }.to_owned(),
            answer_chars: 0,
            tool_calls: 0,
            failed_calls: failed,
            thought_deltas: 0,
            elapsed_ms: elapsed,
            trace_events: 0,
            error: None,
        };
        assert_eq!(
            winner(&arm("mcp", true, 1, 9), &arm("cli", false, 0, 1)),
            "mcp"
        );
        assert_eq!(
            winner(&arm("mcp", true, 1, 9), &arm("cli", true, 0, 9)),
            "cli"
        );
        assert_eq!(
            winner(&arm("mcp", true, 0, 5), &arm("cli", true, 0, 9)),
            "mcp"
        );
        assert_eq!(
            winner(&arm("mcp", true, 0, 5), &arm("cli", true, 0, 5)),
            "tie"
        );
    }
}

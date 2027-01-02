//! One runner interface for every live language harness.
//!
//! The contract is deliberately small: a target in, exactly one JSON envelope out.
//! `simulate` is not a process runner; it stays a pure graph replay in `lib.rs`.
//! `node`, `python`, `go` and `rust` each own a bounded harness and can be wrapped
//! in the optional container sandbox.

mod cache;
mod exec;
mod go;
pub(crate) mod node;
mod python;
mod rust;
mod sandbox;

pub(crate) use cache::prune_runner_caches;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use fnscope_model::{FnGraph, InvokeCall, InvokeRequest, InvokeResponse, TraceEntry};
use serde::Deserialize;
use serde_json::Value;

use crate::InvokeMode;

pub(crate) use exec::execute_bounded;

/// Hard wall-clock ceiling for one live invocation.
pub(crate) const DEFAULT_TIMEOUT: Duration = Duration::from_secs(5);
/// Per-pipe ceiling for stdout and stderr, including the result envelope.
pub(crate) const DEFAULT_MAX_OUTPUT_BYTES: usize = 256 * 1024;
/// Best-effort address-space ceiling; the Python harness enforces it on Unix.
pub(crate) const DEFAULT_MAX_MEMORY_BYTES: u64 = 512 * 1024 * 1024;

/// Everything a runner needs. Paths are already canonicalized and contained.
pub(crate) struct RunTarget {
    /// Canonical project root; the harness may add this to its import path.
    pub(crate) project_root: PathBuf,
    /// Canonical target file, guaranteed to live under `project_root`.
    pub(crate) module_path: PathBuf,
    /// Exported name, optionally `Class.method`.
    pub(crate) function_name: String,
    /// Optional class name for a bare method target.
    pub(crate) class_name: Option<String>,
    /// Optional constructor arguments for an instance-method receiver.
    pub(crate) receiver_args: Option<Value>,
    /// Manifest parameter names, used for named binding.
    pub(crate) param_names: Vec<String>,
    /// Parsed JSON arguments from the request.
    pub(crate) args: Value,
    /// Optional stateful method sequence run on one constructed instance.
    pub(crate) calls: Option<Vec<InvokeCall>>,
}

impl RunTarget {
    /// Resolves a manifest function into a contained target or a readable reason.
    pub(crate) fn from_graph(
        graph: &FnGraph,
        request: &InvokeRequest,
        scan_root: &Path,
    ) -> Result<Self, String> {
        let function = graph
            .functions
            .iter()
            .find(|function| function.id == request.fn_id)
            .ok_or_else(|| format!("unknown fnId: {}", request.fn_id))?;
        let (project_root, module_path) = crate::resolve_module(graph, function, scan_root)?;
        Ok(Self {
            project_root,
            module_path,
            function_name: function.name.clone(),
            class_name: request
                .class_name
                .clone()
                .or_else(|| function.class_name.clone()),
            receiver_args: request.receiver_args.clone(),
            param_names: function.parameters.iter().map(|p| p.name.clone()).collect(),
            args: request.args.clone(),
            calls: request.calls.clone(),
        })
    }
}

/// Server-owned limits; a browser request can never raise them.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RunLimits {
    /// Wall-clock deadline before the process tree is killed.
    pub(crate) timeout: Duration,
    /// Per-pipe byte cap; overflow kills the tree.
    pub(crate) max_output_bytes: usize,
    /// Best-effort address-space cap for the harness.
    pub(crate) max_memory_bytes: u64,
}

impl Default for RunLimits {
    fn default() -> Self {
        Self {
            timeout: DEFAULT_TIMEOUT,
            max_output_bytes: DEFAULT_MAX_OUTPUT_BYTES,
            max_memory_bytes: DEFAULT_MAX_MEMORY_BYTES,
        }
    }
}

/// The only shape a harness may print on stdout.
#[derive(Debug, Deserialize)]
pub(crate) struct Envelope {
    /// Whether the call completed.
    pub(crate) ok: bool,
    /// Returned value, when serializable.
    #[serde(default)]
    pub(crate) data: Option<Value>,
    /// Failure text when `ok` is false.
    #[serde(default)]
    pub(crate) error: Option<String>,
    /// Optional per-entry trace; merged over the simulated trace.
    #[serde(default)]
    pub(crate) trace: BTreeMap<String, TraceEntry>,
}

impl From<Envelope> for InvokeResponse {
    fn from(envelope: Envelope) -> Self {
        Self {
            ok: envelope.ok,
            fn_id: None,
            data: envelope.data,
            error: envelope.error,
            trace: envelope.trace,
            duration_ms: 0.0,
        }
    }
}

/// Result of a cheap readiness check that never runs the target's call.
pub(crate) struct Preflight {
    /// Whether execution may proceed.
    pub(crate) ok: bool,
    /// Exact reason when `ok` is false.
    pub(crate) reason: Option<String>,
}

impl Preflight {
    /// A runner that is ready to execute.
    fn ready() -> Self {
        Self {
            ok: true,
            reason: None,
        }
    }

    /// A runner that must fall back with this exact reason.
    fn refused(reason: impl Into<String>) -> Self {
        Self {
            ok: false,
            reason: Some(reason.into()),
        }
    }
}

/// Which phase failed; the handler chooses the fallback wording from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    /// Runtime, module or dependency check failed before the call.
    Preflight,
    /// The harness started but timed out, crashed or broke the envelope.
    Execution,
}

/// A live-run failure that must fall back to the simulated trace.
#[derive(Debug)]
pub(crate) struct Failure {
    /// Phase that failed.
    pub(crate) stage: Stage,
    /// Exact, user-facing reason.
    pub(crate) reason: String,
}

impl Failure {
    /// A preflight refusal.
    pub(crate) fn preflight(reason: impl Into<String>) -> Self {
        Self {
            stage: Stage::Preflight,
            reason: reason.into(),
        }
    }

    /// An execution failure.
    pub(crate) fn execution(reason: impl Into<String>) -> Self {
        Self {
            stage: Stage::Execution,
            reason: reason.into(),
        }
    }
}

/// A language harness behind one preflight/execute contract.
pub(crate) trait Runner {
    /// Checks the runtime and target without executing the target's call.
    fn preflight(&self, target: &RunTarget, limits: &RunLimits, scratch: &Path) -> Preflight;
    /// Executes one call inside `scratch` and returns the strict envelope.
    fn execute(
        &self,
        target: &RunTarget,
        limits: &RunLimits,
        scratch: &Path,
    ) -> Result<Envelope, String>;
}

/// Selects the runner for a mode; every live mode has an implementation or an honest refusal.
fn runner_for(mode: InvokeMode) -> Box<dyn Runner> {
    match mode {
        InvokeMode::Node => Box::new(node::NodeRunner),
        InvokeMode::Python => Box::new(python::PythonRunner),
        InvokeMode::Go => Box::new(go::GoRunner),
        InvokeMode::Rust => Box::new(rust::RustRunner),
        InvokeMode::Simulate => Box::new(UnsupportedRunner::new(InvokeMode::Simulate)),
    }
}

/// A selectable mode with no harness yet; it refuses instead of pretending to run.
struct UnsupportedRunner {
    /// Mode reported in the refusal.
    mode: InvokeMode,
}

impl UnsupportedRunner {
    /// Builds the refusal for one mode.
    fn new(mode: InvokeMode) -> Self {
        Self { mode }
    }
}

impl Runner for UnsupportedRunner {
    fn preflight(&self, _target: &RunTarget, _limits: &RunLimits, _scratch: &Path) -> Preflight {
        Preflight::refused(format!(
            "not yet implemented for {}; falling back to simulate",
            mode_word(self.mode)
        ))
    }

    fn execute(
        &self,
        _target: &RunTarget,
        _limits: &RunLimits,
        _scratch: &Path,
    ) -> Result<Envelope, String> {
        Err("unsupported runner reached execute".to_owned())
    }
}

/// Lowercase word used in honest refusals.
fn mode_word(mode: InvokeMode) -> &'static str {
    match mode {
        InvokeMode::Node => "node",
        InvokeMode::Python => "python",
        InvokeMode::Go => "go",
        InvokeMode::Rust => "rust",
        InvokeMode::Simulate => "simulate",
    }
}

/// Runs one live invocation: scratch directory, preflight, execute, cleanup.
pub(crate) fn invoke(
    mode: InvokeMode,
    target: &RunTarget,
    limits: &RunLimits,
    scratch_base: &Path,
) -> Result<Envelope, Failure> {
    let runner = runner_for(mode);
    let scratch = TempDirGuard::create(scratch_base).map_err(|err| {
        Failure::preflight(format!(
            "cannot create an isolated scratch directory: {err}"
        ))
    })?;

    let preflight = runner.preflight(target, limits, &scratch.path);
    if !preflight.ok {
        return Err(Failure::preflight(
            preflight
                .reason
                .unwrap_or_else(|| "unknown preflight failure".to_owned()),
        ));
    }

    let result = runner
        .execute(target, limits, &scratch.path)
        .map_err(Failure::execution);
    if matches!(mode, InvokeMode::Go | InvokeMode::Rust) {
        let _ = cache::prune_runner_caches();
    }
    result
}

/// Wording for a fallback, matching the mode the user actually configured.
pub(crate) fn failure_message(mode: InvokeMode, failure: &Failure) -> String {
    match mode {
        InvokeMode::Node => format!(
            "node '{}' invocation failed: {}",
            node::executable_label(),
            failure.reason
        ),
        InvokeMode::Python => match failure.stage {
            Stage::Preflight => format!("Live Python unavailable: {}", failure.reason),
            Stage::Execution => format!("Live Python execution failed: {}", failure.reason),
        },
        InvokeMode::Go => match failure.stage {
            Stage::Preflight => format!("Live Go unavailable: {}", failure.reason),
            Stage::Execution => format!("Live Go execution failed: {}", failure.reason),
        },
        InvokeMode::Rust => match failure.stage {
            Stage::Preflight => format!("Live Rust unavailable: {}", failure.reason),
            Stage::Execution => format!("Live Rust execution failed: {}", failure.reason),
        },
        InvokeMode::Simulate => format!("Simulation failed: {}", failure.reason),
    }
}

/// Strips host secrets and points every writable location at the scratch directory.
///
/// `PATH` stays because the interpreter and user subprocesses need it; API keys,
/// tokens and the fnscope configuration variables are deliberately dropped.
pub(crate) fn apply_clean_env(command: &mut Command, scratch: &Path) {
    command.env_clear();
    for key in ["PATH", "LANG", "LC_ALL", "LC_CTYPE", "TZ"] {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    #[cfg(windows)]
    for key in ["SYSTEMROOT", "WINDIR", "PATHEXT", "COMSPEC"] {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    command
        .env("HOME", scratch)
        .env("TMPDIR", scratch)
        .env("TEMP", scratch)
        .env("TMP", scratch);
    #[cfg(windows)]
    command.env("USERPROFILE", scratch);
}

/// Removes its scratch directory on drop so failed runs never leak files.
pub(crate) struct TempDirGuard {
    /// Directory handed to the harness as its working directory.
    pub(crate) path: PathBuf,
}

impl TempDirGuard {
    /// Creates a private scratch directory under `base`.
    fn create(base: &Path) -> std::io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = base.join(format!(
            "fnscope-invoke-{}-{nanos}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // The target may write here; keep other local users out.
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700));
        }
        Ok(Self { path })
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        // A still-running child may hold a handle on Windows; best-effort is sufficient.
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

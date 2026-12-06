//! Node harness: the original live runner, now behind the shared interface.
//!
//! The generated `.mjs` file keeps stdout reserved for the envelope and sends
//! every `console.*` call to stderr, so user logging can never corrupt the JSON.

use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::Value;

use super::{apply_clean_env, execute_bounded, Envelope, Preflight, RunLimits, RunTarget, Runner};

/// Live execution through a Node child process.
pub(crate) struct NodeRunner;

impl Runner for NodeRunner {
    fn preflight(&self, _target: &RunTarget, _limits: &RunLimits, _scratch: &Path) -> Preflight {
        let node = node_executable();
        let label = node.to_string_lossy().into_owned();
        match node_major_version(&node) {
            Some(major) if major >= 22 => Preflight::ready(),
            Some(major) => Preflight::refused(format!(
                "node '{label}' is version {major}; Node 22 or newer is required for type stripping"
            )),
            None => Preflight::refused(format!(
                "node '{label}' did not answer --version; install Node 22+ or set FNSCOPE_NODE"
            )),
        }
    }

    fn execute(
        &self,
        target: &RunTarget,
        limits: &RunLimits,
        scratch: &Path,
    ) -> Result<Envelope, String> {
        let args_path = scratch.join("args.json");
        let runner_path = scratch.join("runner.mjs");

        let args_bytes =
            serde_json::to_vec(&target.args).map_err(|err| format!("cannot encode args: {err}"))?;
        std::fs::write(&args_path, args_bytes)
            .map_err(|err| format!("cannot write args.json: {err}"))?;

        let param_names_json =
            serde_json::to_string(&target.param_names).unwrap_or_else(|_| "[]".to_owned());
        let runner = RUNNER_TEMPLATE
            .replace("__FN_NAME__", &js_string(&target.function_name))
            .replace("__PARAM_NAMES__", &param_names_json);
        std::fs::write(&runner_path, runner)
            .map_err(|err| format!("cannot write runner.mjs: {err}"))?;

        let node = node_executable();
        let shown = node.to_string_lossy().into_owned();
        let heap_mb = (limits.max_memory_bytes / (1024 * 1024)).max(64);
        // A Windows Node launched from WSL cannot read `/mnt/c/...` or `/tmp/...` argv
        // paths, so translate only when the executable really is a Windows binary.
        let windows_node = is_windows_executable(&node);
        let runner_arg = native_path(&runner_path, windows_node);
        let args_arg = native_path(&args_path, windows_node);
        let module_arg = native_path(&target.module_path, windows_node);
        let mut command = Command::new(&node);
        command
            .arg("--experimental-strip-types")
            .arg(format!("--max-old-space-size={heap_mb}"))
            .arg(&runner_arg)
            .arg(&args_arg)
            .arg(&module_arg)
            // The Unix side must chdir to a Unix path; interop translates it for the
            // Windows child. Only argv paths need the Windows form.
            .current_dir(scratch)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        apply_clean_env(&mut command, scratch);

        // `execute_bounded` only returns after the child is reaped, so the scratch
        // directory is never removed while the process tree can still read it.
        let output = execute_bounded(command, limits)
            .map_err(|reason| format!("node '{shown}' {reason}"))?;

        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        if !output.status.success() {
            return Err(format!(
                "node '{shown}' exited with {} ({})",
                output.status,
                stderr.trim()
            ));
        }

        // The runner emits only {ok,data,error,trace}; serde rejects trailing text,
        // which is what makes the one-object rule enforceable.
        let mut envelope: Envelope = serde_json::from_str(&stdout).map_err(|err| {
            format!(
                "node '{shown}' returned invalid JSON ({err}): {}",
                stdout.trim()
            )
        })?;

        // Even a graceful failure from the runner must name the executable for diagnosis.
        if !envelope.ok {
            let detail = envelope
                .error
                .take()
                .unwrap_or_else(|| "unknown error".to_owned());
            envelope.error = Some(format!("node '{shown}': {detail}"));
        }

        Ok(envelope)
    }
}

/// Prefers an explicit Node override so a local tool can target another Node without hardcoding a path.
fn node_executable() -> OsString {
    match std::env::var_os("FNSCOPE_NODE") {
        Some(value) if !value.is_empty() => value,
        _ => OsString::from("node"),
    }
}

/// Name used in fallback messages and tests.
pub(crate) fn executable_label() -> String {
    node_executable().to_string_lossy().into_owned()
}

/// True when a Unix host is asked to launch a Windows executable.
#[cfg(unix)]
fn is_windows_executable(node: &OsString) -> bool {
    let path = Path::new(node);
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    resolved
        .extension()
        .map(|ext| ext.eq_ignore_ascii_case("exe"))
        .unwrap_or(false)
}

/// Windows executables are only launched directly on Windows.
#[cfg(not(unix))]
fn is_windows_executable(_node: &OsString) -> bool {
    false
}

/// Translates a WSL path for a Windows child; every other path passes through.
fn native_path(path: &Path, windows_node: bool) -> OsString {
    #[cfg(unix)]
    if windows_node {
        if let Some(converted) = wsl_windows_path(path) {
            return converted;
        }
    }
    let _ = windows_node;
    path.as_os_str().to_owned()
}

/// Converts one path with `wslpath -w`, or returns `None` when the helper is absent.
#[cfg(unix)]
fn wsl_windows_path(path: &Path) -> Option<OsString> {
    let output = Command::new("wslpath").arg("-w").arg(path).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if text.is_empty() {
        None
    } else {
        Some(OsString::from(text))
    }
}

/// Returns the major version reported by a Node executable, if it answers.
fn node_major_version(node: &OsString) -> Option<u32> {
    let limits = RunLimits {
        timeout: Duration::from_secs(3),
        ..RunLimits::default()
    };
    let mut command = Command::new(node);
    command
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let output = execute_bounded(command, &limits).ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    text.trim()
        .trim_start_matches('v')
        .split('.')
        .next()?
        .parse()
        .ok()
}

/// Encodes text as a quoted JavaScript string literal for the generated runner.
fn js_string(value: &str) -> String {
    Value::String(value.to_owned()).to_string()
}

/// JavaScript runner template; only the export name is embedded, paths arrive via argv.
const RUNNER_TEMPLATE: &str = r#"
import { pathToFileURL } from 'node:url';
import { readFileSync } from 'node:fs';

const MODULE_PATH = process.argv[3];
const FN_NAME = __FN_NAME__;
const ARGS_PATH = process.argv[2];
const PARAM_NAMES = __PARAM_NAMES__;

// Keep stdout reserved for the result envelope. Console output and direct
// process.stdout.write calls are captured into the trace instead of corrupting it.
const captured = [];
const originalWrite = process.stdout.write.bind(process.stdout);
process.stdout.write = (chunk, encoding, callback) => {
  if (captured.length < 64) {
    captured.push(typeof chunk === 'string' ? chunk : Buffer.from(chunk).toString('utf8'));
  }
  const cb = typeof encoding === 'function' ? encoding : callback;
  if (typeof cb === 'function') cb();
  return true;
};

function emit(payload) {
  const text = captured.join('');
  if (text) {
    payload.trace = { stdout: { status: 'stdout', output: text.slice(0, 16384) } };
  }
  originalWrite(JSON.stringify(payload));
}

try {
  const args = JSON.parse(readFileSync(ARGS_PATH, 'utf8'));
  const imported = await import(pathToFileURL(MODULE_PATH).href);
  let fn;
  let receiver;
  if (FN_NAME.includes('.')) {
    const dot = FN_NAME.indexOf('.');
    const className = FN_NAME.slice(0, dot);
    const methodName = FN_NAME.slice(dot + 1);
    const ctor = imported[className] ?? imported.default?.[className];
    if (typeof ctor !== 'function') throw new Error('class export not found: ' + className);
    fn = ctor.prototype?.[methodName];
    if (typeof fn !== 'function') throw new Error('method not found: ' + FN_NAME);
    receiver = new ctor();
  } else {
    fn = imported[FN_NAME] ?? imported.default?.[FN_NAME];
    if (typeof fn !== 'function') throw new Error('export not found: ' + FN_NAME);
  }
  const values = PARAM_NAMES.map(name => (args && typeof args === 'object') ? args[name] : undefined);
  let result;
  if (PARAM_NAMES.length === 1) {
    const single = values[0] !== undefined ? values[0] : args;
    result = await fn.call(receiver, single);
  } else if (PARAM_NAMES.length > 1 && values.every(v => v !== undefined)) {
    result = await fn.apply(receiver, values);
  } else {
    result = await fn.call(receiver, args);
  }
  emit({ ok: true, data: result === undefined ? null : result, error: null, trace: {} });
} catch (error) {
  const message = error && error.message ? String(error.message) : String(error);
  emit({ ok: false, data: null, error: message, trace: {} });
}
"#;

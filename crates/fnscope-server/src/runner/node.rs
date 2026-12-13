//! Node harness: the original live runner, now behind the shared interface.
//!
//! The generated `.mjs` file keeps stdout reserved for the envelope and sends
//! every `console.*` call to stderr, so user logging can never corrupt the JSON.

use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::Value;

use super::sandbox;
use super::{apply_clean_env, execute_bounded, Envelope, Preflight, RunLimits, RunTarget, Runner};
use crate::InvokeMode;

/// Live execution through a Node child process.
pub(crate) struct NodeRunner;

impl Runner for NodeRunner {
    fn preflight(&self, _target: &RunTarget, _limits: &RunLimits, _scratch: &Path) -> Preflight {
        match sandbox::image_available(InvokeMode::Node) {
            Ok(true) => return Preflight::ready(),
            Err(reason) => return Preflight::refused(reason),
            Ok(false) => {}
        }
        let node = resolve_node();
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
        let receiver_path = scratch.join("receiver.json");
        let calls_path = scratch.join("calls.json");

        let args_bytes =
            serde_json::to_vec(&target.args).map_err(|err| format!("cannot encode args: {err}"))?;
        std::fs::write(&args_path, args_bytes)
            .map_err(|err| format!("cannot write args.json: {err}"))?;

        if let Some(calls) = &target.calls {
            let bytes =
                serde_json::to_vec(calls).map_err(|err| format!("cannot encode calls: {err}"))?;
            std::fs::write(&calls_path, bytes)
                .map_err(|err| format!("cannot write calls.json: {err}"))?;
        }

        let mut has_receiver = false;
        if let Some(receiver) = &target.receiver_args {
            let receiver_bytes = serde_json::to_vec(receiver)
                .map_err(|err| format!("cannot encode receiver: {err}"))?;
            std::fs::write(&receiver_path, receiver_bytes)
                .map_err(|err| format!("cannot write receiver.json: {err}"))?;
            has_receiver = true;
        }

        let param_names_json =
            serde_json::to_string(&target.param_names).unwrap_or_else(|_| "[]".to_owned());
        let class_name = target
            .class_name
            .as_deref()
            .map(js_string)
            .unwrap_or_else(|| "null".to_owned());
        let runner = RUNNER_TEMPLATE
            .replace("__FN_NAME__", &js_string(&target.function_name))
            .replace("__CLASS_NAME__", &class_name)
            .replace("__PARAM_NAMES__", &param_names_json);
        std::fs::write(&runner_path, runner)
            .map_err(|err| format!("cannot write runner.mjs: {err}"))?;

        let node = resolve_node();
        let shown = node.to_string_lossy().into_owned();
        let heap_mb = (limits.max_memory_bytes / (1024 * 1024)).max(64);
        // A Windows Node launched from WSL cannot read `/mnt/c/...` or `/tmp/...` argv
        // paths, so translate only when the executable really is a Windows binary.
        let windows_node = is_windows_executable(&node);
        let runner_arg = native_path(&runner_path, windows_node);
        let args_arg = native_path(&args_path, windows_node);
        let module_arg = native_path(&target.module_path, windows_node);
        let receiver_arg = if has_receiver {
            native_path(&receiver_path, windows_node)
        } else {
            OsString::new()
        };
        let calls_arg = if target.calls.is_some() {
            native_path(&calls_path, windows_node)
        } else {
            OsString::new()
        };
        let mut command = Command::new(&node);
        command
            .arg("--experimental-strip-types")
            .arg(format!("--max-old-space-size={heap_mb}"))
            .arg(&runner_arg)
            .arg(&args_arg)
            .arg(&module_arg)
            .arg(&receiver_arg)
            .arg(&calls_arg)
            // The Unix side must chdir to a Unix path; interop translates it for the
            // Windows child. Only argv paths need the Windows form.
            .current_dir(scratch)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        apply_clean_env(&mut command, scratch);

        // `execute_bounded` only returns after the child is reaped, so the scratch
        // directory is never removed while the process tree can still read it.
        let output =
            super::sandbox::run_bounded(InvokeMode::Node, command, limits, target, scratch)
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

/// Candidate Node binaries in preference order.
///
/// WSL often ships Node 20 while the Windows install is 22+, and the runner can
/// launch a Windows binary through interop. Probe versions instead of trusting
/// the first `node` on PATH.
pub(crate) fn resolve_node() -> OsString {
    let mut candidates: Vec<OsString> = Vec::new();
    if let Some(value) = std::env::var_os("FNSCOPE_NODE") {
        if !value.is_empty() {
            candidates.push(value);
        }
    }
    candidates.push(OsString::from("node"));
    candidates.push(OsString::from("nodejs"));
    #[cfg(unix)]
    {
        candidates.push(OsString::from("/mnt/c/Program Files/nodejs/node.exe"));
    }
    let mut fallback: Option<OsString> = None;
    for candidate in candidates {
        let path = Path::new(&candidate);
        if path.is_absolute() && !path.is_file() {
            continue;
        }
        match node_major_version(&candidate) {
            Some(major) => {
                if major >= 22 {
                    return candidate;
                }
                if fallback.is_none() {
                    fallback = Some(candidate);
                }
            }
            None => continue,
        }
    }
    fallback.unwrap_or_else(|| OsString::from("node"))
}

/// True when a Node binary with type-stripping support is available.
pub(crate) fn node_available() -> bool {
    node_major_version(&resolve_node()).is_some_and(|major| major >= 22)
}

/// Name used in fallback messages and tests.
pub(crate) fn executable_label() -> String {
    resolve_node().to_string_lossy().into_owned()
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
pub(crate) fn node_major_version(node: &OsString) -> Option<u32> {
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
const CLASS_NAME = __CLASS_NAME__;
const ARGS_PATH = process.argv[2];
const RECEIVER_PATH = process.argv[4] || '';
const CALLS_PATH = process.argv[5] || '';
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

function readReceiver() {
  if (!RECEIVER_PATH) return undefined;
  try {
    return JSON.parse(readFileSync(RECEIVER_PATH, 'utf8'));
  } catch (error) {
    const message = error && error.message ? String(error.message) : String(error);
    throw new Error('invalid receiver JSON: ' + message);
  }
}

function readCalls() {
  if (!CALLS_PATH) return null;
  try {
    const parsed = JSON.parse(readFileSync(CALLS_PATH, 'utf8'));
    if (!Array.isArray(parsed) || parsed.length === 0) {
      throw new Error('calls must be a non-empty array');
    }
    return parsed;
  } catch (error) {
    const message = error && error.message ? String(error.message) : String(error);
    throw new Error('invalid calls JSON: ' + message);
  }
}

function functionParamNames(fn) {
  const source = Function.prototype.toString.call(fn);
  const match = source.match(/^[^(]*\(([\s\S]*?)\)\s*\{/);
  if (!match) return [];
  return splitParamNames(match[1]);
}

function splitParamNames(innerText) {
  const inner = innerText.trim();
  if (!inner) return [];
  const parts = [];
  let start = 0;
  let depth = 0;
  let quote = '';
  for (let index = 0; index < inner.length; index += 1) {
    const char = inner[index];
    if (quote) {
      if (char === '\\') index += 1;
      else if (char === quote) quote = '';
      continue;
    }
    if (char === '"' || char === "'" || char === '`') {
      quote = char;
      continue;
    }
    if ('([{'.includes(char)) depth += 1;
    else if (')]}'.includes(char)) depth -= 1;
    else if (char === ',' && depth === 0) {
      parts.push(inner.slice(start, index));
      start = index + 1;
    }
  }
  parts.push(inner.slice(start));

  const names = [];
  for (const part of parts) {
    let text = part.trim();
    if (text.startsWith('...')) text = text.slice(3).trim();
    let cut = text.length;
    let localDepth = 0;
    for (let index = 0; index < text.length; index += 1) {
      const char = text[index];
      if ('([{'.includes(char)) localDepth += 1;
      else if (')]}'.includes(char)) localDepth -= 1;
      else if (char === '=' && localDepth === 0) {
        cut = index;
        break;
      }
    }
    const name = text.slice(0, cut).trim();
    if (!/^[A-Za-z_$][\w$]*$/.test(name)) return [];
    names.push(name);
  }
  return names;
}

function methodArguments(fn, args) {
  if (Array.isArray(args)) return args;
  const names = functionParamNames(fn);
  if (args === undefined || args === null) return [];
  if (typeof args !== 'object') return [args];
  if (names.length === 0) return [];
  if (names.length === 1 && !(names[0] in args)) return [args];
  if (names.every((name) => name in args)) return names.map((name) => args[name]);
  return Object.values(args);
}

function finalState(receiver) {
  if (!receiver || typeof receiver !== 'object') return {};
  const state = {};
  for (const key of Object.keys(receiver)) {
    const value = receiver[key];
    if (value instanceof Map) state[key] = Object.fromEntries(value);
    else if (value instanceof Set) state[key] = [...value];
    else if (value === undefined) state[key] = null;
    else state[key] = value;
  }
  return state;
}

function resolveClass(imported, calls) {
  if (CLASS_NAME) {
    const ctor = imported[CLASS_NAME] ?? imported.default?.[CLASS_NAME];
    if (typeof ctor === 'function') return ctor;
    throw new Error('class export not found: ' + CLASS_NAME);
  }
  if (FN_NAME.includes('.')) {
    const className = FN_NAME.slice(0, FN_NAME.lastIndexOf('.'));
    const ctor = imported[className] ?? imported.default?.[className];
    if (typeof ctor === 'function') return ctor;
    throw new Error('class export not found: ' + className);
  }
  const method = calls[0]?.method;
  for (const [name, ctor] of exportedClasses(imported)) {
    if (typeof ctor[method] === 'function' || typeof ctor.prototype?.[method] === 'function') {
      return ctor;
    }
  }
  throw new Error('class export not found for method: ' + method);
}

function exportedClasses(imported) {
  const found = new Map();
  for (const source of [imported, imported.default]) {
    if (!source || typeof source !== 'object') continue;
    for (const [name, value] of Object.entries(source)) {
      if (typeof value === 'function' && value.prototype && !found.has(name)) {
        found.set(name, value);
      }
    }
  }
  return found;
}

function construct(ctor, receiverArgs, display) {
  try {
    if (receiverArgs === undefined || receiverArgs === null) return new ctor();
    if (Array.isArray(receiverArgs)) return new ctor(...receiverArgs);
    if (typeof receiverArgs === 'object') {
      const names = constructorParamNames(ctor);
      if (names.length > 0) {
        const unknown = Object.keys(receiverArgs).filter((key) => !names.includes(key));
        if (unknown.length > 0) {
          throw new Error(
            `receiver keys (${unknown.join(', ')}) do not match constructor parameters (${names.join(', ')})`
          );
        }
        return new ctor(...names.map((name) => receiverArgs[name]));
      }
      return new ctor(...Object.values(receiverArgs));
    }
    return new ctor(receiverArgs);
  } catch (error) {
    const message = error && error.message ? String(error.message) : String(error);
    throw new Error(`cannot construct ${ctor.name || display} to call ${display}: ${message}`);
  }
}

function constructorParamNames(ctor) {
  const source = Function.prototype.toString.call(ctor);
  const match = source.match(/\bconstructor\s*\(([\s\S]*?)\)\s*\{/);
  if (!match) return [];
  const inner = match[1].trim();
  if (!inner) return [];

  const parts = [];
  let start = 0;
  let depth = 0;
  let quote = '';
  for (let index = 0; index < inner.length; index += 1) {
    const char = inner[index];
    if (quote) {
      if (char === '\\') index += 1;
      else if (char === quote) quote = '';
      continue;
    }
    if (char === '"' || char === "'" || char === '`') {
      quote = char;
      continue;
    }
    if ('([{'.includes(char)) depth += 1;
    else if (')]}'.includes(char)) depth -= 1;
    else if (char === ',' && depth === 0) {
      parts.push(inner.slice(start, index));
      start = index + 1;
    }
  }
  parts.push(inner.slice(start));

  const names = [];
  for (const part of parts) {
    let text = part.trim();
    if (text.startsWith('...')) text = text.slice(3).trim();
    let cut = text.length;
    let localDepth = 0;
    for (let index = 0; index < text.length; index += 1) {
      const char = text[index];
      if ('([{'.includes(char)) localDepth += 1;
      else if (')]}'.includes(char)) localDepth -= 1;
      else if (char === '=' && localDepth === 0) {
        cut = index;
        break;
      }
    }
    const name = text.slice(0, cut).trim();
    // Destructured or computed parameters have no stable key; fall back to
    // positional values rather than guessing wrong names.
    if (!/^[A-Za-z_$][\w$]*$/.test(name)) return [];
    names.push(name);
  }
  return names;
}

function resolveMethod(ctor, methodName, display, receiverArgs) {
  // A static method lives on the constructor and needs no receiver.
  const staticFn = ctor[methodName];
  if (typeof staticFn === 'function') return { fn: staticFn, receiver: ctor };
  const method = ctor.prototype?.[methodName];
  if (typeof method !== 'function') {
    throw new Error(`class '${ctor.name}' has no method '${methodName}'`);
  }
  const receiver = construct(ctor, receiverArgs, display);
  return { fn: method, receiver };
}

function resolveCallable(imported, receiverArgs) {
  if (CLASS_NAME) {
    const ctor = imported[CLASS_NAME] ?? imported.default?.[CLASS_NAME];
    if (typeof ctor !== 'function') throw new Error('class export not found: ' + CLASS_NAME);
    const methodName = FN_NAME.split('.').pop();
    return resolveMethod(ctor, methodName, `${CLASS_NAME}.${methodName}`, receiverArgs);
  }

  if (FN_NAME.includes('.')) {
    const dot = FN_NAME.lastIndexOf('.');
    const className = FN_NAME.slice(0, dot);
    const methodName = FN_NAME.slice(dot + 1);
    const ctor = imported[className] ?? imported.default?.[className];
    if (typeof ctor !== 'function') throw new Error('class export not found: ' + className);
    return resolveMethod(ctor, methodName, FN_NAME, receiverArgs);
  }

  const direct = imported[FN_NAME] ?? imported.default?.[FN_NAME];
  if (typeof direct === 'function') return { fn: direct, receiver: undefined };

  const matches = [];
  for (const [className, ctor] of exportedClasses(imported)) {
    if (typeof ctor[FN_NAME] === 'function' || typeof ctor.prototype?.[FN_NAME] === 'function') {
      matches.push([className, ctor]);
    }
  }
  if (matches.length === 0) throw new Error('export not found: ' + FN_NAME);
  if (matches.length > 1) {
    const names = matches.map(([name]) => name).join(', ');
    throw new Error(
      `method '${FN_NAME}' is defined on multiple classes (${names}); the request does not name the class`
    );
  }
  return resolveMethod(matches[0][1], FN_NAME, FN_NAME, receiverArgs);
}

try {
  const args = JSON.parse(readFileSync(ARGS_PATH, 'utf8'));
  const imported = await import(pathToFileURL(MODULE_PATH).href);
  const receiverArgs = readReceiver();
  const calls = readCalls();
  if (calls) {
    const ctor = resolveClass(imported, calls);
    const receiver = construct(ctor, receiverArgs, ctor.name || 'class');
    const steps = [];
    for (const call of calls) {
      const method = String(call.method || '').trim();
      if (!method) throw new Error('every call needs a method');
      const instanceFn = ctor.prototype?.[method];
      const staticFn = ctor[method];
      const fn = typeof instanceFn === 'function' ? instanceFn : staticFn;
      if (typeof fn !== 'function') {
        throw new Error(`class '${ctor.name}' has no method '${method}'`);
      }
      const target = typeof instanceFn === 'function' ? receiver : ctor;
      const values = methodArguments(fn, call.args ?? {});
      try {
        const result = await fn.apply(target, values);
        steps.push({ method, ok: true, data: result === undefined ? null : result });
      } catch (error) {
        const message = error && error.message ? String(error.message) : String(error);
        steps.push({ method, ok: false, error: message });
        break;
      }
    }
    emit({
      ok: steps.every((step) => step.ok),
      data: { steps, finalState: finalState(receiver) },
      error: steps.find((step) => !step.ok)?.error ?? null,
      trace: {},
    });
  } else {
    const resolved = resolveCallable(imported, receiverArgs);
    const fn = resolved.fn;
    const receiver = resolved.receiver;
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
  }
} catch (error) {
  const message = error && error.message ? String(error.message) : String(error);
  emit({ ok: false, data: null, error: message, trace: {} });
}
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::{invoke, Failure, RunTarget};
    use crate::InvokeMode;
    use serde_json::json;
    use std::path::PathBuf;

    /// Fixture root under the repository's `tests/fixtures`.
    fn fixture_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/node_runner")
            .canonicalize()
            .expect("node fixture must exist")
    }

    /// Skips cleanly when the build lane has no Node 22+.
    fn require_node() -> bool {
        if sandbox::active().is_some() {
            return true;
        }
        if node_major_version(&resolve_node()).unwrap_or(0) >= 22 {
            true
        } else {
            eprintln!("SKIP node runner tests: no Node 22+ candidate and FNSCOPE_NODE unset");
            false
        }
    }

    /// Builds one target against the shared fixture module.
    fn target(
        function: &str,
        class_name: Option<&str>,
        receiver_args: Option<Value>,
        params: &[&str],
        args: Value,
    ) -> RunTarget {
        let root = fixture_root();
        RunTarget {
            module_path: root.join("classes.mjs"),
            project_root: root,
            function_name: function.to_owned(),
            class_name: class_name.map(str::to_owned),
            receiver_args,
            param_names: params.iter().map(|name| (*name).to_owned()).collect(),
            args,
            calls: None,
        }
    }

    /// Runs the full preflight + execute contract.
    fn run(target: &RunTarget) -> Result<Envelope, Failure> {
        invoke(
            InvokeMode::Node,
            target,
            &RunLimits::default(),
            &std::env::temp_dir(),
        )
    }

    #[test]
    fn stateful_instance_method_runs() {
        if !require_node() {
            return;
        }
        let envelope = run(&target(
            "add",
            Some("Counter"),
            Some(json!({ "start": 10 })),
            &["n"],
            json!({ "n": 5 }),
        ))
        .expect("stateful method must run");
        assert!(envelope.ok, "error: {:?}", envelope.error);
        assert_eq!(envelope.data, Some(json!(15)));
    }

    #[test]
    fn a_stateful_class_sequence_reuses_one_instance() {
        if !require_node() {
            return;
        }
        let mut sequence = target("create", Some("Store"), None, &["id", "value"], json!({}));
        sequence.calls = Some(vec![
            fnscope_model::InvokeCall {
                method: "create".to_owned(),
                args: json!({ "id": "u1", "value": 7 }),
            },
            fnscope_model::InvokeCall {
                method: "get".to_owned(),
                args: json!({ "id": "u1" }),
            },
        ]);
        let envelope = run(&sequence).expect("stateful sequence must run");
        assert!(envelope.ok, "error: {:?}", envelope.error);
        let data = envelope.data.expect("sequence data");
        assert_eq!(data["steps"][0]["data"], "u1");
        assert_eq!(data["steps"][1]["data"], 7);
        assert_eq!(data["finalState"]["count"], 1);
        assert_eq!(data["finalState"]["values"]["u1"], 7);
    }

    #[test]
    fn named_constructor_arguments_map_by_parameter() {
        if !require_node() {
            return;
        }
        let envelope = run(&target(
            "describe",
            Some("Box"),
            Some(json!({ "height": 3, "width": 2 })),
            &[],
            json!({}),
        ))
        .expect("named receiver must run");
        assert!(envelope.ok, "error: {:?}", envelope.error);
        assert_eq!(envelope.data, Some(json!("2x3")));
    }

    #[test]
    fn unknown_constructor_key_is_named() {
        if !require_node() {
            return;
        }
        let envelope = run(&target(
            "describe",
            Some("Box"),
            Some(json!({ "depth": 1 })),
            &[],
            json!({}),
        ))
        .expect("bad receiver is a target result");
        assert!(!envelope.ok);
        let error = envelope.error.unwrap_or_default();
        assert!(
            error.contains("receiver keys (depth)")
                && error.contains("constructor parameters (width, height)"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn static_method_ignores_receiver_arguments() {
        if !require_node() {
            return;
        }
        let envelope = run(&target("zero", Some("Counter"), None, &[], json!({})))
            .expect("static method must run");
        assert!(envelope.ok, "error: {:?}", envelope.error);
        assert_eq!(envelope.data, Some(json!(0)));
    }

    #[test]
    fn missing_constructor_argument_is_reported() {
        if !require_node() {
            return;
        }
        let envelope = run(&target(
            "scale",
            Some("NeedsFactor"),
            None,
            &["value"],
            json!({ "value": 4 }),
        ))
        .expect("constructor failure is a target result");
        assert!(!envelope.ok);
        let error = envelope.error.unwrap_or_default();
        assert!(
            error.contains("cannot construct NeedsFactor") && error.contains("factor is required"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn class_name_disambiguates_a_shared_method() {
        if !require_node() {
            return;
        }
        let ambiguous =
            run(&target("run", None, None, &[], json!({}))).expect("ambiguity is a target result");
        assert!(!ambiguous.ok);
        let error = ambiguous.error.unwrap_or_default();
        assert!(
            error.contains("defined on multiple classes")
                && error.contains("Alpha")
                && error.contains("Beta"),
            "unexpected error: {error}"
        );

        let chosen = run(&target("run", Some("Beta"), None, &[], json!({})))
            .expect("explicit class must resolve");
        assert!(chosen.ok, "error: {:?}", chosen.error);
        assert_eq!(chosen.data, Some(json!("beta")));
    }

    #[test]
    fn noisy_stdout_is_captured_in_the_trace() {
        if !require_node() {
            return;
        }
        let envelope = run(&target(
            "shout",
            None,
            None,
            &["value"],
            json!({ "value": "hi" }),
        ))
        .expect("noisy call must return one envelope");
        assert!(envelope.ok, "error: {:?}", envelope.error);
        assert_eq!(envelope.data, Some(json!("HI")));
        let stdout = envelope
            .trace
            .get("stdout")
            .expect("captured stdout trace entry");
        assert!(stdout.output.contains("node noise"), "{}", stdout.output);
        assert!(
            stdout.output.contains("more node noise"),
            "{}",
            stdout.output
        );
    }

    #[test]
    fn constructor_failures_stay_target_errors() {
        if !require_node() {
            return;
        }
        let envelope = run(&target(
            "scale",
            Some("NeedsFactor"),
            Some(json!({})),
            &["value"],
            json!({ "value": 4 }),
        ))
        .expect("empty receiver args are a target result");
        assert!(!envelope.ok);
        assert!(envelope
            .error
            .unwrap_or_default()
            .contains("cannot construct NeedsFactor"));
    }
}

//! Python harness: preflight without importing the target, then one bounded call.
//!
//! The interpreter is selected by `FNSCOPE_PYTHON`, then `python3`, then `python`.
//! `-I` isolates the process from host `PYTHON*` settings and user site-packages,
//! `-B` stops bytecode writes, and `-u` keeps captured output timely.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde::Deserialize;

use super::{apply_clean_env, execute_bounded, Envelope, Preflight, RunLimits, RunTarget, Runner};
use crate::InvokeMode;

/// The embedded harness; written into the private scratch directory per run.
const PYTHON_HARNESS: &str = include_str!("python_harness.py");

/// Live execution through a Python child process.
pub(crate) struct PythonRunner;

/// Shape of the preflight phase's stdout.
#[derive(Debug, Deserialize)]
struct PreflightReport {
    /// Whether execution may proceed.
    ok: bool,
    /// Exact reason when `ok` is false.
    #[serde(default)]
    error: Option<String>,
    /// Top-level package that could not be located.
    #[serde(default)]
    missing: Option<String>,
    /// Non-fatal observations, such as an unresolved function name.
    #[serde(default)]
    warnings: Vec<String>,
}

impl Runner for PythonRunner {
    fn preflight(&self, target: &RunTarget, limits: &RunLimits, scratch: &Path) -> Preflight {
        let Some(python) = python_executable() else {
            return Preflight::refused(
                "no Python 3 interpreter found; install python3 or set FNSCOPE_PYTHON",
            );
        };
        let label = python.to_string_lossy().into_owned();
        let harness = match write_harness(scratch) {
            Ok(path) => path,
            Err(reason) => return Preflight::refused(reason),
        };

        let mut command = Command::new(&python);
        command
            .arg("-I")
            .arg("-B")
            .arg("-u")
            .arg(&harness)
            .arg("preflight")
            .arg("--module")
            .arg(&target.module_path)
            .arg("--root")
            .arg(&target.project_root)
            .arg("--function")
            .arg(&target.function_name)
            .current_dir(scratch)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(class_name) = &target.class_name {
            command.arg("--class-name").arg(class_name);
        }
        apply_clean_env(&mut command, scratch);

        let short_limits = RunLimits {
            timeout: limits.timeout.min(Duration::from_secs(3)),
            ..*limits
        };
        let output = match execute_bounded(command, &short_limits) {
            Ok(output) => output,
            Err(reason) => return Preflight::refused(format!("python '{label}' {reason}")),
        };
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        if !output.status.success() {
            return Preflight::refused(format!(
                "python '{label}' preflight exited with {} ({})",
                output.status,
                first_lines(stderr.trim(), 2)
            ));
        }

        let report: PreflightReport = match serde_json::from_str(&stdout) {
            Ok(report) => report,
            Err(err) => {
                return Preflight::refused(format!(
                    "python '{label}' preflight returned invalid JSON ({err}): {}",
                    first_lines(stdout.trim(), 2)
                ));
            }
        };
        for warning in &report.warnings {
            eprintln!("fnscope python preflight: {warning}");
        }
        if report.ok {
            Preflight::ready()
        } else {
            Preflight::refused(report.error.unwrap_or_else(|| {
                format!(
                    "python '{label}' preflight failed{}",
                    report
                        .missing
                        .map(|name| format!(" (missing '{name}')"))
                        .unwrap_or_default()
                )
            }))
        }
    }

    fn execute(
        &self,
        target: &RunTarget,
        limits: &RunLimits,
        scratch: &Path,
    ) -> Result<Envelope, String> {
        let Some(python) = python_executable() else {
            return Err(
                "no Python 3 interpreter found; install python3 or set FNSCOPE_PYTHON".to_owned(),
            );
        };
        let label = python.to_string_lossy().into_owned();
        let harness = write_harness(scratch)?;

        let args_path = scratch.join("args.json");
        let params_path = scratch.join("params.json");
        let receiver_path = scratch.join("receiver.json");
        let calls_path = scratch.join("calls.json");
        let args_bytes =
            serde_json::to_vec(&target.args).map_err(|err| format!("cannot encode args: {err}"))?;
        let params_bytes = serde_json::to_vec(&target.param_names)
            .map_err(|err| format!("cannot encode params: {err}"))?;
        std::fs::write(&args_path, args_bytes)
            .map_err(|err| format!("cannot write args.json: {err}"))?;
        std::fs::write(&params_path, params_bytes)
            .map_err(|err| format!("cannot write params.json: {err}"))?;

        let mut has_receiver = false;
        if let Some(receiver) = &target.receiver_args {
            let receiver_bytes = serde_json::to_vec(receiver)
                .map_err(|err| format!("cannot encode receiver: {err}"))?;
            std::fs::write(&receiver_path, receiver_bytes)
                .map_err(|err| format!("cannot write receiver.json: {err}"))?;
            has_receiver = true;
        }
        if let Some(calls) = &target.calls {
            let calls_bytes =
                serde_json::to_vec(calls).map_err(|err| format!("cannot encode calls: {err}"))?;
            std::fs::write(&calls_path, calls_bytes)
                .map_err(|err| format!("cannot write calls.json: {err}"))?;
        }

        let timeout_ms = limits.timeout.as_millis().min(u128::from(u64::MAX)) as u64;
        let mut command = Command::new(&python);
        command
            .arg("-I")
            .arg("-B")
            .arg("-u")
            .arg(&harness)
            .arg("run")
            .arg("--module")
            .arg(&target.module_path)
            .arg("--root")
            .arg(&target.project_root)
            .arg("--function")
            .arg(&target.function_name)
            .arg("--args")
            .arg(&args_path)
            .arg("--params")
            .arg(&params_path)
            .arg("--max-output")
            .arg(limits.max_output_bytes.to_string())
            .arg("--max-memory")
            .arg(limits.max_memory_bytes.to_string())
            .arg("--timeout-ms")
            .arg(timeout_ms.to_string())
            .current_dir(scratch)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(class_name) = &target.class_name {
            command.arg("--class-name").arg(class_name);
        }
        if has_receiver {
            command.arg("--receiver").arg(&receiver_path);
        }
        if target.calls.is_some() {
            command.arg("--calls").arg(&calls_path);
        }
        apply_clean_env(&mut command, scratch);

        let output =
            super::sandbox::run_bounded(InvokeMode::Python, command, limits, target, scratch)
                .map_err(|reason| format!("python '{label}' {reason}"))?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        if !output.status.success() {
            return Err(format!(
                "python '{label}' exited with {} ({})",
                output.status,
                first_lines(stderr.trim(), 3)
            ));
        }

        // Strict parse: serde rejects trailing text, so a target that somehow wrote
        // past the capture cannot masquerade as a valid envelope.
        serde_json::from_str(&stdout).map_err(|err| {
            format!(
                "python '{label}' returned invalid JSON ({err}): {}",
                first_lines(stdout.trim(), 2)
            )
        })
    }
}

/// Picks the interpreter once per call; an explicit override always wins.
fn python_executable() -> Option<OsString> {
    if let Some(value) = std::env::var_os("FNSCOPE_PYTHON") {
        if !value.is_empty() {
            return Some(value);
        }
    }
    for candidate in ["python3", "python"] {
        let name = OsString::from(candidate);
        if python_major(&name) == Some(3) {
            return Some(name);
        }
    }
    None
}

/// Returns the major version reported by an interpreter, if it answers.
fn python_major(python: &OsString) -> Option<u32> {
    let limits = RunLimits {
        timeout: Duration::from_secs(3),
        ..RunLimits::default()
    };
    let mut command = Command::new(python);
    command
        .arg("-c")
        .arg("import sys; print(sys.version_info[0])")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let output = execute_bounded(command, &limits).ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse::<u32>()
        .ok()
}

/// Writes the embedded harness into the private scratch directory.
fn write_harness(scratch: &Path) -> Result<PathBuf, String> {
    let path = scratch.join("fnscope_harness.py");
    std::fs::write(&path, PYTHON_HARNESS)
        .map_err(|err| format!("cannot write the Python harness: {err}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(path)
}

/// Keeps diagnostics readable when a failed interpreter dumps a long traceback.
fn first_lines(text: &str, count: usize) -> String {
    text.lines().take(count).collect::<Vec<_>>().join(" | ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use std::time::Instant;

    /// Fixture root under the repository's `tests/fixtures`.
    fn fixture_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/python_runner")
            .canonicalize()
            .expect("python fixture must exist")
    }

    /// Builds a target for one fixture module.
    fn target(module: &str, function: &str, params: &[&str], args: Value) -> RunTarget {
        let root = fixture_root();
        RunTarget {
            module_path: root.join(module),
            project_root: root,
            function_name: function.to_owned(),
            class_name: None,
            receiver_args: None,
            param_names: params.iter().map(|name| (*name).to_owned()).collect(),
            args,
            calls: None,
        }
    }

    /// Builds a method target with an explicit receiver.
    fn target_with_receiver(
        module: &str,
        function: &str,
        class_name: &str,
        receiver_args: Value,
        params: &[&str],
        args: Value,
    ) -> RunTarget {
        let mut target = target(module, function, params, args);
        target.class_name = Some(class_name.to_owned());
        target.receiver_args = Some(receiver_args);
        target
    }

    /// Skips cleanly when the build lane has no Python 3.
    fn require_python() -> Option<OsString> {
        let python = python_executable();
        if python.is_none() {
            eprintln!("SKIP python tests: no Python 3 on PATH and FNSCOPE_PYTHON unset");
        }
        python
    }

    /// Runs the full preflight + execute contract.
    fn invoke(target: &RunTarget, limits: RunLimits) -> Result<Envelope, super::super::Failure> {
        super::super::invoke(
            super::super::super::InvokeMode::Python,
            target,
            &limits,
            &std::env::temp_dir(),
        )
    }

    #[test]
    fn sync_function_returns_json() {
        if require_python().is_none() {
            return;
        }
        let envelope = invoke(
            &target(
                "runner_app.py",
                "add",
                &["a", "b"],
                json!({ "a": 2, "b": 5 }),
            ),
            RunLimits::default(),
        )
        .expect("sync call must run");
        assert!(envelope.ok, "error: {:?}", envelope.error);
        assert_eq!(envelope.data, Some(json!(7)));
    }

    #[test]
    fn async_function_returns_json() {
        if require_python().is_none() {
            return;
        }
        let envelope = invoke(
            &target(
                "runner_app.py",
                "greet",
                &["name"],
                json!({ "name": "Ada" }),
            ),
            RunLimits::default(),
        )
        .expect("async call must run");
        assert!(envelope.ok, "error: {:?}", envelope.error);
        assert_eq!(envelope.data, Some(json!("hi Ada")));
    }

    #[test]
    fn noisy_stdout_never_corrupts_the_envelope() {
        if require_python().is_none() {
            return;
        }
        let envelope = invoke(
            &target("noisy.py", "shout", &["value"], json!({ "value": "hi" })),
            RunLimits::default(),
        )
        .expect("noisy call must still return one envelope");
        assert!(envelope.ok, "error: {:?}", envelope.error);
        assert_eq!(envelope.data, Some(json!("HI")));
        let stdout = envelope
            .trace
            .get("stdout")
            .expect("captured stdout trace entry");
        assert!(
            stdout.output.contains("noise from print"),
            "{}",
            stdout.output
        );
        assert!(
            stdout.output.contains("noise from fd 1"),
            "{}",
            stdout.output
        );
    }

    #[test]
    fn bad_signature_is_a_clean_target_error() {
        if require_python().is_none() {
            return;
        }
        let envelope = invoke(
            &target("runner_app.py", "add", &["a", "b"], json!({ "a": 1 })),
            RunLimits::default(),
        )
        .expect("a bad signature is a target result, not a protocol failure");
        assert!(!envelope.ok);
        let error = envelope.error.unwrap_or_default();
        assert!(error.contains("TypeError"), "unexpected error: {error}");
    }

    #[test]
    fn missing_dependency_names_the_package() {
        if require_python().is_none() {
            return;
        }
        let failure = invoke(
            &target("missing_dep.py", "f", &[], json!({})),
            RunLimits::default(),
        )
        .expect_err("missing dependency must refuse before execution");
        assert_eq!(failure.stage, super::super::Stage::Preflight);
        assert!(
            failure
                .reason
                .contains("module 'missing_dep' imports 'fnscope_missing_dependency_xyz'"),
            "unexpected reason: {}",
            failure.reason
        );
    }

    #[test]
    fn timeout_terminates_the_worker() {
        if require_python().is_none() {
            return;
        }
        let limits = RunLimits {
            timeout: Duration::from_millis(600),
            ..RunLimits::default()
        };
        let started = Instant::now();
        let failure = invoke(&target("loop.py", "spin", &[], json!({})), limits)
            .expect_err("an infinite loop must be killed");
        assert_eq!(failure.stage, super::super::Stage::Execution);
        assert!(
            failure.reason.contains("did not finish"),
            "unexpected reason: {}",
            failure.reason
        );
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "timeout path must stay bounded, took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn target_exception_is_returned_as_text() {
        if require_python().is_none() {
            return;
        }
        let envelope = invoke(
            &target("runner_app.py", "raises", &[], json!({})),
            RunLimits::default(),
        )
        .expect("an exception is a target result");
        assert!(!envelope.ok);
        let error = envelope.error.unwrap_or_default();
        assert!(
            error.contains("ValueError: boom"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn unserializable_return_is_reported() {
        if require_python().is_none() {
            return;
        }
        let envelope = invoke(
            &target("runner_app.py", "unserializable", &[], json!({})),
            RunLimits::default(),
        )
        .expect("serialization failure is a target result");
        assert!(!envelope.ok);
        let error = envelope.error.unwrap_or_default();
        assert!(
            error.contains("not JSON-serializable"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn class_method_runs_with_a_no_argument_receiver() {
        if require_python().is_none() {
            return;
        }
        let envelope = invoke(
            &target(
                "runner_app.py",
                "Greeter.hello",
                &["name"],
                json!({ "name": "Ada" }),
            ),
            RunLimits::default(),
        )
        .expect("class method must run");
        assert!(envelope.ok, "error: {:?}", envelope.error);
        assert_eq!(envelope.data, Some(json!("hi Ada")));
    }

    #[test]
    fn bare_method_name_resolves_when_unique() {
        if require_python().is_none() {
            return;
        }
        // The manifest stores `Greeter.hello` as the bare name `hello`.
        let envelope = invoke(
            &target(
                "runner_app.py",
                "hello",
                &["name"],
                json!({ "name": "Ada" }),
            ),
            RunLimits::default(),
        )
        .expect("a unique method must resolve");
        assert!(envelope.ok, "error: {:?}", envelope.error);
        assert_eq!(envelope.data, Some(json!("hi Ada")));
    }

    #[test]
    fn constructor_with_required_arguments_is_named() {
        if require_python().is_none() {
            return;
        }
        let envelope = invoke(
            &target("runner_app.py", "scale", &["value"], json!({ "value": 2 })),
            RunLimits::default(),
        )
        .expect("the receiver error is a target result");
        assert!(!envelope.ok);
        let error = envelope.error.unwrap_or_default();
        assert!(
            error.contains("cannot construct NeedsFactor") && error.contains("factor"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn receiver_arguments_run_a_stateful_method() {
        if require_python().is_none() {
            return;
        }
        let envelope = invoke(
            &target_with_receiver(
                "runner_app.py",
                "scale",
                "NeedsFactor",
                json!({ "factor": 3 }),
                &["value"],
                json!({ "value": 4 }),
            ),
            RunLimits::default(),
        )
        .expect("a constructed receiver must run");
        assert!(envelope.ok, "error: {:?}", envelope.error);
        assert_eq!(envelope.data, Some(json!(12)));
    }

    #[test]
    fn bad_receiver_arguments_name_the_constructor_error() {
        if require_python().is_none() {
            return;
        }
        let envelope = invoke(
            &target_with_receiver(
                "runner_app.py",
                "scale",
                "NeedsFactor",
                json!({ "factor": 3, "extra": 1 }),
                &["value"],
                json!({ "value": 4 }),
            ),
            RunLimits::default(),
        )
        .expect("a bad constructor is a target result");
        assert!(!envelope.ok);
        let error = envelope.error.unwrap_or_default();
        assert!(
            error.contains("cannot construct NeedsFactor")
                && error.contains("unexpected keyword argument 'extra'"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn class_name_disambiguates_a_shared_method_name() {
        if require_python().is_none() {
            return;
        }
        let ambiguous = invoke(
            &target("runner_app.py", "run", &[], json!({})),
            RunLimits::default(),
        )
        .expect("ambiguity is a target result");
        assert!(!ambiguous.ok);
        let error = ambiguous.error.unwrap_or_default();
        assert!(
            error.contains("defined on multiple classes")
                && error.contains("Alpha")
                && error.contains("Beta"),
            "unexpected error: {error}"
        );

        let chosen = invoke(
            &target_with_receiver("runner_app.py", "run", "Beta", json!({}), &[], json!({})),
            RunLimits::default(),
        )
        .expect("an explicit class must resolve");
        assert!(chosen.ok, "error: {:?}", chosen.error);
        assert_eq!(chosen.data, Some(json!("beta")));
    }

    #[test]
    fn stateful_class_sequence_reuses_one_instance() {
        if require_python().is_none() {
            return;
        }
        use fnscope_model::InvokeCall;
        let mut sequence = target("runner_app.py", "add", &["amount"], json!({ "amount": 5 }));
        sequence.class_name = Some("Counter".to_owned());
        sequence.receiver_args = Some(json!({ "start": 10 }));
        sequence.calls = Some(vec![
            InvokeCall {
                method: "add".to_owned(),
                args: json!({ "amount": 5 }),
            },
            InvokeCall {
                method: "read".to_owned(),
                args: json!({}),
            },
        ]);
        let envelope = invoke(&sequence, RunLimits::default()).expect("stateful sequence must run");
        assert!(envelope.ok, "error: {:?}", envelope.error);
        let data = envelope.data.expect("sequence data");
        assert_eq!(data["steps"][0]["data"], 15);
        assert_eq!(data["steps"][1]["data"], 15);
        assert_eq!(data["finalState"]["value"], 15);
    }

    #[test]
    fn dataclass_return_serializes_for_tool_sequences() {
        if require_python().is_none() {
            return;
        }
        let envelope = invoke(
            &target(
                "runner_app.py",
                "make_box",
                &["value"],
                json!({ "value": 7 }),
            ),
            RunLimits::default(),
        )
        .expect("dataclass result must serialize");
        assert!(envelope.ok, "error: {:?}", envelope.error);
        assert_eq!(envelope.data, Some(json!({ "value": 7 })));
    }

    #[test]
    fn unknown_class_name_is_reported_exactly() {
        if require_python().is_none() {
            return;
        }
        let envelope = invoke(
            &target_with_receiver(
                "runner_app.py",
                "run",
                "MissingClass",
                json!({}),
                &[],
                json!({}),
            ),
            RunLimits::default(),
        )
        .expect("a missing class is a target result");
        assert!(!envelope.ok);
        let error = envelope.error.unwrap_or_default();
        assert!(
            error.contains("class 'MissingClass' was not found"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn sandbox_blocks_network_and_project_writes() {
        if super::super::sandbox::active().is_none() {
            eprintln!("SKIP sandbox probes: FNSCOPE_SANDBOX is not enabled");
            return;
        }
        if require_python().is_none() {
            return;
        }

        let tmp = invoke(
            &target("sandbox.py", "write_tmp", &[], json!({})),
            RunLimits::default(),
        )
        .expect("tmp write must run");
        assert!(tmp.ok, "error: {:?}", tmp.error);
        assert_eq!(tmp.data, Some(json!("wrote")));

        let project = invoke(
            &target("sandbox.py", "write_project", &[], json!({})),
            RunLimits::default(),
        )
        .expect("project probe must run");
        assert!(project.ok, "error: {:?}", project.error);
        let project_result = project.data.unwrap_or_default();
        assert_ne!(project_result, json!("wrote"), "project mount was writable");

        let network = invoke(
            &target("sandbox.py", "network", &[], json!({})),
            RunLimits::default(),
        )
        .expect("network probe must run");
        assert!(network.ok, "error: {:?}", network.error);
        assert_ne!(
            network.data,
            Some(json!("connected")),
            "network was reachable"
        );
    }

    #[test]
    fn host_environment_is_not_forwarded() {
        if require_python().is_none() {
            return;
        }
        let key = "FNSCOPE_TEST_SECRET_TOKEN";
        std::env::set_var(key, "do-not-leak");
        let envelope = invoke(
            &target("runner_app.py", "read_env", &["key"], json!({ "key": key })),
            RunLimits::default(),
        )
        .expect("env probe must run");
        std::env::remove_var(key);
        assert!(envelope.ok, "error: {:?}", envelope.error);
        assert_ne!(envelope.data, Some(json!("do-not-leak")));
        assert!(
            envelope.data.is_none() || envelope.data == Some(Value::Null),
            "secret crossed the boundary: {:?}",
            envelope.data
        );
    }
}

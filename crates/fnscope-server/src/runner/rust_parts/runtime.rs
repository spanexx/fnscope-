use std::ffi::OsString;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::super::sandbox;
use super::super::{
    apply_clean_env, execute_bounded, Envelope, Preflight, RunLimits, RunTarget, Runner,
};
use crate::InvokeMode;

use super::core::*;
use super::helpers::*;

/// Keep diagnostics readable when the toolchain dumps a long error.
pub(super) fn first_lines(text: &str, count: usize) -> String {
    text.lines().take(count).collect::<Vec<_>>().join(" | ")
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use crate::runner::{invoke, Failure, Stage};
    use crate::InvokeMode;
    use serde_json::{json, Value};
    use std::time::Instant;

    /// Fixture root under the repository's `tests/fixtures`.
    fn fixture_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/rust_runner")
            .canonicalize()
            .expect("rust fixture must exist")
    }

    /// Skips cleanly when the build lane has no Rust toolchain.
    fn require_rust() -> bool {
        if tool_version(&cargo_executable(), "cargo").is_ok()
            && tool_version(&rustc_executable(), "rustc").is_ok()
        {
            true
        } else {
            eprintln!("SKIP rust runner tests: cargo/rustc are not on PATH");
            false
        }
    }

    /// Builds one target against the shared fixture crate.
    fn target(function: &str, params: &[&str], args: Value) -> RunTarget {
        let root = fixture_root();
        RunTarget {
            module_path: root.join("src").join("lib.rs"),
            project_root: root,
            function_name: function.to_owned(),
            class_name: None,
            receiver_args: None,
            param_names: params.iter().map(|name| (*name).to_owned()).collect(),
            args,
            calls: None,
        }
    }

    /// Runs the full preflight + execute contract.
    fn run(target: &RunTarget, limits: RunLimits) -> Result<Envelope, Failure> {
        invoke(InvokeMode::Rust, target, &limits, &std::env::temp_dir())
    }

    #[test]
    fn public_function_runs() {
        if !require_rust() {
            return;
        }
        let envelope = run(
            &target("add", &["a", "b"], json!({ "a": 2, "b": 3 })),
            RunLimits::default(),
        )
        .expect("add must run");
        assert!(envelope.ok, "error: {:?}", envelope.error);
        assert_eq!(envelope.data, Some(json!(5)));
    }

    #[test]
    fn bool_parameter_runs() {
        if !require_rust() {
            return;
        }
        let envelope = run(
            &target("flag", &["value"], json!({ "value": true })),
            RunLimits::default(),
        )
        .expect("flag must run");
        assert!(envelope.ok, "error: {:?}", envelope.error);
        assert_eq!(envelope.data, Some(json!(false)));
    }

    #[test]
    fn wide_primitive_parameters_run() {
        if !require_rust() {
            return;
        }
        let envelope = run(
            &target(
                "wide",
                &["a", "b", "c", "d", "e"],
                json!({ "a": -2, "b": 3, "c": 4, "d": -5, "e": "x" }),
            ),
            RunLimits::default(),
        )
        .expect("wide must run");
        assert!(envelope.ok, "error: {:?}", envelope.error);
        assert_eq!(envelope.data, Some(json!("-2:3:4:-5:x")));
    }

    #[test]
    fn noisy_stdout_is_captured() {
        if !require_rust() {
            return;
        }
        let envelope = run(
            &target("shout", &["text"], json!({ "text": "hi" })),
            RunLimits::default(),
        )
        .expect("shout must run");
        assert!(envelope.ok, "error: {:?}", envelope.error);
        assert_eq!(envelope.data, Some(json!("HI")));
        let stdout = envelope
            .trace
            .get("stdout")
            .expect("captured stdout trace entry");
        assert!(stdout.output.contains("rust noise"), "{}", stdout.output);
    }

    #[test]
    fn private_function_is_refused() {
        if !require_rust() {
            return;
        }
        let failure = run(
            &target("hidden", &["value"], json!({ "value": 1 })),
            RunLimits::default(),
        )
        .expect_err("private functions must refuse");
        assert_eq!(failure.stage, Stage::Preflight);
        assert!(
            failure.reason.contains("private"),
            "unexpected reason: {}",
            failure.reason
        );
    }

    #[test]
    fn unsupported_signature_is_refused() {
        if !require_rust() {
            return;
        }
        let bad = run(
            &target("bad", &["values"], json!({ "values": [] })),
            RunLimits::default(),
        )
        .expect_err("unsupported types must refuse");
        assert_eq!(bad.stage, Stage::Preflight);
        assert!(
            bad.reason.contains("unsupported type") && bad.reason.contains("Vec<i64>"),
            "unexpected reason: {}",
            bad.reason
        );

        let later = run(
            &target("later", &["value"], json!({ "value": 1 })),
            RunLimits::default(),
        )
        .expect_err("async must refuse");
        assert!(later.reason.contains("async"), "{}", later.reason);

        let generic = run(
            &target("generic", &["value"], json!({ "value": 1 })),
            RunLimits::default(),
        )
        .expect_err("generics must refuse");
        assert!(generic.reason.contains("generic"), "{}", generic.reason);
    }

    #[test]
    fn panic_is_a_target_error() {
        if !require_rust() {
            return;
        }
        let envelope = run(&target("boom", &[], json!({})), RunLimits::default())
            .expect("panic is a target result");
        assert!(!envelope.ok);
        assert!(
            envelope.error.unwrap_or_default().contains("panic: boom"),
            "unexpected envelope"
        );
    }

    #[test]
    fn timeout_is_bounded() {
        if !require_rust() {
            return;
        }
        let limits = RunLimits {
            timeout: Duration::from_millis(600),
            ..RunLimits::default()
        };
        let started = Instant::now();
        let failure =
            run(&target("spin", &[], json!({})), limits).expect_err("spin must hit the deadline");
        assert_eq!(failure.stage, Stage::Execution);
        assert!(
            failure.reason.contains("did not finish"),
            "unexpected reason: {}",
            failure.reason
        );
        assert!(
            started.elapsed() < Duration::from_secs(180),
            "compile budget plus runtime deadline exceeded, took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn workspace_lock_is_found_above_a_nested_crate() {
        let root = std::env::temp_dir().join(unique_package());
        let nested = root.join("crates").join("app");
        std::fs::create_dir_all(&nested).expect("create nested crate");
        std::fs::write(root.join("Cargo.lock"), "").expect("write lock");
        assert_eq!(workspace_lock(&nested), Some(root.join("Cargo.lock")));
        let _ = std::fs::remove_dir_all(&root);
    }
}

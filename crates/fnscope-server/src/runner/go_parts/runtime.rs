use std::ffi::OsString;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use super::super::sandbox;
use super::super::{
    apply_clean_env, execute_bounded, Envelope, Preflight, RunLimits, RunTarget, Runner,
};
use crate::InvokeMode;

use super::core::*;
use super::helpers::*;

/// Generate main.go with typed argument decoding and captured stdout.
pub(super) fn harness_main(target: &RunTarget, analysis: &GoAnalysis) -> String {
    let json_names: Vec<String> = if target.param_names.len() == analysis.params.len() {
        target.param_names.clone()
    } else {
        analysis
            .params
            .iter()
            .map(|param| param.name.clone())
            .collect()
    };
    let mut main = String::new();
    main.push_str(
        r#"package main

import (
	"bytes"
	"encoding/json"
	"fmt"
	"os"
)

type envelope struct {
	Ok    bool                   `json:"ok"`
	Data  interface{}            `json:"data"`
	Error *string                `json:"error"`
	Trace map[string]interface{} `json:"trace"`
}

func main() {
	original := os.Stdout
	readEnd, writeEnd, pipeErr := os.Pipe()
	if pipeErr != nil {
		message := pipeErr.Error()
		_ = json.NewEncoder(original).Encode(envelope{Ok: false, Data: nil, Error: &message, Trace: map[string]interface{}{}})
		return
	}
	os.Stdout = writeEnd
	captured := make(chan string, 1)
	go func() {
		var buffer bytes.Buffer
		chunk := make([]byte, 65536)
		for {
			read, readErr := readEnd.Read(chunk)
			if read > 0 && buffer.Len() < 16384 {
				remaining := 16384 - buffer.Len()
				if read > remaining {
					read = remaining
				}
				buffer.Write(chunk[:read])
			}
			if readErr != nil {
				break
			}
		}
		_ = readEnd.Close()
		captured <- buffer.String()
	}()
	done := false
	finish := func(ok bool, data interface{}, errText *string) {
		if done {
			return
		}
		done = true
		os.Stdout = original
		_ = writeEnd.Close()
		stdout := <-captured
		trace := map[string]interface{}{}
		if stdout != "" {
			trace["stdout"] = map[string]interface{}{"status": "stdout", "output": stdout}
		}
		_ = json.NewEncoder(original).Encode(envelope{Ok: ok, Data: data, Error: errText, Trace: trace})
	}
	defer func() {
		if recovered := recover(); recovered != nil {
			message := fmt.Sprintf("panic: %v", recovered)
			finish(false, nil, &message)
		}
	}()

	raw, readErr := os.ReadFile(os.Args[1])
	if readErr != nil {
		message := readErr.Error()
		finish(false, nil, &message)
		return
	}
	var args map[string]json.RawMessage
	if unmarshalErr := json.Unmarshal(raw, &args); unmarshalErr != nil {
		message := unmarshalErr.Error()
		finish(false, nil, &message)
		return
	}
"#,
    );
    for (index, param) in analysis.params.iter().enumerate() {
        let _ = writeln!(
            main,
            "\traw{index}, ok{index} := args[{}]\n\tif !ok{index} {{\n\t\tmessage := \"missing argument '{}'\"\n\t\tfinish(false, nil, &message)\n\t\treturn\n\t}}\n\tvar arg{index} {}\n\tif unmarshalErr := json.Unmarshal(raw{index}, &arg{index}); unmarshalErr != nil {{\n\t\tmessage := unmarshalErr.Error()\n\t\tfinish(false, nil, &message)\n\t\treturn\n\t}}",
            go_string(&json_names[index]),
            param.name,
            param.ty
        );
    }
    let call_args = (0..analysis.params.len())
        .map(|index| format!("arg{index}"))
        .collect::<Vec<_>>()
        .join(", ");
    if let Some(receiver) = &analysis.receiver {
        let _ = writeln!(
            main,
            "\tvar receiver target.{}\n\tif len(os.Args) > 2 {{\n\t\trawReceiver, readErr := os.ReadFile(os.Args[2])\n\t\tif readErr != nil {{\n\t\t\tmessage := readErr.Error()\n\t\t\tfinish(false, nil, &message)\n\t\t\treturn\n\t\t}}\n\t\tif unmarshalErr := json.Unmarshal(rawReceiver, &receiver); unmarshalErr != nil {{\n\t\t\tmessage := unmarshalErr.Error()\n\t\t\tfinish(false, nil, &message)\n\t\t\treturn\n\t\t}}\n\t}}",
            receiver.ty
        );
    }
    let target_expr = if analysis.receiver.is_some() {
        "receiver"
    } else {
        "target"
    };
    if analysis.returns.is_some() {
        let _ = writeln!(
            main,
            "\tresult := {target_expr}.{}({call_args})\n\tfinish(true, result, nil)",
            target.function_name
        );
    } else {
        let _ = writeln!(
            main,
            "\t{target_expr}.{}({call_args})\n\tfinish(true, nil, nil)",
            target.function_name
        );
    }
    main.push_str("}\n");
    main = main.replacen(
        "import (\n\t\"bytes\"",
        &format!(
            "import (\n\t\"bytes\"\n\ttarget {}",
            go_string(&analysis.import_path)
        ),
        1,
    );
    main
}

/// JSON/Go string literal for an import path or message.
pub(super) fn go_string(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Parse exactly one envelope from stdout.
pub(super) fn strict_envelope(stdout: &str) -> Result<Envelope, String> {
    serde_json::from_str(stdout).map_err(|err| {
        format!(
            "returned invalid JSON ({err}): {}",
            first_lines(stdout.trim(), 2)
        )
    })
}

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
            .join("../../tests/fixtures/go_runner")
            .canonicalize()
            .expect("go fixture must exist")
    }

    /// Skips cleanly when the build lane has no Go.
    fn require_go() -> bool {
        if go_version(&go_executable()).is_ok() {
            true
        } else {
            eprintln!("SKIP go runner tests: go is not on PATH and FNSCOPE_GO is unset");
            false
        }
    }

    /// Builds one target against the shared fixture package.
    fn target(function: &str, params: &[&str], args: Value) -> RunTarget {
        let root = fixture_root();
        RunTarget {
            module_path: root.join("math.go"),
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
        invoke(InvokeMode::Go, target, &limits, &std::env::temp_dir())
    }

    #[test]
    fn exported_function_runs() {
        if !require_go() {
            return;
        }
        let envelope = run(
            &target("Add", &["a", "b"], json!({ "a": 2, "b": 3 })),
            RunLimits::default(),
        )
        .expect("Add must run");
        assert!(envelope.ok, "error: {:?}", envelope.error);
        assert_eq!(envelope.data, Some(json!(5)));
    }

    #[test]
    fn bool_and_int64_parameters_run() {
        if !require_go() {
            return;
        }
        let flag = run(
            &target("Flag", &["value"], json!({ "value": true })),
            RunLimits::default(),
        )
        .expect("Flag must run");
        assert!(flag.ok, "error: {:?}", flag.error);
        assert_eq!(flag.data, Some(json!(false)));

        let big = run(
            &target("Big", &["value"], json!({ "value": 21 })),
            RunLimits::default(),
        )
        .expect("Big must run");
        assert!(big.ok, "error: {:?}", big.error);
        assert_eq!(big.data, Some(json!(42)));
    }

    #[test]
    fn wide_primitives_run() {
        if !require_go() {
            return;
        }
        let envelope = run(
            &target(
                "Wide",
                &["a", "b", "c"],
                json!({ "a": 2, "b": 3, "c": 0.5 }),
            ),
            RunLimits::default(),
        )
        .expect("Wide must run");
        assert!(envelope.ok, "error: {:?}", envelope.error);
        assert_eq!(envelope.data, Some(json!(5.5)));
    }

    #[test]
    fn pointer_method_receives_json_state() {
        if !require_go() {
            return;
        }
        let mut method = target("Increment", &["n"], json!({ "n": 5 }));
        method.class_name = Some("Counter".to_owned());
        method.receiver_args = Some(json!({ "Total": 10 }));
        let envelope = run(&method, RunLimits::default()).expect("Counter.Increment must run");
        assert!(envelope.ok, "error: {:?}", envelope.error);
        assert_eq!(envelope.data, Some(json!(15)));
    }

    #[test]
    fn method_needs_a_class_name() {
        if !require_go() {
            return;
        }
        let failure = run(
            &target("Increment", &["n"], json!({ "n": 1 })),
            RunLimits::default(),
        )
        .expect_err("a bare method name must refuse without a class");
        assert_eq!(failure.stage, Stage::Preflight);
        assert!(
            failure.reason.contains("needs a class name"),
            "unexpected reason: {}",
            failure.reason
        );
    }

    #[test]
    fn noisy_stdout_is_captured() {
        if !require_go() {
            return;
        }
        let envelope = run(
            &target("Noisy", &["text"], json!({ "text": "hi" })),
            RunLimits::default(),
        )
        .expect("Noisy must run");
        assert!(envelope.ok, "error: {:?}", envelope.error);
        assert_eq!(envelope.data, Some(json!("HI")));
        let stdout = envelope
            .trace
            .get("stdout")
            .expect("captured stdout trace entry");
        assert!(stdout.output.contains("go noise"), "{}", stdout.output);
    }

    #[test]
    fn unexported_function_is_refused() {
        if !require_go() {
            return;
        }
        let failure = run(
            &target("hidden", &["value"], json!({ "value": 1 })),
            RunLimits::default(),
        )
        .expect_err("unexported functions must refuse");
        assert_eq!(failure.stage, Stage::Preflight);
        assert!(
            failure.reason.contains("unexported"),
            "unexpected reason: {}",
            failure.reason
        );
    }

    #[test]
    fn unsupported_signature_is_refused() {
        if !require_go() {
            return;
        }
        let failure = run(
            &target("Bad", &["values"], json!({ "values": {} })),
            RunLimits::default(),
        )
        .expect_err("unsupported types must refuse");
        assert_eq!(failure.stage, Stage::Preflight);
        assert!(
            failure.reason.contains("unsupported type")
                && failure.reason.contains("map[string]int"),
            "unexpected reason: {}",
            failure.reason
        );
    }

    #[test]
    fn panic_is_a_target_error() {
        if !require_go() {
            return;
        }
        let envelope = run(&target("Boom", &[], json!({})), RunLimits::default())
            .expect("panic is a target result");
        assert!(!envelope.ok);
        assert!(
            envelope.error.unwrap_or_default().contains("panic: boom"),
            "unexpected envelope"
        );
    }

    #[test]
    fn timeout_is_bounded() {
        if !require_go() {
            return;
        }
        let limits = RunLimits {
            timeout: Duration::from_millis(600),
            ..RunLimits::default()
        };
        let started = Instant::now();
        let failure =
            run(&target("Spin", &[], json!({})), limits).expect_err("Spin must hit the deadline");
        assert_eq!(failure.stage, Stage::Execution);
        assert!(
            failure.reason.contains("did not finish"),
            "unexpected reason: {}",
            failure.reason
        );
        assert!(
            started.elapsed() < Duration::from_secs(90),
            "timeout path must stay within the compile budget plus the runtime deadline, took {:?}",
            started.elapsed()
        );
    }
}

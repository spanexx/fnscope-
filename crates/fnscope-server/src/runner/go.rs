//! Go harness for exported, synchronous functions with simple primitive parameters.
//!
//! A temporary module imports the target package by path, generates typed JSON
//! decoding for each parameter, and emits the shared one-object envelope. The
//! harness is built once with a compile budget, then run under the caller's
//! wall-clock limit so a slow build cannot disguise a slow function.

use std::ffi::OsString;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use super::sandbox;
use super::{apply_clean_env, execute_bounded, Envelope, Preflight, RunLimits, RunTarget, Runner};
use crate::InvokeMode;

/// Go live execution; free functions only for now.
pub(crate) struct GoRunner;

/// One supported parameter in source order.
struct GoParam {
    /// Source parameter name, used only when the manifest names disagree.
    name: String,
    /// A JSON-decodable primitive, such as `string`, `int64` or `float32`.
    ty: String,
}

/// Method receiver resolved from `func (r *Type) Name(...)`.
struct GoReceiver {
    /// Receiver type name without the pointer marker.
    ty: String,
}

/// Static facts needed to generate the harness.
struct GoAnalysis {
    /// Module path from go.mod, such as `example.com/app`.
    module: String,
    /// Directory containing go.mod.
    module_root: PathBuf,
    /// Import path for the target package.
    import_path: String,
    /// `go` directive from the target module, or a safe default.
    go_version: String,
    /// Parameters in source order with supported types.
    params: Vec<GoParam>,
    /// One return type, or None for a void function.
    returns: Option<String>,
    /// Present when the target is a method rather than a free function.
    receiver: Option<GoReceiver>,
}

impl Runner for GoRunner {
    fn preflight(&self, target: &RunTarget, _limits: &RunLimits, _scratch: &Path) -> Preflight {
        let go = go_executable();
        let label = go.to_string_lossy().into_owned();
        let version = match go_version(&go) {
            Ok(version) => version,
            Err(reason) => return Preflight::refused(format!("go '{label}' {reason}")),
        };
        if version < (1, 20) {
            return Preflight::refused(format!(
                "go '{label}' is version {}.{}; Go 1.20 or newer is required",
                version.0, version.1
            ));
        }
        match analyze(target) {
            Ok(_) => Preflight::ready(),
            Err(reason) => Preflight::refused(reason),
        }
    }

    fn execute(
        &self,
        target: &RunTarget,
        limits: &RunLimits,
        scratch: &Path,
    ) -> Result<Envelope, String> {
        let go = go_executable();
        let label = go.to_string_lossy().into_owned();
        let analysis = analyze(target)?;
        let toolchain_env = go_env(&go);
        let harness_dir = scratch.join("go-harness");
        std::fs::create_dir_all(&harness_dir)
            .map_err(|err| format!("cannot create the Go harness directory: {err}"))?;
        let args_path = scratch.join("args.json");
        let args_bytes =
            serde_json::to_vec(&target.args).map_err(|err| format!("cannot encode args: {err}"))?;
        std::fs::write(&args_path, args_bytes)
            .map_err(|err| format!("cannot write args.json: {err}"))?;
        let receiver_path = scratch.join("receiver.json");
        let has_receiver = match target
            .receiver_args
            .as_ref()
            .filter(|value| !value.is_null())
        {
            Some(receiver) => {
                let receiver_bytes = serde_json::to_vec(receiver)
                    .map_err(|err| format!("cannot encode receiver: {err}"))?;
                std::fs::write(&receiver_path, receiver_bytes)
                    .map_err(|err| format!("cannot write receiver.json: {err}"))?;
                true
            }
            None => false,
        };

        std::fs::write(
            harness_dir.join("go.mod"),
            harness_go_mod(
                &analysis,
                &sandbox::project_path(target, &analysis.module_root),
            ),
        )
        .map_err(|err| format!("cannot write go.mod: {err}"))?;
        std::fs::write(harness_dir.join("main.go"), harness_main(target, &analysis))
            .map_err(|err| format!("cannot write main.go: {err}"))?;

        let binary = harness_dir.join(format!(
            "fnscope-go-harness{}",
            std::env::consts::EXE_SUFFIX
        ));
        let mut build = Command::new(&go);
        build
            .arg("build")
            .arg("-o")
            .arg(&binary)
            .arg(".")
            .current_dir(&harness_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        apply_clean_env(&mut build, scratch);
        apply_go_env(&mut build, scratch, &toolchain_env);

        // A cold Go build is not the target's execution time; give it a fixed
        // compile budget, then run the binary under the requested timeout.
        let build_limits = RunLimits {
            timeout: Duration::from_secs(60),
            ..*limits
        };
        let build_output =
            sandbox::run_bounded(InvokeMode::Go, build, &build_limits, target, scratch)
                .map_err(|reason| format!("go '{label}' build {reason}"))?;
        if !build_output.status.success() {
            return Err(format!(
                "go '{label}' build failed with {} ({})",
                build_output.status,
                first_lines(String::from_utf8_lossy(&build_output.stderr).trim(), 3)
            ));
        }

        let mut run = Command::new(&binary);
        run.arg(&args_path)
            .current_dir(scratch)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if has_receiver {
            run.arg(&receiver_path);
        }
        apply_clean_env(&mut run, scratch);
        apply_go_env(&mut run, scratch, &toolchain_env);
        let output = sandbox::run_bounded(InvokeMode::Go, run, limits, target, scratch)
            .map_err(|reason| format!("go '{label}' {reason}"))?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        if !output.status.success() {
            return Err(format!(
                "go '{label}' exited with {} ({})",
                output.status,
                first_lines(stderr.trim(), 3)
            ));
        }
        strict_envelope(&stdout).map_err(|err| format!("go '{label}' {err}"))
    }
}

/// Prefer an explicit Go override, matching the Node and Python lanes.
fn go_executable() -> OsString {
    match std::env::var_os("FNSCOPE_GO") {
        Some(value) if !value.is_empty() => value,
        _ => OsString::from("go"),
    }
}

/// Toolchain caches resolved from the host so a scratch HOME does not force a cold Go build.
struct GoEnv {
    gopath: Option<OsString>,
    gomodcache: Option<OsString>,
    gocache: Option<OsString>,
}

/// Reads the host Go cache paths once per invocation.
fn go_env(go: &OsString) -> GoEnv {
    let output = Command::new(go)
        .args(["env", "GOCACHE", "GOMODCACHE", "GOPATH"])
        .output();
    let mut lines = output
        .ok()
        .filter(|output| output.status.success())
        .map(|output| {
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .map(|line| line.trim().to_owned())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
        .into_iter();
    GoEnv {
        gocache: lines
            .next()
            .filter(|line| !line.is_empty())
            .map(OsString::from),
        gomodcache: lines
            .next()
            .filter(|line| !line.is_empty())
            .map(OsString::from),
        gopath: lines
            .next()
            .filter(|line| !line.is_empty())
            .map(OsString::from),
    }
}

/// Pass the caches the toolchain needs without inheriting arbitrary host secrets.
fn apply_go_env(command: &mut Command, scratch: &Path, env: &GoEnv) {
    if let Some(value) = &env.gopath {
        command.env("GOPATH", value);
    }
    if let Some(value) = &env.gomodcache {
        command.env("GOMODCACHE", value);
    }
    if let Some(value) = &env.gocache {
        command.env("GOCACHE", value);
    } else {
        command.env("GOCACHE", std::env::temp_dir().join("fnscope-go-cache"));
    }
    command
        .env("GOTOOLCHAIN", "local")
        .env("GOFLAGS", "-mod=mod")
        .env("HOME", scratch);
}

/// Parse `go version go1.25.0 ...` into a major/minor pair.
fn go_version(go: &OsString) -> Result<(u32, u32), String> {
    let limits = RunLimits {
        timeout: Duration::from_secs(5),
        ..RunLimits::default()
    };
    let mut command = Command::new(go);
    command
        .arg("version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let output = execute_bounded(command, &limits)
        .map_err(|reason| format!("did not answer `version` ({reason})"))?;
    if !output.status.success() {
        return Err("did not answer `version`".to_owned());
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let token = text
        .split_whitespace()
        .find(|token| {
            token
                .strip_prefix("go")
                .and_then(|rest| rest.chars().next())
                .map(|first| first.is_ascii_digit())
                .unwrap_or(false)
        })
        .ok_or_else(|| "returned an unreadable version".to_owned())?;
    let version = token.trim_start_matches("go");
    let mut parts = version.split('.');
    let major = parts.next().and_then(|part| part.parse().ok()).unwrap_or(0);
    let minor = parts.next().and_then(|part| part.parse().ok()).unwrap_or(0);
    Ok((major, minor))
}

/// Resolve the module, package import path and supported signature without running Go.
fn analyze(target: &RunTarget) -> Result<GoAnalysis, String> {
    let file = &target.module_path;
    let source = std::fs::read_to_string(file)
        .map_err(|err| format!("cannot read {}: {err}", file.display()))?;
    let package = package_name(&source)?;
    if package == "main" {
        return Err(
            "package main is not importable; live Go execution needs a library package".to_owned(),
        );
    }
    let module_root = find_go_mod(file)?;
    let module = module_name(&module_root)?;
    let package_dir = file
        .parent()
        .ok_or_else(|| "the Go module path has no parent directory".to_owned())?;
    let relative = package_dir
        .strip_prefix(&module_root)
        .map_err(|_| "the Go package lies outside its module root".to_owned())?;
    let import_path = if relative.as_os_str().is_empty() {
        module.clone()
    } else {
        let suffix = relative
            .components()
            .map(|part| part.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        format!("{module}/{suffix}")
    };
    let (params, returns, receiver) =
        parse_function(&source, &target.function_name, target.class_name.as_deref())?;
    let go_version = module_go_version(&module_root).unwrap_or_else(|| "1.20".to_owned());
    Ok(GoAnalysis {
        module,
        module_root,
        import_path,
        go_version,
        params,
        returns,
        receiver,
    })
}

/// Walk up from the target file until a go.mod appears.
fn find_go_mod(file: &Path) -> Result<PathBuf, String> {
    let mut current = file.parent();
    while let Some(dir) = current {
        if dir.join("go.mod").is_file() {
            return Ok(dir.to_path_buf());
        }
        current = dir.parent();
    }
    Err(format!(
        "no go.mod found above {}; a Go module is required for live execution",
        file.display()
    ))
}

/// Read the module path from go.mod.
fn module_name(root: &Path) -> Result<String, String> {
    let text = std::fs::read_to_string(root.join("go.mod"))
        .map_err(|err| format!("cannot read go.mod: {err}"))?;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("module ") {
            let name = rest.split_whitespace().next().unwrap_or("");
            let name = name.trim_matches('"').trim_matches('`');
            if !name.is_empty() {
                return Ok(name.to_owned());
            }
        }
    }
    Err("go.mod has no module directive".to_owned())
}

/// Read the optional `go` directive; the harness copies it to avoid a toolchain bump.
fn module_go_version(root: &Path) -> Option<String> {
    let text = std::fs::read_to_string(root.join("go.mod")).ok()?;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("go ") {
            let version = rest.split_whitespace().next().unwrap_or("");
            if !version.is_empty() {
                return Some(version.to_owned());
            }
        }
    }
    None
}

/// Read the package clause.
fn package_name(source: &str) -> Result<String, String> {
    for line in source.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("package ") {
            let name = rest.split_whitespace().next().unwrap_or("");
            let name = name.split(';').next().unwrap_or(name);
            if !name.is_empty() {
                return Ok(name.to_owned());
            }
        }
    }
    Err("the Go source has no package clause".to_owned())
}

/// Find the target function or method and statically validate its signature.
fn parse_function(
    source: &str,
    name: &str,
    class_name: Option<&str>,
) -> Result<(Vec<GoParam>, Option<String>, Option<GoReceiver>), String> {
    let mut offset = 0;
    for line in source.split_inclusive('\n') {
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        if let Some(after_func) = trimmed.strip_prefix("func ") {
            let after_trim = after_func.trim_start();
            let leading = after_func.len() - after_trim.len();
            let start = offset + indent + "func ".len() + leading;

            if after_trim.starts_with('(') {
                // A method declaration: `func (r *Type) Name(...)`.
                let close = matching_paren(source, start).ok_or_else(|| {
                    format!("method '{name}' has an unclosed receiver declaration")
                })?;
                let receiver_text = source[start + 1..close].trim();
                let rest = &source[close + 1..];
                let rest_trim = rest.trim_start();
                let method_name = identifier(rest_trim);
                if method_name != name {
                    offset += line.len();
                    continue;
                }
                let Some(expected) = class_name else {
                    return Err(format!(
                        "method '{name}' needs a class name; the invoke request must name its receiver type"
                    ));
                };
                let receiver_type = receiver_type_name(receiver_text)?;
                if receiver_type != expected {
                    offset += line.len();
                    continue;
                }
                if !method_name
                    .chars()
                    .next()
                    .map(|ch| ch.is_uppercase())
                    .unwrap_or(false)
                {
                    return Err(format!(
                        "method '{name}' is unexported; Go live execution requires an exported method"
                    ));
                }
                let name_end = close + 1 + (rest.len() - rest_trim.len()) + method_name.len();
                let (params, returns) = parse_signature(source, name_end, name)?;
                return Ok((params, returns, Some(GoReceiver { ty: receiver_type })));
            } else {
                let fn_name = identifier(after_trim);
                if fn_name == name {
                    // A class-qualified target must resolve to a method, not a
                    // same-named package function.
                    if class_name.is_some() {
                        offset += line.len();
                        continue;
                    }
                    if !fn_name
                        .chars()
                        .next()
                        .map(|ch| ch.is_uppercase())
                        .unwrap_or(false)
                    {
                        return Err(format!(
                            "function '{name}' is unexported; Go live execution requires an exported function"
                        ));
                    }
                    let name_end = start + fn_name.len();
                    let (params, returns) = parse_signature(source, name_end, name)?;
                    return Ok((params, returns, None));
                }
            }
        }
        offset += line.len();
    }

    if let Some(class_name) = class_name {
        return Err(format!(
            "method '{class_name}.{name}' was not found in the target file"
        ));
    }
    if !name
        .chars()
        .next()
        .map(|ch| ch.is_uppercase())
        .unwrap_or(false)
    {
        return Err(format!(
            "function '{name}' is unexported; Go live execution requires an exported function"
        ));
    }
    Err(format!(
        "function '{name}' was not found in the target file"
    ))
}

/// Read the receiver type from `(r *Type)` / `(r Type)` and reject generics.
fn receiver_type_name(text: &str) -> Result<String, String> {
    let ty = text.split_whitespace().last().unwrap_or(text);
    let ty = ty.trim_start_matches('*');
    if ty.is_empty() || ty.contains('[') || !ty.chars().all(|ch| ch.is_alphanumeric() || ch == '_')
    {
        return Err(format!(
            "receiver type '{text}' is not supported; use a simple named struct"
        ));
    }
    Ok(ty.to_owned())
}

/// Parse the parameter list and return clause after a function or method name.
fn parse_signature(
    source: &str,
    name_end: usize,
    name: &str,
) -> Result<(Vec<GoParam>, Option<String>), String> {
    let open = skip_ws(source, name_end);
    if source[open..].starts_with('[') {
        return Err(format!(
            "generic function or method '{name}' is not supported yet"
        ));
    }
    if !source[open..].starts_with('(') {
        return Err(format!("function '{name}' has no parameter list"));
    }
    let close = matching_paren(source, open)
        .ok_or_else(|| format!("function '{name}' has an unclosed parameter list"))?;
    let params = parse_params(&source[open + 1..close])?;
    let rest = source[close + 1..].trim_start();
    let ret_text = rest.split('{').next().unwrap_or("").trim();
    let returns = parse_return(ret_text)?;
    Ok((params, returns))
}

/// Parse a parameter list, including grouped names such as `a, b int`.
fn parse_params(text: &str) -> Result<Vec<GoParam>, String> {
    let mut pending: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for part in split_top_level(text, ',') {
        let item = part.trim();
        if item.is_empty() {
            continue;
        }
        if item.starts_with("...") {
            return Err("variadic parameters are not supported yet".to_owned());
        }
        let tokens: Vec<&str> = item.split_whitespace().collect();
        if tokens.len() == 1 {
            pending.push(tokens[0].to_owned());
            continue;
        }
        let ty = tokens[tokens.len() - 1].to_owned();
        let name = tokens[..tokens.len() - 1].join(" ");
        if name.is_empty() || name.contains(' ') {
            return Err("unnamed or grouped parameter names are not supported yet".to_owned());
        }
        pending.push(name);
        for pending_name in pending.drain(..) {
            if pending_name == "_" {
                return Err("blank parameters are not supported yet".to_owned());
            }
            if !is_supported_param_type(&ty) {
                return Err(format!(
                    "parameter '{pending_name}' has unsupported type '{ty}'; supported: string, bool, int/uint widths, float32, float64, byte, rune"
                ));
            }
            out.push(GoParam {
                name: pending_name,
                ty: ty.clone(),
            });
        }
    }
    if !pending.is_empty() {
        return Err("unnamed parameters are not supported yet".to_owned());
    }
    Ok(out)
}

/// JSON-decodable Go primitives accepted as parameters.
fn is_supported_param_type(ty: &str) -> bool {
    matches!(
        ty,
        "string"
            | "bool"
            | "int"
            | "int8"
            | "int16"
            | "int32"
            | "int64"
            | "uint"
            | "uint8"
            | "uint16"
            | "uint32"
            | "uint64"
            | "uintptr"
            | "float32"
            | "float64"
            | "byte"
            | "rune"
    )
}

/// Parse the return clause; one value is supported, multiple/error returns are not.
fn parse_return(text: &str) -> Result<Option<String>, String> {
    if text.is_empty() {
        return Ok(None);
    }
    let text = text.trim();
    let inner = if text.starts_with('(') {
        let stripped = text
            .strip_prefix('(')
            .and_then(|rest| rest.strip_suffix(')'))
            .unwrap_or(text);
        let parts: Vec<&str> = split_top_level(stripped, ',')
            .into_iter()
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .collect();
        if parts.len() != 1 {
            return Err("multiple return values are not supported yet".to_owned());
        }
        parts[0]
    } else {
        text
    };
    if inner == "error" {
        return Err("error returns are not supported yet".to_owned());
    }
    Ok(Some(inner.to_owned()))
}

/// Index of the `)` matching the `(` at `open`.
fn matching_paren(source: &str, open: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    let mut depth = 0usize;
    let mut index = open;
    while index < bytes.len() {
        match bytes[index] {
            b'(' => depth += 1,
            b')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
        index += 1;
    }
    None
}

/// Skip ASCII whitespace from `start`.
fn skip_ws(source: &str, start: usize) -> usize {
    source[start..]
        .char_indices()
        .find(|(_, ch)| !ch.is_whitespace())
        .map(|(index, _)| start + index)
        .unwrap_or(source.len())
}

/// Read a Go identifier at the start of `text`.
fn identifier(text: &str) -> &str {
    let end = text
        .char_indices()
        .find(|(_, ch)| !(ch.is_alphanumeric() || *ch == '_'))
        .map(|(index, _)| index)
        .unwrap_or(text.len());
    &text[..end]
}

/// Split a comma list while ignoring nested brackets, parentheses and braces.
fn split_top_level(text: &str, separator: char) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = 0usize;
    for (index, ch) in text.char_indices() {
        match ch {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
        if ch == separator && depth == 0 {
            out.push(&text[start..index]);
            start = index + ch.len_utf8();
        }
    }
    out.push(&text[start..]);
    out
}

/// Build the temporary module that imports the target package by path.
fn harness_go_mod(analysis: &GoAnalysis, module_replace: &str) -> String {
    format!(
        "module fnscope_go_harness\n\ngo {}\n\nrequire {} v0.0.0\n\nreplace {} => \"{}\"\n",
        analysis.go_version,
        analysis.module,
        analysis.module,
        module_replace.replace('\\', "/")
    )
}

/// Generate main.go with typed argument decoding and captured stdout.
fn harness_main(target: &RunTarget, analysis: &GoAnalysis) -> String {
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
fn go_string(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Parse exactly one envelope from stdout.
fn strict_envelope(stdout: &str) -> Result<Envelope, String> {
    serde_json::from_str(stdout).map_err(|err| {
        format!(
            "returned invalid JSON ({err}): {}",
            first_lines(stdout.trim(), 2)
        )
    })
}

/// Keep diagnostics readable when the toolchain dumps a long error.
fn first_lines(text: &str, count: usize) -> String {
    text.lines().take(count).collect::<Vec<_>>().join(" | ")
}

#[cfg(test)]
mod tests {
    use super::*;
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

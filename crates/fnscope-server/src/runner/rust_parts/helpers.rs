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
use super::runtime::*;

/// Find a top-level `pub fn` and validate its supported signature.
pub(super) fn parse_function(source: &str, name: &str) -> Result<(Vec<RustParam>, bool), String> {
    for line in source.lines() {
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        let Some(pos) = trimmed.find("fn ") else {
            continue;
        };
        let after = &trimmed[pos + 3..];
        let fn_name = identifier(after);
        if fn_name != name {
            continue;
        }
        if indent > 0 {
            return Err(
                "methods or nested functions are not supported yet; live Rust execution needs a top-level free function"
                    .to_owned(),
            );
        }
        let prefix = trimmed[..pos].trim();
        if prefix.contains("async") {
            return Err("async functions are not supported yet".to_owned());
        }
        if prefix.contains("unsafe") {
            return Err("unsafe functions are not supported yet".to_owned());
        }
        if prefix.starts_with("pub(crate)") || prefix.starts_with("pub(super)") {
            return Err(format!(
                "function '{name}' is not public to an external crate; use `pub`"
            ));
        }
        if prefix.is_empty() {
            return Err(format!(
                "function '{name}' is private; live Rust execution requires a pub function"
            ));
        }
        if prefix != "pub" {
            return Err(format!(
                "function '{name}' has unsupported modifiers '{prefix}'; use a plain `pub fn`"
            ));
        }
        let name_end = pos + 3 + fn_name.len();
        let open = skip_ws(trimmed, name_end);
        if trimmed[open..].starts_with('<') {
            return Err("generic functions are not supported yet".to_owned());
        }
        if !trimmed[open..].starts_with('(') {
            return Err(format!("function '{name}' has no parameter list"));
        }
        let close = matching_paren(trimmed, open)
            .ok_or_else(|| format!("function '{name}' has an unclosed parameter list"))?;
        let params = parse_params(&trimmed[open + 1..close])?;
        let rest = trimmed[close + 1..].trim_start();
        let returns_unit = match rest.strip_prefix("->") {
            Some(ret) => {
                let ret = ret.split('{').next().unwrap_or("").trim();
                if ret.contains("Result<") || ret.starts_with("Result") {
                    return Err("Result returns are not supported yet".to_owned());
                }
                if ret.contains("impl") || ret.contains("dyn") {
                    return Err("impl/dyn returns are not supported yet".to_owned());
                }
                if ret.starts_with('(') && ret.contains(',') {
                    return Err("multiple return values are not supported yet".to_owned());
                }
                ret.is_empty() || ret == "()"
            }
            None => {
                if rest != "{" && !rest.starts_with("where") {
                    return Err(format!("function '{name}' has an unreadable return clause"));
                }
                true
            }
        };
        return Ok((params, returns_unit));
    }
    Err(format!(
        "function '{name}' was not found as a top-level `pub fn` in the target file"
    ))
}

/// Parse `name: Type` pairs, supporting only simple primitives, String and &str.
pub(super) fn parse_params(text: &str) -> Result<Vec<RustParam>, String> {
    let mut out = Vec::new();
    for part in split_top_level(text, ',') {
        let item = part.trim();
        if item.is_empty() {
            continue;
        }
        if item == "self" || item.starts_with("&self") || item.starts_with("&mut self") {
            return Err("methods are not supported yet".to_owned());
        }
        let Some(colon) = item.find(':') else {
            return Err(format!("parameter '{item}' has no type"));
        };
        let name = item[..colon].trim().trim_start_matches("mut ").trim();
        if name.is_empty() {
            return Err("a parameter has no name".to_owned());
        }
        let ty = item[colon + 1..].trim();
        let supported = matches!(
            ty,
            "i8" | "i16"
                | "i32"
                | "i64"
                | "i128"
                | "isize"
                | "u8"
                | "u16"
                | "u32"
                | "u64"
                | "u128"
                | "usize"
                | "f32"
                | "f64"
                | "bool"
                | "char"
                | "String"
                | "&str"
        );
        if !supported {
            return Err(format!(
                "parameter '{name}' has unsupported type '{ty}'; supported: i8..i128, isize, u8..u128, usize, f32, f64, bool, char, String, &str"
            ));
        }
        out.push(RustParam {
            name: name.to_owned(),
            ty: ty.to_owned(),
        });
    }
    Ok(out)
}

/// Index of the `)` matching the `(` at `open`.
pub(super) fn matching_paren(source: &str, open: usize) -> Option<usize> {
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

/// Skip whitespace from `start`.
pub(super) fn skip_ws(source: &str, start: usize) -> usize {
    source[start..]
        .char_indices()
        .find(|(_, ch)| !ch.is_whitespace())
        .map(|(index, _)| start + index)
        .unwrap_or(source.len())
}

/// Read a Rust identifier at the start of `text`.
pub(super) fn identifier(text: &str) -> &str {
    let end = text
        .char_indices()
        .find(|(_, ch)| !(ch.is_alphanumeric() || *ch == '_'))
        .map(|(index, _)| index)
        .unwrap_or(text.len());
    &text[..end]
}

/// Split a comma list while ignoring nested brackets, parentheses and braces.
pub(super) fn split_top_level(text: &str, separator: char) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = 0usize;
    for (index, ch) in text.char_indices() {
        match ch {
            '(' | '[' | '{' | '<' => depth += 1,
            ')' | ']' | '}' | '>' => depth -= 1,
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

/// Build the harness manifest with a path dependency on the target crate.
///
/// Dependency versions come from the copied project lock, so the harness does
/// not resolve a fresh graph while building offline.
pub(super) fn harness_manifest(analysis: &RustAnalysis, package: &str, crate_path: &str) -> String {
    format!(
        "[package]\nname = \"{package}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\n{} = {{ path = \"{}\" }}\nserde_json = \"1\"\nlibc = \"0.2\"\n\n[workspace]\n",
        analysis.package_name,
        crate_path.replace('\\', "/")
    )
}

/// Finds the nearest `Cargo.lock` at or above the target crate.
pub(super) fn workspace_lock(crate_root: &Path) -> Option<PathBuf> {
    let mut current = Some(crate_root);
    while let Some(dir) = current {
        let lock = dir.join("Cargo.lock");
        if lock.is_file() {
            return Some(lock);
        }
        current = dir.parent();
    }
    None
}

/// Generate main.rs with typed decoding, panic capture and bounded stdout capture.
pub(super) fn harness_main(target: &RunTarget, analysis: &RustAnalysis) -> String {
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
        r#"use serde_json::{json, Value};

fn main() {
    let args_path = std::env::args().nth(1).unwrap_or_default();
    let raw = std::fs::read_to_string(&args_path).unwrap_or_default();
    let args: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
"#,
    );
    for (index, param) in analysis.params.iter().enumerate() {
        let local_ty = if param.ty == "&str" {
            "String"
        } else {
            param.ty.as_str()
        };
        let _ = writeln!(
            main,
            "    let arg{index}: {local_ty} = match serde_json::from_value(args.get({}).cloned().unwrap_or(Value::Null)) {{\n        Ok(value) => value,\n        Err(error) => {{ emit(false, None, Some(format!(\"argument '{}': {{error}}\")), String::new()); return; }}\n    }};",
            rust_string(&json_names[index]),
            param.name
        );
    }
    let call_args = analysis
        .params
        .iter()
        .enumerate()
        .map(|(index, param)| {
            if param.ty == "&str" {
                format!("&arg{index}")
            } else {
                format!("arg{index}")
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    main.push_str("    #[cfg(any(unix, windows))]\n    let capture = capture_start();\n    #[cfg(not(any(unix, windows)))]\n    let capture = ();\n");
    let _ = writeln!(
        main,
        "    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {}({call_args})));",
        analysis.fn_path
    );
    main.push_str(
        r#"    #[cfg(any(unix, windows))]
    let stdout = capture_stop(capture);
    #[cfg(not(any(unix, windows)))]
    let stdout = { let _ = capture; String::new() };
    match outcome {
        Ok(result) => match serde_json::to_value(result) {
            Ok(data) => emit(true, Some(data), None, stdout),
            Err(error) => emit(false, None, Some(format!("return value is not JSON-serializable: {error}")), stdout),
        },
        Err(payload) => {
            let message = if let Some(text) = payload.downcast_ref::<&str>() {
                (*text).to_owned()
            } else if let Some(text) = payload.downcast_ref::<String>() {
                text.clone()
            } else {
                "unknown panic".to_owned()
            };
            emit(false, None, Some(format!("panic: {message}")), stdout);
        }
    }
}

fn emit(ok: bool, data: Option<Value>, error: Option<String>, stdout: String) {
    let shown: String = stdout.chars().take(16384).collect();
    let mut trace = serde_json::Map::new();
    if !shown.is_empty() {
        trace.insert(
            "stdout".to_owned(),
            json!({ "status": "stdout", "output": shown }),
        );
    }
    let envelope = json!({ "ok": ok, "data": data, "error": error, "trace": trace });
    println!("{}", envelope);
}

#[cfg(unix)]
fn capture_start() -> Option<(i32, std::fs::File)> {
    use std::os::unix::io::AsRawFd;
    let saved = unsafe { libc::dup(1) };
    if saved < 0 {
        return None;
    }
    let file = std::fs::File::create("stdout.log").ok()?;
    unsafe {
        libc::dup2(file.as_raw_fd(), 1);
    }
    Some((saved, file))
}

#[cfg(unix)]
fn capture_stop(capture: Option<(i32, std::fs::File)>) -> String {
    let Some((saved, file)) = capture else {
        return String::new();
    };
    let _ = std::io::Write::flush(&mut std::io::stdout());
    unsafe {
        libc::dup2(saved, 1);
        libc::close(saved);
    }
    drop(file);
    std::fs::read_to_string("stdout.log").unwrap_or_default()
}

#[cfg(windows)]
type Capture = (*mut std::ffi::c_void, std::fs::File);

#[cfg(windows)]
fn capture_start() -> Option<Capture> {
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetStdHandle(which: u32) -> *mut std::ffi::c_void;
        fn SetStdHandle(which: u32, handle: *mut std::ffi::c_void) -> i32;
    }
    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    let file = std::fs::File::create("stdout.log").ok()?;
    unsafe {
        let saved = GetStdHandle(STD_OUTPUT_HANDLE);
        if SetStdHandle(STD_OUTPUT_HANDLE, file.as_raw_handle() as *mut std::ffi::c_void) == 0 {
            return None;
        }
        Some((saved, file))
    }
}

#[cfg(windows)]
fn capture_stop(capture: Option<Capture>) -> String {
    use std::io::Write;
    #[link(name = "kernel32")]
    extern "system" {
        fn SetStdHandle(which: u32, handle: *mut std::ffi::c_void) -> i32;
    }
    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    let Some((saved, file)) = capture else {
        return String::new();
    };
    let _ = std::io::stdout().flush();
    // Restore the real handle before reading, so emit() never lands in the file.
    unsafe {
        SetStdHandle(STD_OUTPUT_HANDLE, saved);
    }
    drop(file);
    std::fs::read_to_string("stdout.log").unwrap_or_default()
}

#[cfg(not(any(unix, windows)))]
fn capture_start() -> Option<()> {
    None
}

#[cfg(not(any(unix, windows)))]
fn capture_stop(_capture: Option<()>) -> String {
    String::new()
}
"#,
    );
    main
}

/// JSON/Rust string literal for a key or import path.
pub(super) fn rust_string(value: &str) -> String {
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

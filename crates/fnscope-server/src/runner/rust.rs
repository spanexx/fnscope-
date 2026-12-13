//! Rust harness for public, synchronous, non-generic functions with simple arguments.
//!
//! A temporary crate depends on the target crate by path, generates typed JSON
//! decoding, catches panics, captures stdout through Unix file descriptors and
//! emits the shared one-object envelope. The harness is built with a fixed
//! compile budget, then run under the caller's wall-clock limit.

use std::ffi::OsString;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::sandbox;
use super::{apply_clean_env, execute_bounded, Envelope, Preflight, RunLimits, RunTarget, Runner};
use crate::InvokeMode;

/// Rust live execution; free functions only for now.
pub(crate) struct RustRunner;

/// One supported argument.
struct RustParam {
    /// Source argument name; the manifest name is preferred for the JSON key.
    name: String,
    /// Supported source type, such as `i64`, `String` or `&str`.
    ty: String,
}

/// Static facts needed to generate the harness crate.
struct RustAnalysis {
    /// Cargo package name, used as the dependency key.
    package_name: String,
    /// Crate root containing Cargo.toml.
    crate_root: PathBuf,
    /// Fully qualified call path, such as `fixture::add`.
    fn_path: String,
    /// Parameters in source order.
    params: Vec<RustParam>,
}

impl Runner for RustRunner {
    fn preflight(&self, target: &RunTarget, _limits: &RunLimits, _scratch: &Path) -> Preflight {
        let cargo = cargo_executable();
        let rustc = rustc_executable();
        let cargo_label = cargo.to_string_lossy().into_owned();
        let rustc_label = rustc.to_string_lossy().into_owned();
        if let Err(reason) = tool_version(&cargo, "cargo") {
            return Preflight::refused(format!("cargo '{cargo_label}' {reason}"));
        }
        if let Err(reason) = tool_version(&rustc, "rustc") {
            return Preflight::refused(format!("rustc '{rustc_label}' {reason}"));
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
        {
            let cargo = cargo_executable();
            let label = cargo.to_string_lossy().into_owned();
            let analysis = analyze(target)?;
            let harness_dir = scratch.join("rust-harness");
            std::fs::create_dir_all(&harness_dir)
                .map_err(|err| format!("cannot create the Rust harness directory: {err}"))?;
            let args_path = scratch.join("args.json");
            let args_bytes = serde_json::to_vec(&target.args)
                .map_err(|err| format!("cannot encode args: {err}"))?;
            std::fs::write(&args_path, args_bytes)
                .map_err(|err| format!("cannot write args.json: {err}"))?;

            let package = unique_package();
            std::fs::write(
                harness_dir.join("Cargo.toml"),
                harness_manifest(
                    &analysis,
                    &package,
                    &sandbox::project_path(target, &analysis.crate_root),
                ),
            )
            .map_err(|err| format!("cannot write Cargo.toml: {err}"))?;
            // Reuse the project's locked graph: `--offline` cannot resolve a
            // fresh graph, and a yanked-but-locked dependency is still valid.
            if let Some(lock) = workspace_lock(&analysis.crate_root) {
                let _ = std::fs::copy(lock, harness_dir.join("Cargo.lock"));
            }
            std::fs::write(harness_dir.join("main.rs"), harness_main(target, &analysis))
                .map_err(|err| format!("cannot write main.rs: {err}"))?;
            std::fs::create_dir_all(harness_dir.join("src"))
                .map_err(|err| format!("cannot create harness src: {err}"))?;
            let main_path = harness_dir.join("src").join("main.rs");
            std::fs::rename(harness_dir.join("main.rs"), &main_path)
                .map_err(|err| format!("cannot place main.rs: {err}"))?;
            if sandbox::active().is_some() {
                std::fs::create_dir_all(harness_dir.join(".cargo"))
                    .map_err(|err| format!("cannot create .cargo: {err}"))?;
                std::fs::write(
                    harness_dir.join(".cargo").join("config.toml"),
                    "[source.crates-io]\nreplace-with = \"vendored-sources\"\n\n[source.vendored-sources]\ndirectory = \"/opt/fnscope/vendor\"\n",
                )
                .map_err(|err| format!("cannot write cargo config: {err}"))?;
            }

            let target_dir = if sandbox::active().is_some() {
                scratch.join("rust-target")
            } else {
                rust_target_dir()
            };
            std::fs::create_dir_all(&target_dir)
                .map_err(|err| format!("cannot create the cargo target dir: {err}"))?;
            let mut build = Command::new(&cargo);
            build
                .arg("build")
                .arg("--offline")
                .arg("--quiet")
                .current_dir(&harness_dir)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            apply_clean_env(&mut build, scratch);
            apply_rust_env(&mut build, scratch, &target_dir);
            let build_limits = RunLimits {
                timeout: Duration::from_secs(120),
                max_output_bytes: 1024 * 1024,
                ..*limits
            };
            let build_output =
                sandbox::run_bounded(InvokeMode::Rust, build, &build_limits, target, scratch)
                    .map_err(|reason| format!("cargo '{label}' build {reason}"))?;
            if !build_output.status.success() {
                return Err(format!(
                    "cargo '{label}' build failed with {} ({})",
                    build_output.status,
                    first_lines(String::from_utf8_lossy(&build_output.stderr).trim(), 4)
                ));
            }

            let binary = target_dir
                .join("debug")
                .join(format!("{package}{}", std::env::consts::EXE_SUFFIX));
            let mut run = Command::new(&binary);
            run.arg(&args_path)
                .current_dir(scratch)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            apply_clean_env(&mut run, scratch);
            apply_rust_env(&mut run, scratch, &target_dir);
            let output = sandbox::run_bounded(InvokeMode::Rust, run, limits, target, scratch)
                .map_err(|reason| format!("cargo '{label}' {reason}"))?;
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            if !output.status.success() {
                return Err(format!(
                    "cargo '{label}' harness exited with {} ({})",
                    output.status,
                    first_lines(stderr.trim(), 3)
                ));
            }
            strict_envelope(&stdout).map_err(|err| format!("cargo '{label}' {err}"))
        }
    }
}

/// Prefer explicit Cargo and rustc overrides, matching the other lanes.
fn cargo_executable() -> OsString {
    match std::env::var_os("FNSCOPE_CARGO") {
        Some(value) if !value.is_empty() => value,
        _ => OsString::from("cargo"),
    }
}

fn rustc_executable() -> OsString {
    match std::env::var_os("FNSCOPE_RUSTC") {
        Some(value) if !value.is_empty() => value,
        _ => OsString::from("rustc"),
    }
}

/// Pass the toolchain caches without inheriting arbitrary host secrets.
fn apply_rust_env(command: &mut Command, scratch: &Path, target_dir: &Path) {
    let home = host_home();
    let cargo_home = std::env::var_os("CARGO_HOME").or_else(|| {
        home.as_ref()
            .map(|home| PathBuf::from(home).join(".cargo").into_os_string())
    });
    let rustup_home = std::env::var_os("RUSTUP_HOME").or_else(|| {
        home.as_ref()
            .map(|home| PathBuf::from(home).join(".rustup").into_os_string())
    });
    if let Some(value) = cargo_home {
        command.env("CARGO_HOME", value);
    }
    if let Some(value) = rustup_home {
        command.env("RUSTUP_HOME", value);
    }
    if let Some(value) = std::env::var_os("RUSTUP_TOOLCHAIN") {
        command.env("RUSTUP_TOOLCHAIN", value);
    }
    command
        .env("CARGO_TARGET_DIR", target_dir)
        .env("CARGO_NET_OFFLINE", "true")
        .env("RUST_BACKTRACE", "0")
        .env("HOME", scratch);
}

/// Host home before the clean environment replaces `HOME`.
fn host_home() -> Option<OsString> {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))
}

/// Shared compile cache; the scratch directory still isolates each harness.
fn rust_target_dir() -> PathBuf {
    match std::env::var_os("FNSCOPE_CARGO_TARGET") {
        Some(value) if !value.is_empty() => PathBuf::from(value),
        _ => std::env::temp_dir().join("fnscope-rust-target"),
    }
}

/// One package name per invocation so parallel runs never overwrite each other.
fn unique_package() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("fnscope_rust_harness_{}_{}", std::process::id(), nanos)
}

/// Parse `cargo 1.99.1` / `rustc 1.99.1` and require a modern enough toolchain.
fn tool_version(executable: &OsString, name: &str) -> Result<(), String> {
    let limits = RunLimits {
        timeout: Duration::from_secs(5),
        ..RunLimits::default()
    };
    let mut command = Command::new(executable);
    command
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let output = execute_bounded(command, &limits)
        .map_err(|reason| format!("did not answer `--version` ({reason})"))?;
    if !output.status.success() {
        return Err("did not answer `--version`".to_owned());
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let version = text.split_whitespace().nth(1).unwrap_or("");
    let mut parts = version.split('.');
    let major = parts.next().and_then(|part| part.parse().ok()).unwrap_or(0);
    let minor = parts.next().and_then(|part| part.parse().ok()).unwrap_or(0);
    if major == 0 || (major == 1 && minor < 70) {
        return Err(format!(
            "{name} {version} is too old; Rust 1.70 or newer is required"
        ));
    }
    Ok(())
}

/// Resolve the crate, call path and supported signature without compiling.
fn analyze(target: &RunTarget) -> Result<RustAnalysis, String> {
    let file = &target.module_path;
    let crate_root = find_crate_root(file)?;
    if !crate_root.join("src").join("lib.rs").is_file() {
        return Err(
            "the target crate has no library target (src/lib.rs); live Rust execution needs a library"
                .to_owned(),
        );
    }
    let package_name = package_name(&crate_root)?;
    let library_name = library_name(&crate_root, &package_name);
    let source = std::fs::read_to_string(file)
        .map_err(|err| format!("cannot read {}: {err}", file.display()))?;
    let (params, _returns_unit) = parse_function(&source, &target.function_name)?;
    let module = module_path(&crate_root, file)?;
    let fn_path = if module.is_empty() {
        format!("{library_name}::{}", target.function_name)
    } else {
        format!("{library_name}::{module}::{}", target.function_name)
    };
    Ok(RustAnalysis {
        package_name,
        crate_root,
        fn_path,
        params,
    })
}

/// Walk up until a Cargo.toml with a `[package]` table appears.
fn find_crate_root(file: &Path) -> Result<PathBuf, String> {
    let mut current = file.parent();
    while let Some(dir) = current {
        let manifest = dir.join("Cargo.toml");
        if manifest.is_file() && has_package_table(&manifest) {
            return Ok(dir.to_path_buf());
        }
        current = dir.parent();
    }
    Err(format!(
        "no Cargo.toml with a [package] table found above {}",
        file.display()
    ))
}

/// A workspace-only manifest is not the target crate.
fn has_package_table(manifest: &Path) -> bool {
    std::fs::read_to_string(manifest)
        .map(|text| text.lines().any(|line| line.trim() == "[package]"))
        .unwrap_or(false)
}

/// Read `[package] name`.
fn package_name(root: &Path) -> Result<String, String> {
    let text = std::fs::read_to_string(root.join("Cargo.toml"))
        .map_err(|err| format!("cannot read Cargo.toml: {err}"))?;
    let mut in_package = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_package = trimmed == "[package]";
            continue;
        }
        if in_package {
            if let Some(rest) = trimmed.strip_prefix("name") {
                let rest = rest.trim_start().strip_prefix('=').unwrap_or("").trim();
                let name = rest.trim_matches('"').trim_matches('\'').trim();
                if !name.is_empty() {
                    return Ok(name.to_owned());
                }
            }
        }
    }
    Err("Cargo.toml has no [package] name".to_owned())
}

/// Read `[lib] name`, falling back to the package name with `-` normalized.
fn library_name(root: &Path, package: &str) -> String {
    let text = std::fs::read_to_string(root.join("Cargo.toml")).unwrap_or_default();
    let mut in_lib = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_lib = trimmed == "[lib]";
            continue;
        }
        if in_lib {
            if let Some(rest) = trimmed.strip_prefix("name") {
                let rest = rest.trim_start().strip_prefix('=').unwrap_or("").trim();
                let name = rest.trim_matches('"').trim_matches('\'').trim();
                if !name.is_empty() {
                    return name.replace('-', "_");
                }
            }
        }
    }
    package.replace('-', "_")
}

/// Derive `foo::bar` from `src/foo/bar.rs`; `lib.rs` is the crate root.
fn module_path(root: &Path, file: &Path) -> Result<String, String> {
    let src = root.join("src");
    let relative = file
        .strip_prefix(&src)
        .map_err(|_| "the Rust target is not under the crate's src directory".to_owned())?;
    let components: Vec<String> = relative
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect();
    if components.is_empty() {
        return Err("the Rust target has no module path".to_owned());
    }
    let mut parts = components;
    let last = parts.pop().unwrap_or_default();
    if last == "main.rs" {
        return Err(
            "the target is a binary main.rs; live Rust execution needs a library".to_owned(),
        );
    }
    if last != "lib.rs" && last != "mod.rs" {
        parts.push(last.trim_end_matches(".rs").to_owned());
    }
    if parts.iter().any(|part| {
        !part
            .chars()
            .next()
            .map(|ch| ch.is_alphabetic() || ch == '_')
            .unwrap_or(false)
    }) {
        return Err("the Rust module path is not a valid identifier path".to_owned());
    }
    Ok(parts.join("::"))
}

/// Find a top-level `pub fn` and validate its supported signature.
fn parse_function(source: &str, name: &str) -> Result<(Vec<RustParam>, bool), String> {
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
fn parse_params(text: &str) -> Result<Vec<RustParam>, String> {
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

/// Skip whitespace from `start`.
fn skip_ws(source: &str, start: usize) -> usize {
    source[start..]
        .char_indices()
        .find(|(_, ch)| !ch.is_whitespace())
        .map(|(index, _)| start + index)
        .unwrap_or(source.len())
}

/// Read a Rust identifier at the start of `text`.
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
fn harness_manifest(analysis: &RustAnalysis, package: &str, crate_path: &str) -> String {
    format!(
        "[package]\nname = \"{package}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\n{} = {{ path = \"{}\" }}\nserde_json = \"1\"\nlibc = \"0.2\"\n\n[workspace]\n",
        analysis.package_name,
        crate_path.replace('\\', "/")
    )
}

/// Finds the nearest `Cargo.lock` at or above the target crate.
fn workspace_lock(crate_root: &Path) -> Option<PathBuf> {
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
fn harness_main(target: &RunTarget, analysis: &RustAnalysis) -> String {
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
fn rust_string(value: &str) -> String {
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

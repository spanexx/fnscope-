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

use super::helpers::*;
use super::runtime::*;

/// Rust live execution; free functions only for now.
pub(crate) struct RustRunner;

/// One supported argument.
pub(super) struct RustParam {
    /// Source argument name; the manifest name is preferred for the JSON key.
    pub(super) name: String,
    /// Supported source type, such as `i64`, `String` or `&str`.
    pub(super) ty: String,
}

/// Static facts needed to generate the harness crate.
pub(super) struct RustAnalysis {
    /// Cargo package name, used as the dependency key.
    pub(super) package_name: String,
    /// Crate root containing Cargo.toml.
    pub(super) crate_root: PathBuf,
    /// Fully qualified call path, such as `fixture::add`.
    pub(super) fn_path: String,
    /// Parameters in source order.
    pub(super) params: Vec<RustParam>,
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
pub(super) fn cargo_executable() -> OsString {
    match std::env::var_os("FNSCOPE_CARGO") {
        Some(value) if !value.is_empty() => value,
        _ => OsString::from("cargo"),
    }
}

pub(super) fn rustc_executable() -> OsString {
    match std::env::var_os("FNSCOPE_RUSTC") {
        Some(value) if !value.is_empty() => value,
        _ => OsString::from("rustc"),
    }
}

/// Pass the toolchain caches without inheriting arbitrary host secrets.
pub(super) fn apply_rust_env(command: &mut Command, scratch: &Path, target_dir: &Path) {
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
pub(super) fn host_home() -> Option<OsString> {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))
}

/// Shared compile cache; the scratch directory still isolates each harness.
pub(super) fn rust_target_dir() -> PathBuf {
    match std::env::var_os("FNSCOPE_CARGO_TARGET") {
        Some(value) if !value.is_empty() => PathBuf::from(value),
        _ => std::env::temp_dir().join("fnscope-rust-target"),
    }
}

/// One package name per invocation so parallel runs never overwrite each other.
pub(super) fn unique_package() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("fnscope_rust_harness_{}_{}", std::process::id(), nanos)
}

/// Parse `cargo 1.99.1` / `rustc 1.99.1` and require a modern enough toolchain.
pub(super) fn tool_version(executable: &OsString, name: &str) -> Result<(), String> {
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
pub(super) fn analyze(target: &RunTarget) -> Result<RustAnalysis, String> {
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
pub(super) fn find_crate_root(file: &Path) -> Result<PathBuf, String> {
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
pub(super) fn has_package_table(manifest: &Path) -> bool {
    std::fs::read_to_string(manifest)
        .map(|text| text.lines().any(|line| line.trim() == "[package]"))
        .unwrap_or(false)
}

/// Read `[package] name`.
pub(super) fn package_name(root: &Path) -> Result<String, String> {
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
pub(super) fn library_name(root: &Path, package: &str) -> String {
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
pub(super) fn module_path(root: &Path, file: &Path) -> Result<String, String> {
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

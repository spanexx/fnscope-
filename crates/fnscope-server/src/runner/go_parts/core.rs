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

use super::helpers::*;
use super::runtime::*;

/// Go live execution; free functions only for now.
pub(crate) struct GoRunner;

/// One supported parameter in source order.
pub(super) struct GoParam {
    /// Source parameter name, used only when the manifest names disagree.
    pub(super) name: String,
    /// A JSON-decodable primitive, such as `string`, `int64` or `float32`.
    pub(super) ty: String,
}

/// Method receiver resolved from `func (r *Type) Name(...)`.
pub(super) struct GoReceiver {
    /// Receiver type name without the pointer marker.
    pub(super) ty: String,
}

/// Static facts needed to generate the harness.
pub(super) struct GoAnalysis {
    /// Module path from go.mod, such as `example.com/app`.
    pub(super) module: String,
    /// Directory containing go.mod.
    pub(super) module_root: PathBuf,
    /// Import path for the target package.
    pub(super) import_path: String,
    /// `go` directive from the target module, or a safe default.
    pub(super) go_version: String,
    /// Parameters in source order with supported types.
    pub(super) params: Vec<GoParam>,
    /// One return type, or None for a void function.
    pub(super) returns: Option<String>,
    /// Present when the target is a method rather than a free function.
    pub(super) receiver: Option<GoReceiver>,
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
pub(super) fn go_executable() -> OsString {
    match std::env::var_os("FNSCOPE_GO") {
        Some(value) if !value.is_empty() => value,
        _ => OsString::from("go"),
    }
}

/// Toolchain caches resolved from the host so a scratch HOME does not force a cold Go build.
pub(super) struct GoEnv {
    pub(super) gopath: Option<OsString>,
    pub(super) gomodcache: Option<OsString>,
    pub(super) gocache: Option<OsString>,
}

/// Reads the host Go cache paths once per invocation.
pub(super) fn go_env(go: &OsString) -> GoEnv {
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
pub(super) fn apply_go_env(command: &mut Command, scratch: &Path, env: &GoEnv) {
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
pub(super) fn go_version(go: &OsString) -> Result<(u32, u32), String> {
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
pub(super) fn analyze(target: &RunTarget) -> Result<GoAnalysis, String> {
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
pub(super) fn find_go_mod(file: &Path) -> Result<PathBuf, String> {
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
pub(super) fn module_name(root: &Path) -> Result<String, String> {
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
pub(super) fn module_go_version(root: &Path) -> Option<String> {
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
pub(super) fn package_name(source: &str) -> Result<String, String> {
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

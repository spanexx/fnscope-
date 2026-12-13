//! Optional Docker/Podman containment around the language harnesses.
//!
//! The host builds the same command as the process lane, then `run_bounded`
//! rewrites its program, paths, working directory and environment into one
//! `docker run` invocation. Project files are read-only; only the private
//! scratch directory and a small `/tmp` are writable. The container is removed
//! even when the Rust deadline kills the CLI.

use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crate::InvokeMode;

use super::{execute_bounded, RunLimits, RunTarget};

/// Runtime selected by `FNSCOPE_SANDBOX`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SandboxKind {
    /// Docker CLI and daemon.
    Docker,
    /// Podman CLI.
    Podman,
}

impl SandboxKind {
    /// CLI name used to build every command.
    fn binary(self) -> &'static str {
        match self {
            Self::Docker => "docker",
            Self::Podman => "podman",
        }
    }
}

/// Reads the sandbox mode. `off` is the default so existing users keep the
/// process lane; `docker`, `podman` and `auto` are opt-in.
pub(crate) fn active() -> Option<SandboxKind> {
    let value = std::env::var("FNSCOPE_SANDBOX")
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    match value.as_str() {
        "docker" => Some(SandboxKind::Docker),
        "podman" => Some(SandboxKind::Podman),
        "auto" => detect(),
        _ => None,
    }
}

/// Probes Docker first, then Podman; a missing daemon is not an error here.
fn detect() -> Option<SandboxKind> {
    for kind in [SandboxKind::Docker, SandboxKind::Podman] {
        let mut command = Command::new(kind.binary());
        command
            .arg("version")
            .arg("--format")
            .arg("{{.Server.Version}}")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if command
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
        {
            return Some(kind);
        }
    }
    None
}

/// Image used for one language; `FNSCOPE_SANDBOX_IMAGE_<MODE>` overrides it.
fn image(mode: InvokeMode) -> String {
    let key = match mode {
        InvokeMode::Node => "FNSCOPE_SANDBOX_IMAGE_NODE",
        InvokeMode::Python => "FNSCOPE_SANDBOX_IMAGE_PYTHON",
        InvokeMode::Go => "FNSCOPE_SANDBOX_IMAGE_GO",
        InvokeMode::Rust => "FNSCOPE_SANDBOX_IMAGE_RUST",
        InvokeMode::Simulate => "FNSCOPE_SANDBOX_IMAGE_PYTHON",
    };
    std::env::var(key)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| default_image(mode).to_owned())
}

/// Small official images; the Rust image is built by `scripts/sandbox-images.sh`
/// so its cargo vendor cache is available offline.
fn default_image(mode: InvokeMode) -> &'static str {
    match mode {
        InvokeMode::Node => "node:22-bookworm-slim",
        InvokeMode::Python | InvokeMode::Simulate => "python:3.13-slim",
        InvokeMode::Go => "golang:1.25-bookworm",
        InvokeMode::Rust => "fnscope/rust-sandbox:0.10",
    }
}

/// Container path for the project mount.
const PROJECT: &str = "/workspace";
/// Container path for the private scratch mount.
const WORK: &str = "/work";

/// Map a path under the project root to `/workspace/...` when sandboxed.
pub(crate) fn project_path(target: &RunTarget, path: &Path) -> String {
    if active().is_some() {
        if let Ok(relative) = path.strip_prefix(&target.project_root) {
            return join_container(PROJECT, relative);
        }
    }
    path.to_string_lossy().into_owned()
}

/// Verify the image for a live mode when a sandbox is configured.
///
/// Returns `Ok(false)` when the process lane is active; `Ok(true)` when the
/// image is present; `Err` when the sandbox was requested but cannot run.
pub(crate) fn image_available(mode: InvokeMode) -> Result<bool, String> {
    let Some(kind) = active() else {
        return Ok(false);
    };
    ensure_image(kind, &image(mode))?;
    Ok(true)
}

/// Runs a command, wrapping it in the configured container when enabled.
pub(crate) fn run_bounded(
    mode: InvokeMode,
    command: Command,
    limits: &RunLimits,
    target: &RunTarget,
    scratch: &Path,
) -> Result<Output, String> {
    let Some(kind) = active() else {
        return execute_bounded(command, limits);
    };
    let image = image(mode);
    ensure_image(kind, &image)?;
    let cidfile = scratch.join("container.cid");
    let _ = std::fs::remove_file(&cidfile);
    let name = container_name();
    let wrapped = command_for(
        kind,
        mode,
        &image,
        command,
        target,
        scratch,
        &name,
        &cidfile,
        limits.timeout,
    );
    // Docker startup is separate from the target's deadline. The inner
    // `timeout` enforces the caller's limit; this outer grace only covers
    // container creation, image startup and cleanup.
    let outer_limits = RunLimits {
        timeout: limits.timeout + Duration::from_secs(8),
        ..*limits
    };
    let result = execute_bounded(wrapped, &outer_limits);
    cleanup(kind, &cidfile, &name);
    match result {
        Ok(output) if output.status.code() == Some(124) => Err(format!(
            "did not finish within {}s; the container timeout killed it",
            limits.timeout.as_secs_f32()
        )),
        other => other,
    }
}

/// Builds the full `docker run` command without executing it.
fn command_for(
    kind: SandboxKind,
    mode: InvokeMode,
    image: &str,
    host: Command,
    target: &RunTarget,
    scratch: &Path,
    name: &str,
    cidfile: &Path,
    timeout: Duration,
) -> Command {
    let project = target.project_root.as_path();
    let program = map_program(mode, host.get_program(), project, scratch);
    let args: Vec<OsString> = host
        .get_args()
        .map(|arg| map_arg(arg, project, scratch))
        .collect();
    let workdir = host
        .get_current_dir()
        .map(|dir| map_path(dir, project, scratch))
        .unwrap_or_else(|| WORK.to_owned());
    let uid = host_uid();
    let gid = host_gid();

    let mut command = Command::new(kind.binary());
    command
        .arg("run")
        .arg("--rm")
        .arg("--name")
        .arg(name)
        .arg("--cidfile")
        .arg(cidfile)
        .arg("--network=none")
        .arg("--read-only")
        .arg("--tmpfs")
        .arg("/tmp:rw,noexec,nosuid,nodev,size=256m,mode=1777")
        .arg(format!("--user={uid}:{gid}"))
        .arg("--cap-drop=ALL")
        .arg("--security-opt=no-new-privileges")
        .arg("--pids-limit=64")
        .arg("--memory=512m")
        .arg("--memory-swap=512m")
        .arg("--cpus=1")
        .arg("--workdir")
        .arg(&workdir)
        .arg("--mount")
        .arg(format!(
            "type=bind,src={},dst={PROJECT},readonly",
            project.display()
        ))
        .arg("--mount")
        .arg(format!("type=bind,src={},dst={WORK}", scratch.display()))
        .arg("--env")
        .arg("HOME=/tmp")
        .arg("--env")
        .arg("TMPDIR=/tmp");
    match mode {
        InvokeMode::Python | InvokeMode::Simulate => {
            command
                .arg("--env")
                .arg("PYTHONDONTWRITEBYTECODE=1")
                .arg("--env")
                .arg("PYTHONUNBUFFERED=1");
        }
        InvokeMode::Go => {
            command
                .arg("--env")
                .arg("GOCACHE=/tmp/go-cache")
                .arg("--env")
                .arg("GOMODCACHE=/tmp/go-mod")
                .arg("--env")
                .arg("GOTOOLCHAIN=local")
                .arg("--env")
                .arg("GOFLAGS=-mod=mod");
        }
        InvokeMode::Rust => {
            command
                .arg("--env")
                .arg("CARGO_HOME=/tmp/cargo")
                .arg("--env")
                .arg("CARGO_TARGET_DIR=/work/rust-target")
                .arg("--env")
                .arg("CARGO_NET_OFFLINE=true")
                .arg("--env")
                .arg("RUST_BACKTRACE=0");
        }
        InvokeMode::Node => {}
    }
    command.arg(image);
    command
        .arg("timeout")
        .arg("--kill-after=1s")
        .arg(format!("{:.3}s", timeout.as_secs_f64()))
        .arg(program)
        .args(args);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

/// Map the host program to the image runtime or the mounted binary path.
fn map_program(
    mode: InvokeMode,
    program: &std::ffi::OsStr,
    project: &Path,
    scratch: &Path,
) -> OsString {
    let path = Path::new(program);
    if path.starts_with(scratch) || path.starts_with(project) {
        return OsString::from(map_path(path, project, scratch));
    }
    match mode {
        InvokeMode::Node => OsString::from("node"),
        InvokeMode::Python | InvokeMode::Simulate => OsString::from("python3"),
        InvokeMode::Go => OsString::from("go"),
        InvokeMode::Rust => OsString::from("cargo"),
    }
}

/// Map one argv string when it is a host project or scratch path.
fn map_arg(arg: &std::ffi::OsStr, project: &Path, scratch: &Path) -> OsString {
    let text = arg.to_string_lossy();
    let path = Path::new(text.as_ref());
    if path.is_absolute() && (path.starts_with(project) || path.starts_with(scratch)) {
        OsString::from(map_path(path, project, scratch))
    } else {
        arg.to_owned()
    }
}

/// Map an absolute host path to its read-only project or writable work mount.
fn map_path(path: &Path, project: &Path, scratch: &Path) -> String {
    if let Ok(relative) = path.strip_prefix(project) {
        return join_container(PROJECT, relative);
    }
    if let Ok(relative) = path.strip_prefix(scratch) {
        return join_container(WORK, relative);
    }
    path.to_string_lossy().into_owned()
}

/// Join a container root and a relative path using `/`.
fn join_container(root: &str, relative: &Path) -> String {
    let suffix = relative
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/");
    if suffix.is_empty() {
        root.to_owned()
    } else {
        format!("{root}/{suffix}")
    }
}

/// Verify the image exists locally; never let `docker run` pull implicitly.
fn ensure_image(kind: SandboxKind, image: &str) -> Result<(), String> {
    let output = Command::new(kind.binary())
        .arg("image")
        .arg("inspect")
        .arg(image)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|err| {
            format!(
                "container runtime '{}' is unavailable: {err}",
                kind.binary()
            )
        })?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "container image '{image}' is not present; run scripts/sandbox-images.sh"
        ))
    }
}

/// Unique container name per invocation.
fn container_name() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    format!(
        "fnscope-run-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

/// Remove the container even when `execute_bounded` killed the CLI.
fn cleanup(kind: SandboxKind, cidfile: &Path, name: &str) {
    let target = std::fs::read_to_string(cidfile)
        .ok()
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| name.to_owned());
    let _ = Command::new(kind.binary())
        .arg("rm")
        .arg("-f")
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = std::fs::remove_file(cidfile);
}

/// Host UID for a non-root container user that can read the project and write scratch.
#[cfg(unix)]
fn host_uid() -> u32 {
    unsafe { libc::getuid() }
}

#[cfg(not(unix))]
fn host_uid() -> u32 {
    65534
}

/// Host GID paired with `host_uid`.
#[cfg(unix)]
fn host_gid() -> u32 {
    unsafe { libc::getgid() }
}

#[cfg(not(unix))]
fn host_gid() -> u32 {
    65534
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::PathBuf;

    fn target() -> RunTarget {
        RunTarget {
            project_root: PathBuf::from("/repo"),
            module_path: PathBuf::from("/repo/src/main.py"),
            function_name: "main".to_owned(),
            class_name: None,
            receiver_args: None,
            param_names: Vec::new(),
            args: json!({}),
            calls: None,
        }
    }

    #[test]
    fn path_mapping_uses_the_read_only_project_and_writable_work_mounts() {
        let project = Path::new("/repo");
        let scratch = Path::new("/tmp/fnscope-run-1");
        assert_eq!(
            map_path(Path::new("/repo/src/a.py"), project, scratch),
            "/workspace/src/a.py"
        );
        assert_eq!(
            map_path(Path::new("/tmp/fnscope-run-1/args.json"), project, scratch),
            "/work/args.json"
        );
        assert_eq!(
            map_path(Path::new("/etc/passwd"), project, scratch),
            "/etc/passwd"
        );
    }

    #[test]
    fn argv_paths_are_mapped_but_flags_are_not() {
        let project = Path::new("/repo");
        let scratch = Path::new("/tmp/fnscope-run-1");
        assert_eq!(
            map_arg(std::ffi::OsStr::new("/repo/src/a.py"), project, scratch),
            OsString::from("/workspace/src/a.py")
        );
        assert_eq!(
            map_arg(std::ffi::OsStr::new("--offline"), project, scratch),
            OsString::from("--offline")
        );
    }

    #[test]
    fn program_mapping_uses_the_image_runtime() {
        let project = Path::new("/repo");
        let scratch = Path::new("/tmp/fnscope-run-1");
        assert_eq!(
            map_program(
                InvokeMode::Python,
                std::ffi::OsStr::new("python3"),
                project,
                scratch
            ),
            OsString::from("python3")
        );
        assert_eq!(
            map_program(
                InvokeMode::Node,
                std::ffi::OsStr::new("/tmp/fnscope-node24"),
                project,
                scratch
            ),
            OsString::from("node")
        );
    }

    #[test]
    fn command_builder_contains_the_sandbox_invariants() {
        let target = target();
        let mut host = Command::new("python3");
        host.arg("-u").arg("/repo/src/main.py").current_dir("/repo");
        let command = command_for(
            SandboxKind::Docker,
            InvokeMode::Python,
            "python:3.13-slim",
            host,
            &target,
            Path::new("/tmp/fnscope-run-1"),
            "fnscope-test",
            Path::new("/tmp/fnscope-run-1/container.cid"),
            Duration::from_secs(5),
        );
        let args: Vec<String> = command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert!(args.contains(&"--network=none".to_owned()));
        assert!(args.contains(&"--read-only".to_owned()));
        assert!(args.contains(&"--cap-drop=ALL".to_owned()));
        assert!(args
            .iter()
            .any(|arg| arg.contains("type=bind,src=/repo,dst=/workspace,readonly")));
        assert!(args
            .iter()
            .any(|arg| arg.contains("type=bind,src=/tmp/fnscope-run-1,dst=/work")));
        assert!(args.iter().any(|arg| arg.contains("/tmp:rw")));
        assert_eq!(
            args.last().map(String::as_str),
            Some("/workspace/src/main.py")
        );
    }
}

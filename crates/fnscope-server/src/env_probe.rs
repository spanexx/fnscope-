//! Read-only probe of the toolchains a new project might target.
//!
//! The probe never installs anything and never leaks an absolute path: it looks
//! executables up on `PATH` (plus `PATHEXT` on Windows), reports whether each is
//! found, and best-effort captures the first line of `--version` under a hard
//! two-second bound.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// One runtime row from the read-only `PATH` probe.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeStatus {
    /// Stable probe key: `node`, `python`, `go`, `cargo` or `docker`.
    pub id: String,
    /// Human-readable name shown in the dialog badge.
    pub label: String,
    /// Bare executable name; never an absolute path.
    pub command: String,
    /// Whether the executable was found on `PATH` or through its override.
    pub ready: bool,
    /// First non-empty `--version` line, truncated to 80 chars, or `null`.
    pub version: Option<String>,
}

/// Reports `node`, `python`, `go`, `cargo` and `docker` availability.
pub fn probe() -> Vec<RuntimeStatus> {
    vec![
        runtime("node", "Node.js", candidates("FNSCOPE_NODE", &["node"])),
        runtime(
            "python",
            "Python",
            candidates("FNSCOPE_PYTHON", &["python3", "python"]),
        ),
        runtime("go", "Go", candidates("FNSCOPE_GO", &["go"])),
        runtime("cargo", "Cargo", candidates("FNSCOPE_CARGO", &["cargo"])),
        runtime("docker", "Docker", vec!["docker".to_owned()]),
    ]
}

/// Builds one runtime row from the first candidate that resolves on `PATH`.
fn runtime(id: &str, label: &str, candidates: Vec<String>) -> RuntimeStatus {
    for candidate in &candidates {
        if let Some(path) = find_command(candidate) {
            return RuntimeStatus {
                id: id.to_owned(),
                label: label.to_owned(),
                command: display_command(candidate),
                ready: true,
                version: first_version_line(&path),
            };
        }
    }
    RuntimeStatus {
        id: id.to_owned(),
        label: label.to_owned(),
        command: display_command(candidates.first().map(String::as_str).unwrap_or("")),
        ready: false,
        version: None,
    }
}

/// Returns the override value when set and non-blank, else the default names.
fn candidates(env: &str, defaults: &[&str]) -> Vec<String> {
    match std::env::var_os(env)
        .map(|value| value.to_string_lossy().into_owned())
        .filter(|value| !value.trim().is_empty())
    {
        Some(value) => vec![value],
        None => defaults.iter().map(|name| name.to_string()).collect(),
    }
}

/// Reduces an override or bare name to its final component so no path leaks out.
fn display_command(candidate: &str) -> String {
    let name = candidate
        .rsplit(|c| c == '/' || c == '\\')
        .next()
        .unwrap_or(candidate);
    if name.is_empty() {
        candidate.to_owned()
    } else {
        name.to_owned()
    }
}

/// Resolves a command on `PATH`, honouring `PATHEXT` on Windows, in pure std.
fn find_command(candidate: &str) -> Option<PathBuf> {
    let path = Path::new(candidate);
    if path.is_absolute() || candidate.contains('/') || candidate.contains('\\') {
        return is_executable(path).then(|| path.to_path_buf());
    }
    let path_var = std::env::var_os("PATH")?;
    let extensions = std::env::var_os("PATHEXT");
    for dir in std::env::split_paths(&path_var) {
        // On Windows a runnable is normally `name.EXE`; checking PATHEXT first avoids
        // accepting an unrelated extensionless file as Ready.
        if let Some(extensions) = &extensions {
            for extension in std::env::split_paths(extensions) {
                let with_extension =
                    dir.join(format!("{candidate}{}", extension.to_string_lossy()));
                if is_executable(&with_extension) {
                    return Some(with_extension);
                }
            }
        }
        let direct = dir.join(candidate);
        if is_executable(&direct) {
            return Some(direct);
        }
    }
    None
}

/// Reports whether a path is an executable file for the current platform.
#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    match std::fs::metadata(path) {
        Ok(metadata) => metadata.is_file() && (metadata.permissions().mode() & 0o111) != 0,
        Err(_) => false,
    }
}

/// Reports whether a path is an executable file for the current platform.
#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

/// Builds the bounded `--version` probe command.
///
/// Windows starts a console for a console child of a GUI process unless
/// `CREATE_NO_WINDOW` is set; without it the New Project dialog flashes a
/// terminal once per installed runtime.
fn version_command(path: &Path) -> Command {
    let mut command = Command::new(path);
    command
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// Captures the first non-empty `--version` line with a two-second bound.
fn first_version_line(path: &Path) -> Option<String> {
    let mut child = version_command(path).spawn().ok()?;
    let stdout = child.stdout.take()?;
    // Drain on a detached thread so a stuck descendant can never pin the probe.
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let mut handle = stdout;
        let mut buffer = [0u8; 256];
        loop {
            match handle.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => {
                    bytes.extend_from_slice(&buffer[..n]);
                    if bytes.len() >= 8192 {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        let _ = sender.send(bytes);
    });

    let deadline = Instant::now() + Duration::from_secs(2);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };

    let output = receiver
        .recv_timeout(Duration::from_secs(1))
        .unwrap_or_default();
    let status = status?;
    if !status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output);
    let line = text.lines().map(str::trim).find(|line| !line.is_empty())?;
    Some(line.chars().take(80).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_reports_every_runtime_without_absolute_paths() {
        let runtimes = probe();
        let ids: Vec<&str> = runtimes.iter().map(|runtime| runtime.id.as_str()).collect();
        assert_eq!(ids, ["node", "python", "go", "cargo", "docker"]);
        for runtime in &runtimes {
            assert!(
                !runtime.command.contains('/') && !runtime.command.contains('\\'),
                "command {:?} must be a bare name",
                runtime.command
            );
        }
    }
}

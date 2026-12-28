use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crate::InvokeMode;

use super::super::{execute_bounded, RunLimits, RunTarget};

use super::core::*;

#[cfg(not(unix))]
pub(super) fn host_gid() -> u32 {
    65534
}

#[cfg(test)]
mod tests {
    use super::super::*;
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

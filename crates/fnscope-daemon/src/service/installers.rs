//! Platform autostart installer adapters behind the service façade.

use super::{ServiceInstaller, ServiceSpec};

/// Returns the autostart installer for the current OS.
pub fn platform_installer(spec: &ServiceSpec) -> Box<dyn ServiceInstaller> {
    #[cfg(target_os = "windows")]
    {
        Box::new(windows::TaskSchedulerInstaller::new(spec.clone()))
    }
    #[cfg(target_os = "macos")]
    {
        Box::new(macos::LaunchAgentInstaller::new(spec.clone()))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Box::new(linux::LinuxInstaller::new(spec.clone()))
    }
    #[cfg(not(any(unix, windows)))]
    {
        Box::new(unsupported::UnsupportedInstaller)
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod linux {
    use std::process::{Command, Stdio};

    use anyhow::{bail, Context, Result};

    use super::{quote_args, ServiceInstaller, ServiceSpec};

    pub(crate) struct LinuxInstaller {
        spec: ServiceSpec,
    }

    impl LinuxInstaller {
        pub(crate) fn new(spec: ServiceSpec) -> Self {
            Self { spec }
        }

        fn config_home() -> std::path::PathBuf {
            std::env::var_os("XDG_CONFIG_HOME")
                .map(std::path::PathBuf::from)
                .filter(|path| !path.as_os_str().is_empty())
                .or_else(|| {
                    std::env::var_os("HOME")
                        .map(|home| std::path::PathBuf::from(home).join(".config"))
                })
                .unwrap_or_else(|| std::path::PathBuf::from("."))
        }

        fn unit_path() -> std::path::PathBuf {
            Self::config_home()
                .join("systemd")
                .join("user")
                .join("fnscope-daemon.service")
        }

        fn desktop_path() -> std::path::PathBuf {
            Self::config_home()
                .join("autostart")
                .join("fnscope-daemon.desktop")
        }

        fn systemd_available() -> bool {
            let Ok(output) = Command::new("systemctl")
                .args(["--user", "show-environment"])
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .output()
            else {
                return false;
            };
            if !output.status.success() {
                return false;
            }
            let text = String::from_utf8_lossy(&output.stdout);
            let manager_home = text.lines().find_map(|line| line.strip_prefix("HOME="));
            let local_home = std::env::var("HOME").ok();
            if let (Some(manager), Some(local)) = (manager_home, local_home.as_deref()) {
                if manager != local {
                    return false;
                }
            }
            let manager_xdg = text
                .lines()
                .find_map(|line| line.strip_prefix("XDG_CONFIG_HOME="))
                .unwrap_or("");
            let local_xdg = std::env::var("XDG_CONFIG_HOME").unwrap_or_default();
            manager_xdg == local_xdg
        }
    }

    impl ServiceInstaller for LinuxInstaller {
        fn label(&self) -> &'static str {
            if Self::systemd_available() {
                "systemd-user"
            } else {
                "xdg-autostart"
            }
        }

        fn install(&self) -> Result<()> {
            if Self::systemd_available() {
                let path = Self::unit_path();
                write_file(&path, &unit_contents(&self.spec))?;
                let status = Command::new("systemctl")
                    .args(["--user", "daemon-reload"])
                    .status()
                    .context("running systemctl --user daemon-reload")?;
                if !status.success() {
                    bail!("systemctl --user daemon-reload failed");
                }
                let status = Command::new("systemctl")
                    .args(["--user", "enable", "fnscope-daemon.service"])
                    .status()
                    .context("enabling fnscope-daemon.service")?;
                if !status.success() {
                    bail!("systemctl --user enable fnscope-daemon.service failed");
                }
                Ok(())
            } else {
                write_file(&Self::desktop_path(), &desktop_contents(&self.spec))
            }
        }

        fn uninstall(&self) -> Result<()> {
            if Self::systemd_available() {
                let _ = Command::new("systemctl")
                    .args(["--user", "disable", "--now", "fnscope-daemon.service"])
                    .status();
                let _ = Command::new("systemctl")
                    .args(["--user", "daemon-reload"])
                    .status();
            }
            let _ = std::fs::remove_file(Self::unit_path());
            let _ = std::fs::remove_file(Self::desktop_path());
            Ok(())
        }

        fn is_installed(&self) -> bool {
            Self::unit_path().is_file() || Self::desktop_path().is_file()
        }

        fn autostart_path(&self) -> String {
            if Self::systemd_available() {
                Self::unit_path().display().to_string()
            } else {
                Self::desktop_path().display().to_string()
            }
        }
    }

    fn write_file(path: &std::path::Path, body: &str) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, body)
            .with_context(|| format!("writing autostart file {}", path.display()))
    }

    pub(crate) fn unit_contents(spec: &ServiceSpec) -> String {
        let exec = quote_args(&spec.program, &spec.command_args());
        format!(
            "[Unit]\nDescription=fnscope persistent daemon\n\n[Service]\nType=simple\nExecStart={exec}\nRestart=on-failure\nRestartSec=2\n\n[Install]\nWantedBy=default.target\n"
        )
    }

    pub(crate) fn desktop_contents(spec: &ServiceSpec) -> String {
        let exec = quote_args(&spec.program, &spec.command_args());
        format!(
            "[Desktop Entry]\nType=Application\nName=fnscope daemon\nComment=Persistent fnscope background service\nExec={exec}\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
        )
    }
}

#[cfg(target_os = "windows")]
mod windows {
    use std::process::Command;

    use anyhow::{bail, Context, Result};

    use super::{quote_args, ServiceInstaller, ServiceSpec};

    const TASK_NAME: &str = "fnscope-daemon";

    pub(crate) struct TaskSchedulerInstaller {
        spec: ServiceSpec,
    }

    impl TaskSchedulerInstaller {
        pub(crate) fn new(spec: ServiceSpec) -> Self {
            Self { spec }
        }

        fn task_command(spec: &ServiceSpec) -> String {
            quote_args(&spec.program, &spec.command_args())
        }
    }

    impl ServiceInstaller for TaskSchedulerInstaller {
        fn label(&self) -> &'static str {
            "task-scheduler"
        }

        fn install(&self) -> Result<()> {
            let command = Self::task_command(&self.spec);
            let status = Command::new("schtasks")
                .args([
                    "/Create", "/TN", TASK_NAME, "/TR", &command, "/SC", "ONLOGON", "/RL",
                    "LIMITED", "/F",
                ])
                .status()
                .context("running schtasks /Create")?;
            if !status.success() {
                bail!("schtasks /Create failed for task {TASK_NAME}");
            }
            Ok(())
        }

        fn uninstall(&self) -> Result<()> {
            let status = Command::new("schtasks")
                .args(["/Delete", "/TN", TASK_NAME, "/F"])
                .status()
                .context("running schtasks /Delete")?;
            if !status.success() {
                // Missing task is already the desired state.
                if self.is_installed() {
                    bail!("schtasks /Delete failed for task {TASK_NAME}");
                }
            }
            Ok(())
        }

        fn is_installed(&self) -> bool {
            Command::new("schtasks")
                .args(["/Query", "/TN", TASK_NAME])
                .status()
                .map(|status| status.success())
                .unwrap_or(false)
        }

        fn autostart_path(&self) -> String {
            format!("Task Scheduler: {TASK_NAME} (ONLOGON)")
        }
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::process::Command;

    use anyhow::{Context, Result};

    use super::{xml_escape, ServiceInstaller, ServiceSpec};

    const LABEL: &str = "com.fnscope.daemon";

    pub(crate) struct LaunchAgentInstaller {
        spec: ServiceSpec,
    }

    impl LaunchAgentInstaller {
        pub(crate) fn new(spec: ServiceSpec) -> Self {
            Self { spec }
        }

        fn plist_path() -> std::path::PathBuf {
            std::env::var_os("HOME")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| std::path::PathBuf::from("."))
                .join("Library")
                .join("LaunchAgents")
                .join(format!("{LABEL}.plist"))
        }
    }

    impl ServiceInstaller for LaunchAgentInstaller {
        fn label(&self) -> &'static str {
            "launchagent"
        }

        fn install(&self) -> Result<()> {
            let path = Self::plist_path();
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&path, plist_contents(&self.spec))
                .with_context(|| format!("writing LaunchAgent {}", path.display()))?;
            let status = Command::new("launchctl")
                .args(["load", "-w", &path.display().to_string()])
                .status()
                .context("running launchctl load")?;
            if !status.success() {
                anyhow::bail!("launchctl load failed for {}", path.display());
            }
            Ok(())
        }

        fn uninstall(&self) -> Result<()> {
            let path = Self::plist_path();
            let _ = Command::new("launchctl")
                .args(["unload", "-w", &path.display().to_string()])
                .status();
            let _ = std::fs::remove_file(path);
            Ok(())
        }

        fn is_installed(&self) -> bool {
            Self::plist_path().is_file()
        }

        fn autostart_path(&self) -> String {
            Self::plist_path().display().to_string()
        }
    }

    pub(crate) fn plist_contents(spec: &ServiceSpec) -> String {
        let mut args = vec![spec.program.display().to_string()];
        args.extend(spec.command_args());
        let args_xml = args
            .iter()
            .map(|arg| format!("        <string>{}</string>", xml_escape(arg)))
            .collect::<Vec<_>>()
            .join("\n");
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n    <key>Label</key>\n    <string>{LABEL}</string>\n    <key>ProgramArguments</key>\n    <array>\n{args_xml}\n    </array>\n    <key>RunAtLoad</key>\n    <true/>\n</dict>\n</plist>\n"
        )
    }
}

#[cfg(not(any(unix, windows)))]
mod unsupported {
    use anyhow::{bail, Result};

    use super::{ServiceInstaller, ServiceSpec};

    pub(crate) struct UnsupportedInstaller;

    impl ServiceInstaller for UnsupportedInstaller {
        fn label(&self) -> &'static str {
            "unsupported"
        }
        fn install(&self) -> Result<()> {
            bail!("autostart installers are not implemented for this platform")
        }
        fn uninstall(&self) -> Result<()> {
            Ok(())
        }
        fn is_installed(&self) -> bool {
            false
        }
        fn autostart_path(&self) -> String {
            "unsupported".to_owned()
        }
    }
}

/// Quotes a program and its args for Exec lines / scheduler commands.
fn quote_args(program: &std::path::Path, args: &[String]) -> String {
    let mut parts = vec![quote_arg(&program.display().to_string())];
    parts.extend(args.iter().map(|arg| quote_arg(arg)));
    parts.join(" ")
}

fn quote_arg(arg: &str) -> String {
    if arg.is_empty() {
        return "\"\"".to_owned();
    }
    if arg
        .chars()
        .any(|ch| ch.is_whitespace() || matches!(ch, '"' | '\\' | '\'' | '$' | '`'))
    {
        format!("\"{}\"", arg.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        arg.to_owned()
    }
}

#[cfg(target_os = "macos")]
fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DaemonConfig;
    use crate::service::ServiceSpec;

    fn spec() -> ServiceSpec {
        let config = DaemonConfig::for_db(
            Some(std::path::Path::new("/tmp/fnscope.db")),
            "127.0.0.1:0".parse().expect("bind"),
        );
        ServiceSpec::new(
            config,
            std::path::PathBuf::from("/opt/fnscope/bin/fnscope"),
            vec!["daemon".to_owned(), "run".to_owned()],
        )
    }

    #[test]
    fn command_args_carry_foreground_db_host_and_port() {
        let args = spec().command_args();
        assert_eq!(args[0], "daemon");
        assert_eq!(args[1], "run");
        assert!(args.contains(&"--foreground".to_owned()));
        assert!(args
            .windows(2)
            .any(|pair| pair == ["--db", "/tmp/fnscope.db"]));
        assert!(args.windows(2).any(|pair| pair == ["--host", "127.0.0.1"]));
        assert!(args.windows(2).any(|pair| pair == ["--port", "0"]));
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn linux_autostart_templates_name_the_daemon_and_store() {
        let unit = linux::unit_contents(&spec());
        assert!(unit.contains("ExecStart=/opt/fnscope/bin/fnscope daemon run --foreground"));
        assert!(unit.contains("--db /tmp/fnscope.db"));
        let desktop = linux::desktop_contents(&spec());
        assert!(desktop.contains("[Desktop Entry]"));
        assert!(desktop.contains("Exec=/opt/fnscope/bin/fnscope daemon run"));
    }

    #[test]
    fn quote_arg_wraps_paths_with_spaces() {
        assert_eq!(quote_arg("plain"), "plain");
        assert_eq!(
            quote_arg("C:/Program Files/fnscope.exe"),
            "\"C:/Program Files/fnscope.exe\""
        );
    }
}

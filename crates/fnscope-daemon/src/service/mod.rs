//! Service management façade and platform autostart installers.
//!
//! The CLI exposes [`ServiceAction`] through `fnscope service ...`; platform
//! adapters only own registering the daemon at login, while runtime start/stop
//! and health checks stay shared in [`ops`].

mod installers;
mod ops;
mod spec;

use anyhow::Result;

pub use installers::platform_installer;
pub use ops::run_service_action;
pub use spec::ServiceSpec;

/// User-facing service action requested from the CLI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServiceAction {
    /// Register autostart and ensure the daemon is running.
    Install,
    /// Stop the daemon and remove autostart registration.
    Uninstall,
    /// Start the daemon if it is not healthy.
    Start,
    /// Stop the daemon.
    Stop,
    /// Stop then start the daemon.
    Restart,
    /// Report daemon health and metadata.
    Status { json: bool },
    /// Print the tail of the daemon log.
    Logs { lines: usize },
    /// Diagnose binary, autostart, discovery, health and token state.
    Doctor { json: bool },
}

/// Platform adapter that registers the daemon at user login.
pub trait ServiceInstaller: Send + Sync {
    /// Human name of the active adapter (`systemd-user`, `xdg-autostart`, `task-scheduler`, ...).
    fn label(&self) -> &'static str;
    /// Idempotently registers autostart for this daemon spec.
    fn install(&self) -> Result<()>;
    /// Removes the autostart registration if present.
    fn uninstall(&self) -> Result<()>;
    /// True when an autostart registration exists.
    fn is_installed(&self) -> bool;
    /// Human path or task name of the autostart registration.
    fn autostart_path(&self) -> String;
}

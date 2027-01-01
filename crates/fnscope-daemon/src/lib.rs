//! Persistent per-user fnscope daemon: runtime, discovery, client and service installers.
//!
//! The daemon composes the existing workspace server and store instead of
//! reimplementing routes. CLI and desktop clients attach over loopback HTTP/SSE
//! with a per-install bearer token.

mod client;
mod config;
mod discovery;
mod lock;
mod runtime;
mod service;
mod supervisor;

pub use client::{discover_token_for_port, AttachedDaemon, DaemonClient};
pub use config::DaemonConfig;
pub use discovery::{probe_health, DaemonDiscovery, DaemonHealth};
pub use runtime::{DaemonRuntime, DaemonStart};
pub use service::{
    platform_installer, run_service_action, ServiceAction, ServiceInstaller, ServiceSpec,
};
pub use supervisor::{DaemonSupervisor, SupervisedChild};

/// Version reported by daemon discovery files and health probes.
pub const DAEMON_VERSION: &str = env!("CARGO_PKG_VERSION");

//! CLI parsing and dispatch for `fnscope daemon` and `fnscope service`.

use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Subcommand;
use fnscope_daemon::{DaemonConfig, DaemonRuntime, ServiceAction, ServiceSpec};

/// Subcommands under `fnscope daemon`.
#[derive(Debug, Subcommand)]
pub enum DaemonCommands {
    /// Run the persistent daemon in the foreground of this process.
    Run {
        /// Accepted for symmetry with the service launcher; stays attached.
        #[arg(long)]
        foreground: bool,
        /// SQLite store path; defaults to FNSCOPE_DB or the per-user directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
        /// Host address to bind.
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        /// Port to bind; 0 lets the OS choose a free loopback port.
        #[arg(long, default_value_t = 0)]
        port: u16,
    },
}

/// Subcommands under `fnscope service`.
#[derive(Debug, Subcommand)]
pub enum ServiceCommands {
    /// Register autostart and ensure the daemon is running.
    Install {
        /// SQLite store path; defaults to FNSCOPE_DB or the per-user directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
    },
    /// Stop the daemon and remove autostart registration.
    Uninstall {
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
    },
    /// Start the daemon if it is not healthy.
    Start {
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
    },
    /// Stop the daemon.
    Stop {
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
    },
    /// Stop then start the daemon.
    Restart {
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
    },
    /// Report daemon health and metadata.
    Status {
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
        /// Print one JSON object.
        #[arg(long)]
        json: bool,
    },
    /// Print the tail of the daemon log.
    Logs {
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
        /// Number of trailing lines to print.
        #[arg(long, default_value_t = 80)]
        lines: usize,
    },
    /// Diagnose binary, autostart, discovery, health and token state.
    Doctor {
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
        /// Print one JSON array.
        #[arg(long)]
        json: bool,
    },
}

impl ServiceCommands {
    fn into_action_and_db(self) -> (ServiceAction, Option<PathBuf>) {
        match self {
            Self::Install { db } => (ServiceAction::Install, db),
            Self::Uninstall { db } => (ServiceAction::Uninstall, db),
            Self::Start { db } => (ServiceAction::Start, db),
            Self::Stop { db } => (ServiceAction::Stop, db),
            Self::Restart { db } => (ServiceAction::Restart, db),
            Self::Status { db, json } => (ServiceAction::Status { json }, db),
            Self::Logs { db, lines } => (ServiceAction::Logs { lines }, db),
            Self::Doctor { db, json } => (ServiceAction::Doctor { json }, db),
        }
    }
}

/// Runs `fnscope daemon run` in the current process until Ctrl+C or SIGTERM.
pub async fn run_daemon(command: DaemonCommands) -> Result<()> {
    match command {
        DaemonCommands::Run {
            foreground,
            db,
            host,
            port,
        } => {
            let _foreground = foreground;
            let bind: SocketAddr = format!("{host}:{port}")
                .parse()
                .with_context(|| format!("invalid daemon bind {host}:{port}"))?;
            let db = crate::with_env_db(db);
            let config = DaemonConfig::for_db(db.as_deref(), bind);
            DaemonRuntime::run_until_signal(config).await
        }
    }
}

/// Executes one `fnscope service ...` action.
pub fn run_service(command: ServiceCommands) -> Result<()> {
    let (action, db) = command.into_action_and_db();
    let bind = SocketAddr::from(([127, 0, 0, 1], 0));
    let spec = service_spec_for_db(db, bind);
    fnscope_daemon::run_service_action(action, &spec)
}

/// Resolves the daemon executable and CLI prefix for one store and bind address.
///
/// Prefers `FNSCOPE_DAEMON_BIN`, then a sibling `fnscope-daemon` binary, and
/// falls back to the current `fnscope` binary with `daemon run` prefix so the
/// four installed surfaces do not need a separate daemon executable.
pub(crate) fn service_spec_for_db(db: Option<PathBuf>, bind: SocketAddr) -> ServiceSpec {
    let db = crate::with_env_db(db);
    let config = DaemonConfig::for_db(db.as_deref(), bind);
    if let Some(explicit) = std::env::var_os("FNSCOPE_DAEMON_BIN") {
        return ServiceSpec::new(config, PathBuf::from(explicit), Vec::new());
    }
    let current = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("fnscope"));
    let daemon_name = if cfg!(windows) {
        "fnscope-daemon.exe"
    } else {
        "fnscope-daemon"
    };
    let sibling = current.with_file_name(daemon_name);
    if sibling.is_file() {
        ServiceSpec::new(config, sibling, Vec::new())
    } else {
        ServiceSpec::new(config, current, vec!["daemon".to_owned(), "run".to_owned()])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::{Cli, Commands};
    use clap::Parser;

    #[test]
    fn daemon_and_service_subcommands_parse() {
        let cli = Cli::try_parse_from([
            "fnscope",
            "daemon",
            "run",
            "--foreground",
            "--db",
            "/tmp/f.db",
            "--port",
            "0",
        ])
        .expect("daemon run parses");
        match cli.command.expect("subcommand") {
            Commands::Daemon {
                command:
                    DaemonCommands::Run {
                        foreground,
                        db,
                        port,
                        ..
                    },
            } => {
                assert!(foreground);
                assert_eq!(db, Some(PathBuf::from("/tmp/f.db")));
                assert_eq!(port, 0);
            }
            other => panic!("unexpected command: {other:?}"),
        }
        let cli = Cli::try_parse_from(["fnscope", "service", "status", "--json"])
            .expect("service status parses");
        match cli.command.expect("subcommand") {
            Commands::Service {
                command: ServiceCommands::Status { json, .. },
            } => assert!(json),
            other => panic!("unexpected command: {other:?}"),
        }
    }

    #[test]
    fn open_foreground_flag_resolves_into_open_command() {
        let cli =
            Cli::try_parse_from(["fnscope", "--foreground", "--port", "0"]).expect("open parses");
        match cli.resolved_command() {
            Commands::Open { foreground, .. } => assert!(foreground),
            other => panic!("unexpected command: {other:?}"),
        }
    }
}

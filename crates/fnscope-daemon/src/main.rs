//! `fnscope-daemon` binary: run the persistent per-user workspace daemon.

use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Parser;
use fnscope_daemon::{DaemonConfig, DaemonRuntime};

#[derive(Debug, Parser)]
#[command(
    name = "fnscope-daemon",
    version,
    about = "Persistent per-user fnscope workspace daemon"
)]
struct Args {
    /// SQLite store path; defaults to the per-user data directory.
    #[arg(long, value_name = "FILE")]
    db: Option<PathBuf>,

    /// Host address to bind (loopback by default).
    #[arg(long, default_value = "127.0.0.1")]
    host: String,

    /// Port to bind; 0 lets the OS choose a free loopback port.
    #[arg(long, default_value_t = 0)]
    port: u16,

    /// Accepted for service/CLI symmetry; the binary always serves in the foreground.
    #[arg(long)]
    foreground: bool,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    let _foreground = args.foreground;
    let bind: SocketAddr = format!("{}:{}", args.host, args.port)
        .parse()
        .with_context(|| format!("invalid daemon bind {}:{}", args.host, args.port))?;
    let config = DaemonConfig::for_db(args.db.as_deref(), bind);
    DaemonRuntime::run_until_signal(config).await
}

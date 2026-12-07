//! Launching the UI: serve the stored workspace and open the default browser.
//!
//! The server is process-bound. `fnscope open` owns it for as long as the
//! terminal session runs, so no background service is left behind.

use std::{
    env,
    io::IsTerminal,
    net::SocketAddr,
    process::{Command, Stdio},
    sync::Arc,
};

use anyhow::Result;
#[cfg(test)]
use fnscope_store::ProjectSummary;
use fnscope_store::Store;

/// Serves the workspace and opens the default browser once the port is live.
pub(crate) async fn serve_with_browser(config: fnscope_server::WorkspaceConfig) -> Result<()> {
    fnscope_server::serve_workspace_with(config, |bind| open_browser(*bind)).await
}

/// Picks the scope label and relative root, delegated to the shared server helper.
#[cfg(test)]
pub(crate) fn project_names(project: &ProjectSummary) -> (String, String) {
    fnscope_server::project_names(project)
}

/// Builds the whole-DB workspace from the shared server helper.
pub(crate) fn stored_workspace_config(
    store: &Arc<Store>,
    bind: SocketAddr,
    invoke_mode: fnscope_server::InvokeMode,
) -> Result<fnscope_server::WorkspaceConfig> {
    fnscope_server::stored_workspace_config(store.as_ref(), bind, invoke_mode)
}

/// Opens the default browser only for an interactive run; tests and CI stay headless.
fn open_browser(bind: SocketAddr) {
    if env::var_os("FNSCOPE_NO_OPEN").is_some() || !std::io::stdout().is_terminal() {
        return;
    }
    let url = browser_url(bind);
    let mut command = if cfg!(target_os = "windows") {
        let mut command = Command::new("cmd");
        command.args(["/C", "start", "", &url]);
        command
    } else if cfg!(target_os = "macos") {
        let mut command = Command::new("open");
        command.arg(&url);
        command
    } else if env::var_os("WSL_DISTRO_NAME").is_some() {
        let mut command = Command::new("cmd.exe");
        command.args(["/C", "start", "", &url]);
        command
    } else {
        let mut command = Command::new("xdg-open");
        command.arg(&url);
        command
    };
    if let Err(error) = command.stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        eprintln!("could not open a browser automatically ({error}); open {url}");
    }
}

/// Browser URL for a listener, mapping a wildcard bind onto loopback.
pub(crate) fn browser_url(bind: SocketAddr) -> String {
    let host = if bind.ip().is_unspecified() {
        "127.0.0.1".to_owned()
    } else if bind.is_ipv6() {
        format!("[{}]", bind.ip())
    } else {
        bind.ip().to_string()
    };
    format!("http://{host}:{}", bind.port())
}

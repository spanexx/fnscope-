//! Launching the UI: serve the stored workspace and open the default browser.
//!
//! The server is process-bound. `fnscope open` owns it for as long as the
//! terminal session runs, so no background service is left behind.

use std::{
    env,
    io::IsTerminal,
    net::SocketAddr,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
};

use anyhow::Result;
use fnscope_store::{ProjectSummary, Store};

/// Serves the workspace and opens the default browser once the port is live.
pub(crate) async fn serve_with_browser(config: fnscope_server::WorkspaceConfig) -> Result<()> {
    fnscope_server::serve_workspace_with(config, |bind| open_browser(*bind)).await
}

/// Picks the scope label and relative root, falling back to the project directory name.
///
/// A project scanned from `.` stores `display_root = "."`, which is not a useful
/// name in the scope switcher. The canonical directory name is stable and safe.
pub(crate) fn project_names(project: &ProjectSummary) -> (String, String) {
    let root_name = Path::new(&project.root)
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or("project")
        .to_owned();
    let display = project.display_root.trim();
    let display_root = if display.is_empty() || display == "." {
        root_name.clone()
    } else {
        display.to_owned()
    };
    let label = if project.label.trim().is_empty() {
        display_root.clone()
    } else {
        project.label.trim().to_owned()
    };
    (label, display_root)
}

/// Builds the whole-DB workspace: every stored project becomes one scope.
pub(crate) fn stored_workspace_config(
    store: &Arc<Store>,
    bind: SocketAddr,
    invoke_mode: fnscope_server::InvokeMode,
) -> Result<fnscope_server::WorkspaceConfig> {
    let projects = store.list_projects()?;
    if projects.is_empty() {
        anyhow::bail!(
            "no stored projects yet; run `fnscope scan <path>` first, or `fnscope open <path>`"
        );
    }
    let scopes = projects
        .into_iter()
        .enumerate()
        .map(|(index, project)| {
            let (label, display_root) = project_names(&project);
            fnscope_server::ScopeConfig {
                id: format!("project-{}", index + 1),
                label,
                note: project.note,
                scan_root: PathBuf::from(&project.root),
                display_root,
                manifest_path: PathBuf::new(),
                project_root: Some(project.root),
                default_function_id: None,
                invoke_mode: Some(invoke_mode),
            }
        })
        .collect::<Vec<_>>();
    let default_scope = scopes[0].id.clone();
    Ok(fnscope_server::WorkspaceConfig {
        scopes,
        default_scope,
        bind,
        invoke_mode,
        db_path: Some(store.path().to_path_buf()),
    })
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

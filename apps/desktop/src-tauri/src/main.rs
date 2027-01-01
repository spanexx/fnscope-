#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Desktop shell: start the existing local server, then point a native window at it.
//!
//! The browser/CLI paths remain the source of truth. The desktop app only owns
//! the in-process listener lifetime, the native window/menu/dialogs, persisted
//! UI state and the command runner behind the integrated terminal.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use anyhow::Context;
use fnscope_server::agent::ui_bridge::{TauriIpcBridge, TauriIpcRuntime};
use fnscope_server::{stored_workspace_config, InvokeMode, WorkspaceServer};
use fnscope_store::Store;
use tauri::{
    AppHandle, Emitter, Listener, Manager, RunEvent, State, WebviewUrl, WebviewWindowBuilder,
};

mod daemon_attach;
mod native_menu;
mod shell;
mod terminal;
mod ui_state;

/// Native Tauri event runtime backing [`TauriIpcBridge`].
struct TauriRuntime {
    app: AppHandle,
}

impl TauriIpcRuntime for TauriRuntime {
    fn emit(&self, event: &str, payload: serde_json::Value) -> Result<(), String> {
        self.app
            .emit(event, payload)
            .map_err(|error| format!("Tauri emit failed: {error}"))
    }

    fn listen(
        &self,
        event: &str,
        handler: Arc<dyn Fn(serde_json::Value) + Send + Sync>,
    ) -> Result<(), String> {
        self.app.listen_any(event, move |message| {
            if let Ok(payload) = serde_json::from_str::<serde_json::Value>(message.payload()) {
                handler(payload);
            }
        });
        Ok(())
    }
}

/// Keeps the server runtime, shutdown handle and pending OS path for the window's lifetime.
struct DesktopState {
    runtime: tokio::runtime::Runtime,
    server: Mutex<Option<WorkspaceServer>>,
    /// One cell per running terminal command, polled by the UI.
    terminal_runs: Mutex<HashMap<String, terminal::RunCell>>,
    /// Startup path from argv, consumed once by the UI after hydration.
    pending_open_path: Mutex<Option<String>>,
}

/// Label prefix shared by all native detachable panel windows.
const PANEL_WINDOW_PREFIX: &str = "fnscope-panel-";

/// Panel id emitted when a native panel window is destroyed; covers every label
/// under the prefix, including `fnscope-panel-api-workbench`.
fn panel_closed_id(label: &str) -> Option<&str> {
    label
        .strip_prefix(PANEL_WINDOW_PREFIX)
        .filter(|id| !id.is_empty())
}

/// Lists currently open native detachable panel window labels.
#[tauri::command]
fn list_panel_windows(app: AppHandle) -> Vec<String> {
    app.webview_windows()
        .into_keys()
        .filter(|label| label.starts_with(PANEL_WINDOW_PREFIX))
        .collect()
}

/// Creates a decorated native panel window with normal desktop window controls.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
fn create_panel_window(
    app: AppHandle,
    label: String,
    url: String,
    title: String,
    width: f64,
    height: f64,
    min_width: f64,
    min_height: f64,
) -> Result<(), String> {
    if !label.starts_with(PANEL_WINDOW_PREFIX) {
        return Err("panel windows must use the fnscope panel label prefix".to_owned());
    }
    if app.get_webview_window(&label).is_some() {
        return Ok(());
    }
    let parsed = url::Url::parse(&url).map_err(|error| format!("invalid panel URL: {error}"))?;
    let title = title.trim();
    let title = if title.is_empty() {
        "fnscope panel"
    } else {
        title
    };
    let window = WebviewWindowBuilder::new(&app, label, WebviewUrl::External(parsed))
        .title(title)
        .inner_size(width.max(320.0), height.max(260.0))
        .min_inner_size(min_width.max(240.0), min_height.max(180.0))
        .resizable(true)
        .minimizable(true)
        .maximizable(true)
        .closable(true)
        .decorations(true)
        .focused(true)
        .build()
        .map_err(|error| format!("could not create panel window: {error}"))?;
    // Secondary windows never show the File/Edit/View menu bar on Windows/Linux.
    #[cfg(not(target_os = "macos"))]
    let _ = window.remove_menu();
    let _ = window.set_focus();
    Ok(())
}

/// Only the main window label or prefixed panel/API labels may be focused.
fn focusable_window_label(label: &str) -> bool {
    label == "main" || label.starts_with(PANEL_WINDOW_PREFIX)
}

/// Focuses and unminimizes the main window or an open detachable panel window.
#[tauri::command]
fn focus_panel_window(app: AppHandle, label: String) -> bool {
    if !focusable_window_label(&label) {
        return false;
    }
    let Some(window) = app.get_webview_window(&label) else {
        return false;
    };
    let _ = window.unminimize();
    let _ = window.show();
    // Existing windows stay reachable even if the OS temporarily refuses
    // foreground activation; callers must never dock a live panel for that.
    let _ = window.set_focus();
    true
}

/// Runs one terminal command off the UI thread.
#[tauri::command]
async fn terminal_run(
    command: String,
    cwd: Option<String>,
) -> Result<terminal::TerminalResult, String> {
    tokio::task::spawn_blocking(move || terminal::run(&command, cwd.as_deref()))
        .await
        .map_err(|error| format!("terminal task failed: {error}"))
}

/// Starts one streamed command; the UI polls its output until done.
#[tauri::command]
fn terminal_start(
    command: String,
    cwd: Option<String>,
    run_id: String,
    state: State<'_, DesktopState>,
) -> Result<terminal::StartResult, String> {
    let run = terminal::new_run();
    let result = terminal::start(&command, cwd.as_deref(), Arc::clone(&run));
    if result.immediate.is_none() {
        let mut runs = state
            .terminal_runs
            .lock()
            .map_err(|_| "terminal state is poisoned".to_owned())?;
        runs.insert(run_id, run);
    }
    Ok(result)
}

/// Returns the next chunk and whether the command finished.
#[tauri::command]
fn terminal_poll(
    run_id: String,
    state: State<'_, DesktopState>,
) -> Result<terminal::PollResult, String> {
    let run = state
        .terminal_runs
        .lock()
        .map_err(|_| "terminal state is poisoned".to_owned())?
        .get(&run_id)
        .cloned()
        .ok_or_else(|| format!("unknown terminal run: {run_id}"))?;
    let result = terminal::poll(&run);
    if result.done {
        if let Ok(mut runs) = state.terminal_runs.lock() {
            runs.remove(&run_id);
        }
    }
    Ok(result)
}

/// Asks a running command to stop.
#[tauri::command]
fn terminal_cancel(run_id: String, state: State<'_, DesktopState>) -> Result<(), String> {
    let run = state
        .terminal_runs
        .lock()
        .map_err(|_| "terminal state is poisoned".to_owned())?
        .get(&run_id)
        .cloned();
    if let Some(run) = run {
        terminal::cancel(&run);
    }
    Ok(())
}

/// Lists directory entries for context-aware prompt completion.
#[tauri::command]
async fn terminal_complete(
    cwd: Option<String>,
    prefix: String,
) -> Result<Vec<terminal::Completion>, String> {
    tokio::task::spawn_blocking(move || terminal::complete(&prefix, cwd.as_deref()))
        .await
        .map_err(|error| format!("completion task failed: {error}"))
}

fn main() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("fnscope desktop runtime");

    let initial_path = shell::existing_arg_path(std::env::args())
        .map(|path| path.to_string_lossy().into_owned())
        .or_else(|| shell::open_path_from_args(std::env::args()));
    let (url, server) = match daemon_attach::attached_url() {
        Some(url) => (url, None),
        None => {
            let config = runtime.block_on(async {
                let store = Store::open_default().context("opening the fnscope store")?;
                stored_workspace_config(
                    &store,
                    SocketAddr::from(([127, 0, 0, 1], 0)),
                    InvokeMode::Simulate,
                )
            });
            let config = match config {
                Ok(config) => config,
                Err(error) => {
                    eprintln!("fnscope could not start: {error}");
                    std::process::exit(1);
                }
            };
            // The terminal inherits the process directory, so start it in the default scope.
            if let Some(scope) = config.scopes.first() {
                if scope.scan_root.is_dir() {
                    let _ = std::env::set_current_dir(&scope.scan_root);
                }
            }
            let server = match runtime.block_on(WorkspaceServer::start(config)) {
                Ok(server) => server,
                Err(error) => {
                    eprintln!("fnscope could not start its local server: {error}");
                    std::process::exit(1);
                }
            };
            let url = url::Url::parse(&format!("http://{}", server.addr()))
                .expect("the bound loopback address is a valid URL");
            (url, Some(server))
        }
    };

    let state = DesktopState {
        runtime,
        server: Mutex::new(server),
        terminal_runs: Mutex::new(HashMap::new()),
        pending_open_path: Mutex::new(initial_path),
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            shell::handle_second_instance(app, args, cwd);
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            ui_state::load_ui_state,
            ui_state::save_ui_state,
            shell::pick_folder,
            shell::pick_file,
            shell::save_file_as,
            shell::set_main_window_title,
            shell::take_pending_open_path,
            list_panel_windows,
            create_panel_window,
            focus_panel_window,
            terminal_run,
            terminal_start,
            terminal_poll,
            terminal_cancel,
            terminal_complete
        ])
        .on_menu_event(|app, event| native_menu::handle_menu_event(app, &event))
        .on_window_event(|window, event| {
            // Broadcast native destruction so the main shell docks a panel even
            // when WebView2 skips beforeunload/BroadcastChannel during close.
            if matches!(event, tauri::WindowEvent::Destroyed) {
                if let Some(panel_id) = panel_closed_id(window.label()) {
                    let _ = window.app_handle().emit("fnscope-panel-closed", panel_id);
                }
            }
            if window.label() == "main" {
                if let tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) =
                    event
                {
                    if let Some(path) = paths.first() {
                        shell::deliver_open_path(window.app_handle(), path);
                    }
                }
            }
        })
        .setup(move |app| {
            // Compose the native IPC UI bridge at runtime: every frontend tool now
            // travels as Tauri events for this desktop process, with the same
            // dispatcher and handlers as the browser/CLI lanes.
            let runtime: Arc<dyn TauriIpcRuntime> = Arc::new(TauriRuntime {
                app: app.handle().clone(),
            });
            let bridge = TauriIpcBridge::new(runtime)
                .map_err(|error| std::io::Error::other(error.to_string()))?;
            let desktop = app.state::<DesktopState>();
            let server = desktop
                .server
                .lock()
                .map_err(|_| std::io::Error::other("server state is poisoned"))?;
            if let Some(server) = server.as_ref() {
                server.set_ui_bridge(Arc::new(bridge));
            }
            drop(server);

            // The palette query keeps the pre-paint script in sync with the saved state.
            let mut window_url = url.clone();
            if let Some(theme) = ui_state::saved_theme(app.handle()) {
                window_url.query_pairs_mut().append_pair("theme", &theme);
            }

            // The app header is the title bar, so the OS draws no second bar above it.
            let mut builder =
                WebviewWindowBuilder::new(app, "main", WebviewUrl::External(window_url))
                    .title("fnscope")
                    .inner_size(1280.0, 860.0)
                    .min_inner_size(900.0, 600.0);

            #[cfg(not(target_os = "macos"))]
            {
                builder = builder.decorations(false).shadow(true);
            }

            // macOS keeps its traffic lights; the overlay puts them over our header.
            #[cfg(target_os = "macos")]
            {
                builder = builder
                    .title_bar_style(tauri::TitleBarStyle::Overlay)
                    .hidden_title(true);
            }

            builder.build()?;
            let menu = native_menu::build(app.handle())?;
            // macOS owns one global NSApp menu shared by every window; on
            // Windows/Linux attach it only to main so newly created detached
            // windows and Tauri's plugin `create_webview_window` path never
            // inherit a File/Edit/View menu bar.
            #[cfg(target_os = "macos")]
            app.set_menu(menu)?;
            #[cfg(not(target_os = "macos"))]
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_menu(menu)?;
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("fnscope desktop app")
        .run(|app, event| match event {
            RunEvent::Exit => {
                if let Some(state) = app.try_state::<DesktopState>() {
                    if let Some(server) = state.server.lock().expect("server state").take() {
                        state.runtime.block_on(server.shutdown());
                    }
                }
            }
            #[cfg(target_os = "macos")]
            RunEvent::Opened { urls } => {
                for url in urls {
                    if let Ok(path) = url.to_file_path() {
                        shell::deliver_open_path(app, &path);
                    }
                }
            }
            #[cfg(target_os = "macos")]
            RunEvent::Reopen { .. } => {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            }
            _ => {}
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_accepts_main_and_panel_labels_only() {
        assert!(focusable_window_label("main"));
        assert!(focusable_window_label("fnscope-panel-assistant"));
        assert!(focusable_window_label("fnscope-panel-api-workbench"));
        assert!(!focusable_window_label("other-window"));
        assert!(!focusable_window_label("fnscope-panel-"));
    }

    #[test]
    fn every_panel_window_label_emits_its_panel_id_on_close() {
        assert_eq!(
            panel_closed_id("fnscope-panel-assistant"),
            Some("assistant")
        );
        assert_eq!(
            panel_closed_id("fnscope-panel-inspector"),
            Some("inspector")
        );
        assert_eq!(panel_closed_id("fnscope-panel-terminal"), Some("terminal"));
        assert_eq!(
            panel_closed_id("fnscope-panel-api-workbench"),
            Some("api-workbench")
        );
        assert_eq!(panel_closed_id("main"), None);
        assert_eq!(panel_closed_id("fnscope-panel-"), None);
    }
}

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Desktop shell: start the existing local server, then point a native window at it.
//!
//! The browser/CLI paths remain the source of truth. The desktop app only owns
//! the in-process listener lifetime, the native window, persisted UI state and
//! the command runner behind the integrated terminal.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use anyhow::Context;
use fnscope_server::agent::ui_bridge::{TauriIpcBridge, TauriIpcRuntime};
use fnscope_server::{stored_workspace_config, InvokeMode, WorkspaceServer};
use fnscope_store::Store;
use tauri::{
    AppHandle, Emitter, Listener, Manager, RunEvent, State, WebviewUrl, WebviewWindowBuilder,
};
use tauri_plugin_dialog::DialogExt;

mod terminal;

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

/// Keeps the server runtime and its shutdown handle alive for the window's lifetime.
struct DesktopState {
    runtime: tokio::runtime::Runtime,
    server: Mutex<Option<WorkspaceServer>>,
    /// One cell per running terminal command, polled by the UI.
    terminal_runs: Mutex<HashMap<String, terminal::RunCell>>,
}

/// Persisted UI state file name under the app data directory.
const UI_STATE_FILE: &str = "ui-state.json";

/// Label prefix shared by all native detachable panel windows.
const PANEL_WINDOW_PREFIX: &str = "fnscope-panel-";

/// Lists currently open native detachable panel window labels.
#[tauri::command]
fn list_panel_windows(app: AppHandle) -> Vec<String> {
    app.webview_windows()
        .into_keys()
        .filter(|label| label.starts_with(PANEL_WINDOW_PREFIX))
        .collect()
}

/// Creates a decorated native panel window with normal desktop window controls.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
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
    let _ = window.set_focus();
    Ok(())
}

/// Focuses and unminimizes an open native detachable panel window.
#[tauri::command]
fn focus_panel_window(app: AppHandle, label: String) -> bool {
    if !label.starts_with(PANEL_WINDOW_PREFIX) {
        return false;
    }
    let Some(window) = app.get_webview_window(&label) else {
        return false;
    };
    let _ = window.unminimize();
    let _ = window.show();
    window.set_focus().is_ok()
}

/// Absolute path of the persisted UI state; creates the parent directory.
fn ui_state_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|error| format!("cannot resolve the app data directory: {error}"))?;
    std::fs::create_dir_all(&dir)
        .map_err(|error| format!("cannot create {}: {error}", dir.display()))?;
    Ok(dir.join(UI_STATE_FILE))
}

/// Reads the saved state as raw JSON for the webview to hydrate.
#[tauri::command]
fn load_ui_state(app: AppHandle) -> Result<Option<String>, String> {
    let path = ui_state_path(&app)?;
    match std::fs::read_to_string(&path) {
        Ok(raw) => Ok(Some(raw)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("cannot read {}: {error}", path.display())),
    }
}

/// Writes the whole state object; a malformed payload is rejected before it lands.
#[tauri::command]
fn save_ui_state(app: AppHandle, state: String) -> Result<(), String> {
    let parsed: serde_json::Value = serde_json::from_str(&state)
        .map_err(|error| format!("UI state is not valid JSON: {error}"))?;
    if !parsed.is_object() {
        return Err("UI state must be a JSON object".to_owned());
    }
    let path = ui_state_path(&app)?;
    std::fs::write(&path, state)
        .map_err(|error| format!("cannot write {}: {error}", path.display()))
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

/// Native folder picker; the blocking call is safe in an async command thread.
#[tauri::command]
async fn pick_folder(app: AppHandle) -> Option<String> {
    app.dialog()
        .file()
        .set_title("Open a folder in fnscope")
        .blocking_pick_folder()
        .and_then(|path| path.into_path().ok())
        .map(|path| path.to_string_lossy().into_owned())
}

/// Palette saved by the last session, used to avoid a paper flash on a graphite launch.
fn saved_theme(app: &AppHandle) -> Option<String> {
    let path = ui_state_path(app).ok()?;
    let raw = std::fs::read_to_string(path).ok()?;
    let value: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let theme = value.get("theme")?.as_str()?;
    matches!(theme, "paper" | "graphite").then(|| theme.to_owned())
}

fn main() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("fnscope desktop runtime");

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

    let state = DesktopState {
        runtime,
        server: Mutex::new(Some(server)),
        terminal_runs: Mutex::new(HashMap::new()),
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            load_ui_state,
            save_ui_state,
            list_panel_windows,
            create_panel_window,
            focus_panel_window,
            terminal_run,
            terminal_start,
            terminal_poll,
            terminal_cancel,
            terminal_complete,
            pick_folder
        ])
        .on_window_event(|window, event| {
            // Broadcast native destruction so the main shell docks a panel even
            // when WebView2 skips beforeunload/BroadcastChannel during close.
            if matches!(event, tauri::WindowEvent::Destroyed) {
                if let Some(panel_id) = window.label().strip_prefix(PANEL_WINDOW_PREFIX) {
                    if matches!(panel_id, "assistant" | "terminal" | "inspector") {
                        let _ = window.app_handle().emit("fnscope-panel-closed", panel_id);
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
            if let Some(theme) = saved_theme(app.handle()) {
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
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("fnscope desktop app")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                if let Some(state) = app.try_state::<DesktopState>() {
                    if let Some(server) = state.server.lock().expect("server state").take() {
                        state.runtime.block_on(server.shutdown());
                    }
                }
            }
        });
}

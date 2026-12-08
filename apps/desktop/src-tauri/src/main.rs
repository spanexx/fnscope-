#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Desktop shell: start the existing local server, then point a native window at it.
//!
//! The browser/CLI paths remain the source of truth. The desktop app only owns
//! the in-process listener lifetime and the native window around the same UI.

use std::net::SocketAddr;
use std::sync::Mutex;

use anyhow::Context;
use fnscope_server::{stored_workspace_config, InvokeMode, WorkspaceServer};
use fnscope_store::Store;
use tauri::{Manager, RunEvent, WebviewUrl, WebviewWindowBuilder};

/// Keeps the server runtime and its shutdown handle alive for the window's lifetime.
struct DesktopState {
    runtime: tokio::runtime::Runtime,
    server: Mutex<Option<WorkspaceServer>>,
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
    };

    tauri::Builder::default()
        .manage(state)
        .setup(move |app| {
            // The app header is the title bar, so the OS draws no second bar above it.
            let mut builder =
                WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url.clone()))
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

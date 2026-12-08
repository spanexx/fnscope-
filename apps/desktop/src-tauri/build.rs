//! Tauri build hook; generates the app context, Windows resources and the
//! app-command ACL manifest for the loopback webview.

fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new().app_manifest(
            tauri_build::AppManifest::new().commands(&[
                "load_ui_state",
                "save_ui_state",
                "terminal_run",
                "pick_folder",
            ]),
        ),
    )
    .expect("tauri build");
}

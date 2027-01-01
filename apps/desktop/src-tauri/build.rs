//! Tauri build hook; generates the app context, Windows resources and the
//! app-command ACL manifest for the loopback webview.

fn main() {
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "load_ui_state",
            "save_ui_state",
            "terminal_run",
            "terminal_complete",
            "pick_folder",
            "pick_file",
            "save_file_as",
            "set_main_window_title",
            "take_pending_open_path",
        ]),
    ))
    .expect("tauri build");
}

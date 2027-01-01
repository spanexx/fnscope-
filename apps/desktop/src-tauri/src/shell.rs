//! Native shell commands and OS path delivery for the Tauri window.

use std::path::{Path, PathBuf};

use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;

use crate::DesktopState;

/// Tauri event carrying one path opened from OS argv, reopen, or drag-drop.
pub(crate) const OPEN_PATH_EVENT: &str = "fnscope-open-path";

/// Picks the first non-flag command-line argument as an initial workspace path.
pub(crate) fn open_path_from_args<I: IntoIterator<Item = String>>(args: I) -> Option<String> {
    args.into_iter()
        .skip(1)
        .find(|arg| !arg.trim().is_empty() && !arg.starts_with('-'))
        .map(|arg| arg.trim().to_owned())
}

/// Sends one OS-opened path to the main window and raises it.
pub(crate) fn deliver_open_path(app: &AppHandle, path: &Path) {
    let text = path.to_string_lossy().into_owned();
    let _ = app.emit_to("main", OPEN_PATH_EVENT, text);
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Native folder picker; the blocking call is safe in an async command thread.
#[tauri::command]
pub(crate) async fn pick_folder(app: AppHandle) -> Option<String> {
    app.dialog()
        .file()
        .set_title("Open a folder in fnscope")
        .blocking_pick_folder()
        .and_then(|path| path.into_path().ok())
        .map(|path| path.to_string_lossy().into_owned())
}

/// Native file picker for opening a file's folder workspace or editor target.
#[tauri::command]
pub(crate) async fn pick_file(app: AppHandle) -> Option<String> {
    app.dialog()
        .file()
        .set_title("Open a file in fnscope")
        .blocking_pick_file()
        .and_then(|path| path.into_path().ok())
        .map(|path| path.to_string_lossy().into_owned())
}

/// Native save dialog for the editor's Save As action; writes the chosen path.
#[tauri::command]
pub(crate) async fn save_file_as(
    app: AppHandle,
    suggested_name: String,
    content: String,
) -> Result<Option<String>, String> {
    let name = suggested_name.trim();
    let name = if name.is_empty() {
        "untitled.txt"
    } else {
        name
    };
    let picked = app
        .dialog()
        .file()
        .set_title("Save file as")
        .set_file_name(name)
        .blocking_save_file()
        .and_then(|path| path.into_path().ok());
    let Some(path) = picked else {
        return Ok(None);
    };
    std::fs::write(&path, content)
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

/// Updates the main OS window title; the UI supplies `<project> — fnscope`.
#[tauri::command]
pub(crate) fn set_main_window_title(app: AppHandle, title: String) -> Result<(), String> {
    let trimmed = title.trim();
    let title = if trimmed.is_empty() {
        "fnscope"
    } else {
        trimmed
    };
    if let Some(window) = app.get_webview_window("main") {
        window
            .set_title(title)
            .map_err(|error| format!("cannot set window title: {error}"))?;
    }
    Ok(())
}

/// Consumes a startup path from argv once so the UI opens it after hydration.
#[tauri::command]
pub(crate) fn take_pending_open_path(state: State<'_, DesktopState>) -> Option<String> {
    state
        .pending_open_path
        .lock()
        .ok()
        .and_then(|mut pending| pending.take())
}

/// Returns the first existing path in argv, used at startup and second-instance.
pub(crate) fn existing_arg_path<I: IntoIterator<Item = String>>(args: I) -> Option<PathBuf> {
    args.into_iter()
        .skip(1)
        .filter(|arg| !arg.trim().is_empty() && !arg.starts_with('-'))
        .map(PathBuf::from)
        .find(|path| path.exists())
}

/// Resolves a path argument from a second instance relative to that process's cwd.
pub(crate) fn second_instance_path(args: &[String], cwd: &str) -> Option<PathBuf> {
    args.iter()
        .skip(1)
        .filter(|arg| !arg.trim().is_empty() && !arg.starts_with('-'))
        .map(|arg| {
            let raw = PathBuf::from(arg);
            if raw.is_absolute() {
                raw
            } else {
                Path::new(cwd).join(raw)
            }
        })
        .find(|path| path.exists())
}

/// Opens a path passed to a second process, or raises the existing main window.
pub(crate) fn handle_second_instance(app: &AppHandle, args: Vec<String>, cwd: String) {
    if let Some(path) = second_instance_path(&args, &cwd) {
        deliver_open_path(app, &path);
        return;
    }
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn argv_paths_skip_flags_and_keep_the_first_path() {
        let args = vec![
            "fnscope".to_owned(),
            "--flag".to_owned(),
            "/tmp/notes".to_owned(),
            "/tmp/other".to_owned(),
        ];
        assert_eq!(open_path_from_args(args), Some("/tmp/notes".to_owned()));
        assert_eq!(open_path_from_args(["fnscope".to_owned()]), None);
    }
}

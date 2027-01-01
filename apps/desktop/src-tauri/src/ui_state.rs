//! Persisted desktop UI state under the OS app data directory.

use std::path::PathBuf;

use tauri::{AppHandle, Manager};

/// Persisted UI state file name under the app data directory.
const UI_STATE_FILE: &str = "ui-state.json";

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
pub(crate) fn load_ui_state(app: AppHandle) -> Result<Option<String>, String> {
    let path = ui_state_path(&app)?;
    match std::fs::read_to_string(&path) {
        Ok(raw) => Ok(Some(raw)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("cannot read {}: {error}", path.display())),
    }
}

/// Writes the whole state object; a malformed payload is rejected before it lands.
#[tauri::command]
pub(crate) fn save_ui_state(app: AppHandle, state: String) -> Result<(), String> {
    let parsed: serde_json::Value = serde_json::from_str(&state)
        .map_err(|error| format!("UI state is not valid JSON: {error}"))?;
    if !parsed.is_object() {
        return Err("UI state must be a JSON object".to_owned());
    }
    let path = ui_state_path(&app)?;
    std::fs::write(&path, state)
        .map_err(|error| format!("cannot write {}: {error}", path.display()))
}

/// Palette saved by the last session, used to avoid a paper flash on a graphite launch.
pub(crate) fn saved_theme(app: &AppHandle) -> Option<String> {
    let path = ui_state_path(app).ok()?;
    let raw = std::fs::read_to_string(path).ok()?;
    let value: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let theme = value.get("theme")?.as_str()?;
    matches!(theme, "paper" | "graphite").then(|| theme.to_owned())
}

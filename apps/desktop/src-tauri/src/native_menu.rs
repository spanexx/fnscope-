//! Native OS application menu for the Tauri shell.
//!
//! Every item emits a real frontend command over `fnscope-menu-command`; no
//! placeholder items. macOS gets the conventional app/File/Edit/View/Window/Help
//! layout, while Windows and Linux get File/Edit/View/Help.
//!
//! macOS has one global NSApp menu shared by all windows (Tauri cannot attach
//! or remove menus per window there). Windows/Linux attach this menu only to
//! the main window, so detached panel/API windows have no OS menu bar.

use tauri::menu::{
    AboutMetadata, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu, HELP_SUBMENU_ID,
    WINDOW_SUBMENU_ID,
};
use tauri::{AppHandle, Emitter, Runtime};

/// Tauri event carrying one frontend menu command id.
pub(crate) const MENU_EVENT: &str = "fnscope-menu-command";

/// Frontend command ids that menu items can emit; each must map in the UI.
pub(crate) const MENU_COMMAND_IDS: &[&str] = &[
    "new-project",
    "open-folder",
    "open-file",
    "save-file",
    "save-file-as",
    "new-file",
    "new-folder",
    "rename-active-file",
    "delete-active-file",
    "search-project",
    "search-repository",
    "quote-selection",
    "view-story",
    "view-map",
    "view-split",
    "view-raw",
    "view-node",
    "toggle-explorer",
    "toggle-terminal",
    "toggle-assistant",
    "toggle-source-control",
    "toggle-live-operator",
    "open-api-workspace",
    "open-workspace",
    "toggle-theme",
    "keyboard-shortcuts",
];

/// Maps a raw menu id to a known frontend command; unknown ids are ignored.
pub(crate) fn command_for_id(id: &str) -> Option<&'static str> {
    MENU_COMMAND_IDS
        .iter()
        .copied()
        .find(|candidate| *candidate == id)
}

/// Emits the clicked item's frontend command to the main window.
pub(crate) fn handle_menu_event<R: Runtime>(app: &AppHandle<R>, event: &MenuEvent) {
    let id: &str = event.id().as_ref();
    if let Some(command) = command_for_id(id) {
        let _ = app.emit_to("main", MENU_EVENT, command.to_owned());
    }
}

fn append_item<R: Runtime>(
    submenu: &Submenu<R>,
    app: &AppHandle<R>,
    id: &str,
    text: &str,
    accelerator: Option<&str>,
) -> tauri::Result<()> {
    let item = MenuItem::with_id(app, id, text, true, accelerator)?;
    submenu.append(&item)
}

fn append_separator<R: Runtime>(submenu: &Submenu<R>, app: &AppHandle<R>) -> tauri::Result<()> {
    submenu.append(&PredefinedMenuItem::separator(app)?)
}

fn about_metadata<R: Runtime>(app: &AppHandle<R>) -> AboutMetadata<'static> {
    let info = app.package_info();
    AboutMetadata {
        name: Some(info.name.clone()),
        version: Some(info.version.to_string()),
        comments: Some("Local function inspector and blueprint workspace".to_owned()),
        ..Default::default()
    }
}

fn file_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Submenu<R>> {
    let menu = Submenu::new(app, "File", true)?;
    append_item(
        &menu,
        app,
        "new-project",
        "New Project\u{2026}",
        Some("CmdOrCtrl+Shift+N"),
    )?;
    append_item(
        &menu,
        app,
        "open-folder",
        "Open Folder\u{2026}",
        Some("CmdOrCtrl+O"),
    )?;
    append_item(
        &menu,
        app,
        "open-file",
        "Open File\u{2026}",
        Some("CmdOrCtrl+Shift+O"),
    )?;
    append_separator(&menu, app)?;
    append_item(&menu, app, "new-file", "New File", Some("CmdOrCtrl+N"))?;
    append_item(&menu, app, "new-folder", "New Folder", Some("Alt+N"))?;
    append_separator(&menu, app)?;
    append_item(&menu, app, "save-file", "Save", Some("CmdOrCtrl+S"))?;
    append_item(
        &menu,
        app,
        "save-file-as",
        "Save As\u{2026}",
        Some("CmdOrCtrl+Shift+S"),
    )?;
    append_separator(&menu, app)?;
    append_item(
        &menu,
        app,
        "rename-active-file",
        "Rename Active File",
        Some("F2"),
    )?;
    append_item(&menu, app, "delete-active-file", "Delete Active File", None)?;
    #[cfg(not(target_os = "macos"))]
    {
        append_separator(&menu, app)?;
        menu.append(&PredefinedMenuItem::close_window(
            app,
            Some("Close Window"),
        )?)?;
        menu.append(&PredefinedMenuItem::quit(app, Some("Exit"))?)?;
    }
    Ok(menu)
}

fn edit_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Submenu<R>> {
    let menu = Submenu::new(app, "Edit", true)?;
    menu.append(&PredefinedMenuItem::undo(app, None)?)?;
    menu.append(&PredefinedMenuItem::redo(app, None)?)?;
    append_separator(&menu, app)?;
    menu.append(&PredefinedMenuItem::cut(app, None)?)?;
    menu.append(&PredefinedMenuItem::copy(app, None)?)?;
    menu.append(&PredefinedMenuItem::paste(app, None)?)?;
    menu.append(&PredefinedMenuItem::select_all(app, None)?)?;
    append_separator(&menu, app)?;
    append_item(
        &menu,
        app,
        "search-project",
        "Search in Project",
        Some("CmdOrCtrl+K"),
    )?;
    append_item(
        &menu,
        app,
        "search-repository",
        "Search in Repository",
        Some("CmdOrCtrl+Shift+F"),
    )?;
    append_separator(&menu, app)?;
    append_item(
        &menu,
        app,
        "quote-selection",
        "Quote Selection to Assistant",
        Some("CmdOrCtrl+Shift+L"),
    )?;
    Ok(menu)
}

fn view_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Submenu<R>> {
    let menu = Submenu::new(app, "View", true)?;
    append_item(&menu, app, "view-story", "Story View", Some("CmdOrCtrl+1"))?;
    append_item(&menu, app, "view-map", "1-Hop View", Some("CmdOrCtrl+2"))?;
    append_item(&menu, app, "view-split", "Split View", Some("CmdOrCtrl+3"))?;
    append_item(&menu, app, "view-raw", "Raw View", Some("CmdOrCtrl+4"))?;
    append_item(&menu, app, "view-node", "Node View", Some("CmdOrCtrl+5"))?;
    append_separator(&menu, app)?;
    append_item(
        &menu,
        app,
        "toggle-explorer",
        "Toggle Explorer",
        Some("CmdOrCtrl+Shift+E"),
    )?;
    append_item(
        &menu,
        app,
        "toggle-terminal",
        "Toggle Terminal",
        Some("CmdOrCtrl+J"),
    )?;
    append_item(
        &menu,
        app,
        "toggle-assistant",
        "Toggle Assistant",
        Some("CmdOrCtrl+Shift+A"),
    )?;
    append_separator(&menu, app)?;
    append_item(
        &menu,
        app,
        "toggle-source-control",
        "Toggle Source Control",
        Some("CmdOrCtrl+Shift+G"),
    )?;
    append_item(
        &menu,
        app,
        "toggle-live-operator",
        "Toggle Live Operator",
        Some("CmdOrCtrl+Shift+H"),
    )?;
    append_item(
        &menu,
        app,
        "open-api-workspace",
        "API Workspace",
        Some("CmdOrCtrl+Shift+W"),
    )?;
    append_item(
        &menu,
        app,
        "open-workspace",
        "Workspace",
        Some("CmdOrCtrl+Shift+P"),
    )?;
    append_item(
        &menu,
        app,
        "toggle-theme",
        "Switch Theme",
        Some("CmdOrCtrl+Shift+T"),
    )?;
    Ok(menu)
}

#[allow(dead_code)]
fn window_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Submenu<R>> {
    let menu = Submenu::with_id(app, WINDOW_SUBMENU_ID, "Window", true)?;
    menu.append(&PredefinedMenuItem::minimize(app, None)?)?;
    menu.append(&PredefinedMenuItem::maximize(app, None)?)?;
    menu.append(&PredefinedMenuItem::fullscreen(app, None)?)?;
    append_separator(&menu, app)?;
    menu.append(&PredefinedMenuItem::close_window(app, None)?)?;
    Ok(menu)
}

fn help_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Submenu<R>> {
    let menu = Submenu::with_id(app, HELP_SUBMENU_ID, "Help", true)?;
    append_item(
        &menu,
        app,
        "keyboard-shortcuts",
        "Keyboard Shortcuts",
        Some("CmdOrCtrl+/"),
    )?;
    #[cfg(not(target_os = "macos"))]
    {
        append_separator(&menu, app)?;
        menu.append(&PredefinedMenuItem::about(
            app,
            Some("About fnscope"),
            Some(about_metadata(app)),
        )?)?;
    }
    Ok(menu)
}

/// Builds the platform-appropriate native application menu.
pub(crate) fn build<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let menu = Menu::new(app)?;
    #[cfg(target_os = "macos")]
    {
        let name = app.package_info().name.clone();
        let app_menu = Submenu::new(app, name, true)?;
        app_menu.append(&PredefinedMenuItem::about(
            app,
            Some("About fnscope"),
            Some(about_metadata(app)),
        )?)?;
        append_separator(&app_menu, app)?;
        app_menu.append(&PredefinedMenuItem::services(app, None)?)?;
        append_separator(&app_menu, app)?;
        app_menu.append(&PredefinedMenuItem::hide(app, None)?)?;
        app_menu.append(&PredefinedMenuItem::hide_others(app, None)?)?;
        app_menu.append(&PredefinedMenuItem::show_all(app, None)?)?;
        append_separator(&app_menu, app)?;
        app_menu.append(&PredefinedMenuItem::quit(app, None)?)?;
        menu.append(&app_menu)?;
    }
    let file = file_menu(app)?;
    menu.append(&file)?;
    let edit = edit_menu(app)?;
    menu.append(&edit)?;
    let view = view_menu(app)?;
    menu.append(&view)?;
    #[cfg(target_os = "macos")]
    {
        let window = window_menu(app)?;
        window.set_as_windows_menu_for_nsapp()?;
        menu.append(&window)?;
    }
    let help = help_menu(app)?;
    #[cfg(target_os = "macos")]
    {
        help.set_as_help_menu_for_nsapp()?;
    }
    menu.append(&help)?;
    Ok(menu)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_menu_command_maps_back_to_itself() {
        assert_eq!(MENU_COMMAND_IDS.len(), 26);
        for id in MENU_COMMAND_IDS {
            assert_eq!(command_for_id(id), Some(*id));
        }
        assert_eq!(command_for_id("quit"), None);
    }
}

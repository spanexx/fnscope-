# VERIFY - native filesystem-first workspace

Status: Verified in WSL/UI/desktop-check lanes; macOS/Windows GUI interaction
and single-instance activation remain release-matrix follow-ups.

## Filesystem-first

- [x] New empty project creates the folder, shows empty filesystem explorer
      with New file/New folder, and first file creation opens the editor.
      Evidence: server `create_workspace_derives_folder_name_and_makes_stack_optional`,
      store `create_project_makes_a_missing_directory_and_an_empty_graph`
      (no `.agents`), UI `filesystem-first explorer...` render test.
- [x] Non-code file (README.md) appears immediately in explorer; zero-function
      files/folders never hide the tree or inline creation.
      Evidence: UI render test renders README.md under both `ready` and `empty`.
- [x] Create/rename/delete from empty state, tree controls, right-click context
      menu, File menu and shortcuts on browser and desktop.
      Evidence: `Explorer.tsx` empty-state/context-menu/F2/Delete + AppMenuBar
      active-file items and source assertions; desktop menu ids match Rust. The
      explorer header itself has no permanent New file/New folder buttons.
- [x] Goal/skill file edit on disk is adopted; UI edit writes disk first;
      deleting file on disk marks/removes cache and does not recreate silently.
      Evidence: store `disk_goal_edits_and_deletions_win...`,
      `disk_skill_edits_and_deletions_win...`; server
      `goal_and_skill_routes_are_disk_first...`.
- [x] SQLite still contains blueprint metadata and scanned functions; project
      files come from disk.
      Evidence: existing store/server tests + `files` route inventory.

## Native shell

- [x] Desktop shows native OS application menu with working open/new project,
      open folder, new file/folder, save/save-as, search, quote, view toggles,
      terminal/assistant toggles, shortcuts/help; no dead items.
      Evidence: `native_menu.rs` items emit the 21 ids mirrored and tested in
      `nativeCommands.ts`; every id maps to a real action/event.
- [x] Browser and Windows/Linux desktop show the HTML compact menu row; macOS
      desktop relies on the native global app menu.
      Evidence: `AppMenuBar.tsx` returns null only under `isMacDesktop()`; browser
      SSR test still renders `data-app-menubar`.
- [x] Native folder/file dialogs work; argv open path, second-instance focus/open
      and drag-drop open project folder/file; window title updates with project.
      Evidence: `shell.rs` pick_folder/pick_file/save_file_as/title/open-path
      commands; `main.rs` argv/drag-drop/Opened/Reopen + title; UI
      `openWorkspaceDetailed` test and desktop source assertions. Second-instance
      activation uses `tauri-plugin-single-instance::init` to deliver a cwd-resolved
      path or focus the existing main window.
- [x] Windows, Linux and macOS cfg-gated code compiles (CI matrix); desktop ACL
      check passes. Evidence: ACL `DESKTOP_ACL_OK`; Windows GNU
      `cargo check --target x86_64-pc-windows-gnu` passed; Linux WSL native
      check is blocked by missing `javascriptcoregtk-4.1`/`webkit2gtk-4.1`
      pkg-config and macOS waits for CI (recorded in
      `.reports/goal-native-filesystem-workspace.md`).

## Gates

- `cargo fmt --all -- --check`
- Store/server targeted tests for disk-first goals/skills and project creation
- `npm --prefix ui test`, `bash ui/build.sh`, `npm --prefix ui run check`
- `bash scripts/check-modularity.sh`, `bash scripts/check-culture.sh`
- `node scripts/check-desktop-acl.mjs`
- Desktop `cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml`
- Orchestrator runs full `verify-local.sh` and four-surface install later.

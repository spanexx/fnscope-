# PRD-TRD - native filesystem-first workspace

Status: Implemented (W1-W5); native multi-OS CI matrix remains the release gate

## Goals

1. A folder is the workspace; opening/creating a folder shows its real contents
   immediately on every OS.
2. SQLite stores blueprint metadata and the scanned function index/cache;
   user-owned project files (source, goals, skills) live on disk and are
   editable there.
3. New Project feels like creating/opening a folder in an IDE.
4. Windows, Linux and macOS get native shell behavior: menus, dialogs, open
   path/drag-drop, single instance, accurate window title, OS shortcuts.
5. All existing function-graph/blueprint/assistant features still work when a
   folder is empty, code-only, or has no schema/draft.

## Black-box modules

### `FilesystemWorkspace` (server facade)

- Owns project-root file listing, create file/folder, rename, delete, read,
  save, and directory inventory. Already mostly exists in `file_routes.rs` /
  `routes/file_mutation_routes.rs`; extend into a clean facade if needed.
- Canonical identity = canonical folder path. Project root display uses folder
  label/name; `project-...` internal ids never become the primary header label.
- Optional hidden/internal entries handling: `.git`, `node_modules`, `target`
  excluded as today; `.agents` goal/skill files remain discoverable and
  editable through workspace/goal/skill APIs and editor.
- Events after mutation refresh explorer, editor and scan coordinator.

### `DiskFirstGoalSkills` (store adapter)

- Reads/adopts `.agents/goals/GOAL.md` and `.agents/skills/<slug>/SKILL.md`
  as canonical content; DB mirror is cache/index only.
- Writes UI/assistant mutations to disk first, then updates cache; if both
  differ, disk wins; file deletion removes/marks stale cache, never recreates
  deleted user files silently.
- Existing goal revisions/active skill metadata can remain DB-side metadata.

### `WorkspaceProject` (UI state)

- New Project flow: path picker/create-folder, blueprint fields optional and
  secondary; on submit ensure directory exists, save blueprint via
  `createProject`, select scope, open explorer/editor focused; no graph-empty
  gate.
- Shell copy uses folder/workspace language: no "scope is empty", "manifest
  loaded", `project-...` as primary title in explorer/canvas/header.
- Explorer: filesystem tree rendered from server file/dir inventory regardless
  of `graph.functions.length`; functions rendered as file children/badges;
  inline create/rename/delete works in empty state, tree, context menu, File
  menu and shortcuts; selection/open file opens editor.
- Canvas empty state offers `New file`, `New folder`, `Open folder`, and
  secondary `Add schema`/`Add draft`; never hides the explorer.

### `NativeShell` (Tauri adapter)

- Native menu built in Rust (`tauri::menu`) with platform-appropriate structure:
  - Windows/Linux: File, Edit, View, Help menu bar (and Window as appropriate).
  - macOS: app menu + File/Edit/View/Window/Help per macOS conventions.
- Menu items map only to real frontend commands through the existing Tauri
  event bridge (open/new project, open folder, new file/folder, save/save-as,
  search, quote, view switches, toggle explorer/terminal/assistant, shortcuts,
  quit/close).
- Keep the HTML File/Edit/View/Help row visible on Windows/Linux desktop
  because Tauri native menu bars are not visible in the frameless window; hide
  it only on macOS desktop where the native global app menu is always visible.
  Browser uses the same HTML compact menu bar.
- Native dialogs for folder/file open/save where supported; open path from
  CLI argv, second-instance event (single-instance plugin if compatible), and
  drag-and-drop onto the window; set window title to `<project> — fnscope`.
- Platform-gated code compiles on Windows, Linux and macOS; capabilities/ACL
  updated for any new plugin/command; no dead menu items.

## Acceptance criteria

1. Create a new empty project: folder exists on disk, explorer shows empty
   filesystem state with New file/New folder, first file creation works and
   opens editor; goals/skills files can be created and edited.
2. Delete/rename a goal/skill file on disk: UI adopts disk state; editing in UI
   writes disk first and survives reload and another machine checkout.
3. A folder containing only a non-code file (e.g. README.md) shows it in
   explorer immediately without scan functions; adding a code file rescans and
   attaches functions.
4. Explorer exposes create/rename/delete in empty state, tree rows, context
   menu, File menu and shortcuts on browser and desktop.
5. Desktop app has native OS menu bar/menus with working commands and
   accelerators on Windows/Linux/macOS; macOS relies on the native global menu,
   while Windows/Linux desktop and browser keep the compact HTML menu row.
6. Opening a folder from OS dialog, argv, second instance or drag-drop opens
   the same workspace; window title reflects project name.
7. Existing assistant, blueprint, watcher, terminal and file-editor flows pass.

## Implementation notes (2027-01-01)

- **Explorer/status:** `Explorer.tsx` ignores `status === 'empty'` as a gate,
  renders `ModuleTree` for real files/directories with zero functions, defaults
  to Files mode, and carries empty-state create actions, context-menu create,
  F2/Delete + File menu rename/delete events (no permanent create buttons in the
  explorer header). `ExplorerHeader.tsx` shows the derived folder label
  with the relative path tooltip. `CanvasStatus.tsx` is extracted from
  `App.tsx`; empty copy and actions are filesystem-first (`New file`, `New
  folder`, `Open folder`; schema/draft ghost actions secondary).
  `ScopeSwitcher`, `ProvenanceStrip`, `InvokeEmpty`, `MapSelection` copy uses
  folder/workspace language.
- **New Project:** `NewProjectDialog.tsx` + `BlueprintDetails.tsx` are
  folder-first; `blueprint.ts` derives the name and allows blank language;
  `ProjectBlueprint::validate` requires only the safe name;
  `POST /api/workspace/create` returns `folder: {name, rootDir}` and creates
  empty folders without `.agents` scaffolding (store creation no longer writes
  `.agents/skills/builtin-default/SKILL.md`; builtins resolve in memory and
  list/read never materialize them).
- **Goals/skills:** `goal_adoption.rs` / `skill_adoption.rs` reconcile disk on
  reads; mutations write/remove canonical files before SQLite cache updates.
  Builtin code-owned skills remain read-only catalog entries; custom skills and
  the active goal are disk-canonical.
- **Native shell:** `native_menu.rs`/`shell.rs`/`ui_state.rs` own the native
  menu, dialogs, window title, argv/drag-drop/macOS open delivery; UI bridges
  through `platform/desktop.ts`, `nativeCommands.ts`, `useNativeShell.ts`;
  desktop hides the HTML menu fallback. `tauri-plugin-single-instance` is
  registered first in `main.rs`; its callback opens a path argument relative
  to the second instance cwd or focuses the main window.
- **Absolute-path containment (2027-01-02, D-161):** `contained()` treats absolute inputs as
  candidates and compares canonical/lexical paths after stripping Windows `\\?\` verbatim
  prefixes (case-insensitive components on Windows), so exact absolute spill and project paths
  work with `workspace.read_file`, `workspace.search_file`, `workspace.delete_temp_file` and
  `workspace.list_dir`; relative paths keep the join + lexical normalize + canonicalize checks.
- **Native shell addendum (2027-01-01):** the native Edit/View menu is attached only to `main`
  on Windows/Linux (`app.set_menu` stays macOS-only global; macOS caveat documented); detached
  panel/API windows have no OS menu bar there. `MENU_COMMAND_IDS`/`NATIVE_MENU_COMMAND_IDS`
  include five additive status actions (26 total) and `fnscope-panel-closed` fires for every
  `fnscope-panel-*` label, including API workbench, so detached window lists stay synced.

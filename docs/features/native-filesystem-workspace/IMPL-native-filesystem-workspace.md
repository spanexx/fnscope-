# IMPL - native filesystem-first workspace

Status: Implemented W1-W5 in commits e8b40b5, 06a15e6, W3-W5 (see git log on feat/native-filesystem-workspace).

## W1 - Filesystem-first explorer and status (UI)

- Remove the `status === 'empty'` gate that hides the file tree/inline input
  when a graph has zero functions and no schemas/drafts; treat files/directories
  as ready workspace content.
- Explorer empty state (no files) shows `New file` / `New folder` and renders the
  inline input; filesystem tree always available when status ready; show
  zero-function files/folders with function badges; create/rename/delete live in
  empty state, context menu, File menu and shortcuts (the explorer header has no
  permanent create buttons).
- Canvas empty state gets `New file`/`New folder` actions and keeps Add
  schema/draft as secondary options.
- Replace scope/manifest/internal-id empty copy with folder/workspace language;
  explorer header shows project folder name (tooltip root path).
- Tests: UI source/render coverage for empty folder, non-code file, create
  workflow, copy and tree.

## W2 - Folder-first New Project (UI + server)

- Change `NewProjectDialog` to folder-first: path picker/create folder primary;
  name derived from folder; language/framework/database/notes optional
  secondary "Blueprint metadata"; on submit create folder + SQLite blueprint,
  select scope and open explorer/editor-focused workspace.
- Server `create_workspace`/`create_project`: create directory if missing,
  write/initialize SQLite blueprint and empty scanned graph; do not create
  schema/draft or require code. Return folder label/name metadata.
- No automatic hidden files unless required; keep `.agents` goal/skill paths
  for W3.

## W3 - Disk-first goals and skills

- Audit `goal_adoption.rs`, `goal_file_helpers.rs`, `skills.rs`,
  `skill_helpers.rs`: make disk `.agents/goals/GOAL.md` and
  `.agents/skills/<slug>/SKILL.md` canonical; cache DB rows as index only.
- On read/list: adopt disk changes/deletions; on UI/assistant mutation: write
  disk first then cache; file deletion propagates (no silent recreation).
- Ensure goals/skills files are reachable/creatable from explorer/editor; add
  server/store tests for edit-on-disk, delete-on-disk, UI write, conflict.
- If SQLite-only metadata is needed (active goal, revisions, active skill id),
  keep it explicitly metadata and documented.

## W4 - Native Tauri shell foundation

- Add platform-gated native menu in `apps/desktop/src-tauri/src/` using
  Tauri menu APIs; emit real app commands over existing event bridge; hide HTML
  menubar in desktop (`isDesktopShell` detection) while browser fallback stays.
- Add native folder/file open-save integration where absent; handle argv path,
  drag-drop, single-instance/activate existing window; set window title to
  project name.
- Update Tauri capabilities/ACL/check script; ensure commands real and
  cross-platform cfg.
- Add/extend Rust/desktop tests where possible; run ACL + desktop cargo check.

## W5 - Docs, drift, gates

- Feature pack + `docs/concepts/filesystem-first-workspace.md`,
  `docs/concepts/native-desktop-shell.md`; update affected PRD-TRD/IMPL docs.
- Drift/ledger entries in this branch.
- Run `cargo fmt --all -- --check`, targeted Rust/store/server tests,
  `npm --prefix ui test`, `bash ui/build.sh`, `npm --prefix ui run check`,
  `bash scripts/check-modularity.sh`, `bash scripts/check-culture.sh`,
  `node scripts/check-desktop-acl.mjs`, desktop `cargo check` (best effort if
  platform libs unavailable in WSL, document honestly).
- Do not run full workspace `verify-local.sh` (orchestrator runs it); keep
  line ceilings (App.tsx 3460, etc.) and split new modules <=450 lines.

## Implementation result

- W1: `ui/src/explorer/Explorer.tsx`, `ExplorerHeader.tsx`, `ModuleTree.tsx`,
  `ExplorerContextMenu.tsx`, `ExplorerSearchResults.tsx`,
  `ui/src/components/CanvasStatus.tsx`, `ui/src/scope/workspaceIdentity.ts`,
  menu/topbar/shortcut events and folder-language copy in shared chrome.
- W2: `ui/src/projects/NewProjectDialog.tsx`, `BlueprintDetails.tsx`,
  `ui/src/blueprints/blueprint.ts`, `ui/src/api.ts` normalizer, server
  `create_workspace` folder-name derivation/optional metadata/folder response,
  model `ProjectBlueprint::validate` language-optional, store creation without
  hidden `.agents` scaffolding.
- W3: `crates/fnscope-store/src/store/{goal_adoption.rs,goal_file_helpers.rs,goals.rs,goal_history.rs,goal_state.rs,skill_adoption.rs,skills.rs,skill_helpers.rs}`,
  server `file_scan.rs` hides `.fnscope-*` markers while keeping `.agents`
  visible; store and server tests for disk edit/delete/UI-write/conflict.
- W4: `apps/desktop/src-tauri/src/{native_menu.rs,shell.rs,ui_state.rs,main.rs}`,
  ACL permission/build command updates, `scripts/check-desktop-acl.mjs` regex,
  `ui/src/platform/{desktop.ts,nativeCommands.ts,useNativeShell.ts,openWorkspace.ts}`,
  `ui/src/files/saveAs.ts`, `AppMenuBar.tsx` desktop hiding, `TopBar.tsx`
  shortcut event, `App.tsx` title/open-path wiring.
  `tauri-plugin-single-instance` added to `apps/desktop/src-tauri/Cargo.toml`
  and registered first in `main.rs`; callback resolves a relative cwd path or
  focuses the main window.
- W5: contract/concepts/feature docs, drift D-139 and
  `.reports/goal-native-filesystem-workspace.md`.

## Non-goals for this job

- Persistent daemon/autostart/service install (separate pack).
- Rewriting the function scanner or moving scanned functions out of SQLite.
- Full code editor replacement (LSP/tabs) beyond filesystem-first workspace.
- Fake native menu entries or platform-specific behavior guesses without
  docs/source verification.

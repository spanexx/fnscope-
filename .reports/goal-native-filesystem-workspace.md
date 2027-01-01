# Job report — native filesystem-first workspace

Job: `feat/native-filesystem-workspace` (exclusive worktree)
Date: 2027-01-01
Owner: delegated subagent for orchestrator

## Status

Implemented W1-W5 on branch `feat/native-filesystem-workspace`, including
single-instance activation through `tauri-plugin-single-instance`.

## Commits

- `e8b40b5` feat(workspace): render real files first in explorer and canvas empty state (W1)
- `06a15e6` feat(projects): make new project folder-first with optional blueprint metadata (W2)
- `83e637e` feat(store): make goal and skill files disk-canonical with cache reconciliation (W3)
- `fefbc30` feat(desktop): add native menu, dialogs, open-path and title shell (W4)
- W5 docs/drift/report commit is the tip commit on `feat/native-filesystem-workspace`.

## Files

- UI W1: `ui/src/explorer/{Explorer.tsx,ExplorerHeader.tsx,ModuleTree.tsx,ExplorerContextMenu.tsx,ExplorerSearchResults.tsx}`,
  `ui/src/components/{CanvasStatus.tsx,ScopeSwitcher.tsx,ProvenanceStrip.tsx,TopBar.tsx,AppMenuBar.tsx}`,
  `ui/src/scope/workspaceIdentity.ts`, `ui/src/invoke/InvokeEmpty.tsx`,
  `ui/src/views/MapSelection.tsx`, `ui/src/App.tsx`, `ui/scripts/test-lib.mjs`.
- UI W2: `ui/src/projects/{NewProjectDialog.tsx,BlueprintDetails.tsx}`,
  `ui/src/blueprints/blueprint.ts`, `ui/src/api.ts`, `ui/src/App.tsx`.
- Server/store W2-W3: `crates/fnscope-model/src/lib.rs`,
  `crates/fnscope-server/src/routes/{workspace_routes.rs,file_scan.rs}`,
  `crates/fnscope-store/src/store/{projects.rs,goals.rs,goal_adoption.rs,goal_file_helpers.rs,goal_helpers.rs,goal_history.rs,goal_state.rs,skills.rs,skill_adoption.rs,skill_helpers.rs}`,
  tests `crates/fnscope-store/src/tests/{part01.rs,part09.rs,part17.rs}`,
  `crates/fnscope-server/src/tests/{part04.rs,part27.rs}`.
- Tauri W4: `apps/desktop/src-tauri/src/{main.rs,native_menu.rs,shell.rs,ui_state.rs}`,
  `apps/desktop/src-tauri/{build.rs,permissions/app.toml}`, `apps/desktop/README.md`,
  `scripts/check-desktop-acl.mjs`,
  `ui/src/platform/{desktop.ts,nativeCommands.ts,useNativeShell.ts,openWorkspace.ts}`,
  `ui/src/files/saveAs.ts`, `ui/src/components/{AppMenuBar.tsx,TopBar.tsx}`, `ui/src/App.tsx`.
- Docs W5: `docs/contract/rust-api.md`,
  `docs/concepts/{filesystem-first-workspace.md,native-desktop-shell.md}`,
  `docs/features/native-filesystem-workspace/*`, `docs/drift.md` D-139.

## Tests and gates

- `cargo fmt --all -- --check` and desktop manifest `cargo fmt -- --check`
- `CARGO_BUILD_JOBS=1 cargo test -p fnscope-store --lib -- --test-threads=1`
- `CARGO_BUILD_JOBS=1 cargo test -p fnscope-server --lib -- --test-threads=1`
- `npm --prefix ui test`, `bash ui/build.sh`, `npm --prefix ui run check`
- `bash scripts/check-modularity.sh`, `bash scripts/check-culture.sh`
- `node scripts/check-desktop-acl.mjs`
- `CARGO_BUILD_JOBS=1 cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml --target x86_64-pc-windows-gnu`
- `CARGO_BUILD_JOBS=1 cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml` (Linux native, expected pkg-config limitation)

## Results

- `cargo fmt --all -- --check`: passed (recorded before commits; rerun below if changed).
- Store: `test result: ok. 126 passed; 0 failed` (test-threads=1).
- Server: `test result: ok. 689 passed; 0 failed` (test-threads=1); includes new
  `goal_and_skill_routes_are_disk_first_for_edits_deletes_and_writes` and
  `opening_a_file_reports_the_scanned_folder_and_relative_file` route tests.
  The final store-only skill-description equivalence tweak was re-verified by
  the store suite (`126 passed`).
- UI: `npm --prefix ui test` -> 299 tests, 299 pass, 0 fail; includes new
  filesystem-first explorer/canvas render test, folder-first new-project render
  test and native-command/Rust id sync test.
- UI build/check: `bash ui/build.sh` + `node scripts/check-ui.mjs` ->
  `UI_CHECK_OK (371 source files)`.
- Modularity: `MODULARITY_OK: scanned 930 files, 57 debt entries (hard cap 450 lines)`;
  tightened debt manifest `ui/src/App.tsx 3435` and `ui/src/api.ts 2811`.
- Culture: `CULTURE_OK`.
- Desktop ACL: `DESKTOP_ACL_OK (12 invoked, 15 registered)`.
- Desktop `cargo check --target x86_64-pc-windows-gnu`: passed (after fixing
  the `Manager` import in `ui_state.rs`; final rerun `Finished dev profile`).
- Desktop Linux native `cargo check`: failed in dependency build script
  `javascriptcore-rs-sys v2.1.0` because Debian WSL lacks
  `javascriptcoregtk-4.1.pc` (`pkg-config` not found), before compiling
  `fnscope-desktop`; macOS cfg branch reviewed statically and deferred to CI
  matrix.

## DESKTOP / OS coverage

- Rust native menu: Windows/Linux File/Edit/View/Help; macOS app menu +
  File/Edit/View/Window/Help; 21 real frontend command ids mirrored in
  `ui/src/platform/nativeCommands.ts` and covered by UI tests.
- Native commands: `pick_folder`, `pick_file`, `save_file_as`,
  `set_main_window_title`, `take_pending_open_path`; ACL allowlist and
  `build.rs` updated; `node scripts/check-desktop-acl.mjs` passes.
- Open path: argv startup path (`take_pending_open_path`), drag-drop
  (`DragDropEvent::Drop`), macOS `RunEvent::Opened`/`Reopen`, and native
  Open File dialog all deliver paths to the same UI `openWorkspaceDetailed`
  handler; file paths return the relative file target for the editor.
- Window title updates to `<project> — fnscope` from `useNativeShell`.
- HTML File/Edit/View/Help menu bar returns null in the desktop shell while
  browser SSR/render tests keep the HTML fallback.
- Single-instance plugin `tauri-plugin-single-instance 2.5.5` registered first
  in `main.rs`: callback resolves a second instance path against its cwd and
  delivers `fnscope-open-path`, else focuses/unminimizes `main`.
- WSL lacks `webkit2gtk-4.1` pkg-config, so Linux desktop `cargo check` cannot
  run here; Windows GNU target check result is recorded in Results below.
  macOS cfg branch was reviewed statically and relies on the release CI matrix.

## Risks / remaining

- Native menu on the frameless Windows/Linux window relies on Tauri/muda's
  window menu; visual verification on the installed desktop app is an
  orchestrator four-surface step.
- Builtin skills (`builtin-default`, mode cookbooks) remain code-owned
  read-only catalog entries materialized on skill listing; custom skills and
  the active goal are disk-canonical.
- `.fnscope-owner` markers are still written on explicit goal/skill writes for
  backward compatibility but are hidden from the file inventory
  (`.fnscope-*`); `.fnscope-ignored` is no longer written.

## Next

- Orchestrator: review W1-W5, run full `verify-local.sh`, four-surface install
  and platform CI matrix (Windows/Linux/macOS).

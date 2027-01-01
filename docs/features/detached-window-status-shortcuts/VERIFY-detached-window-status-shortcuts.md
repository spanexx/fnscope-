# VERIFY — detached-window-status-shortcuts

## Status

Implementation and source/test changes are complete in the worktree
`feature-detached-window-status-shortcuts` (base `fix/visible-header-menus`).
**Gates are pending the orchestrator; no full UI test, UI build, cargo test or surface
reinstall gate has been run by the implementation sub-agent.**

## Gates for the orchestrator

Run in WSL Debian from the worktree root:

1. `npm --prefix ui test` — existing 300+ tests plus the five new UI tests; updated hint
   assertions in `desktop menu bar...` and `status bar renders...` must pass.
2. `node ui/scripts/check-ui.mjs --source` (and full check after `bash ui/build.sh`).
3. `bash scripts/check-modularity.sh` — `App.tsx` must remain at 3435 lines (ceiling 3435);
   new files under 450; `AssistantPanel.tsx` untouched at 1750.
4. `bash scripts/check-culture.sh` — new pack GRILL/PRD-TRD/IMPL and drift D-146 format.
5. `cargo fmt --all -- --check` and targeted Rust tests in
   `apps/desktop/src-tauri` (`cargo test` for `native_menu` and `main` helper tests; Tauri
   compile on Windows/Linux target; macOS cfg branch review because only one cfg compiles).
6. Rebuild/reinstall browser, WSL CLI and Tauri desktop surfaces per
   `docs/workflows/surface-checklist.md`; verify installed Tauri window behavior.

## Manual surface checks (to run)

- Main window: File/Edit/View/Help row visible on Windows/Linux/browser; macOS global menu
  visible; new View items present with shortcut hints; each action works.
- Detached Assistant, Inspector, Terminal, API Workspace windows: no File/Edit/View menu bar
  (Windows/Linux); bottom minimal status bar visible above bottom edge; switcher tabs list the
  other open detached windows only; clicking a tab raises/focuses it.
- Open/dock/close each panel and API workspace: tabs add/remove immediately in every detached
  window; closing API workspace removes its tab via `fnscope-panel-closed` /
  BroadcastChannel; browser lane shows no tabs and no errors.
- Shortcut audit in main and detached windows: `Ctrl/Cmd+Shift+G` Source Control,
  `Ctrl/Cmd+Shift+H` Live Operator (`Mod+Shift+O` avoided for Open File), `Ctrl/Cmd+Shift+W` API Workspace, `Ctrl/Cmd+Shift+P`
  Workspace, `Ctrl/Cmd+Shift+T` theme, `Ctrl/Cmd+Alt+1..4` focus windows; verify hints show
  Cmd/Option glyphs on macOS via `shortcutTitle`/`shortcutLabel`.
- Typing guards: shortcuts do nothing while focus is in inputs/textareas/contentEditable or while
  a modal dialog is open; modal/dialog guard blocks dispatch; composing/defaultPrevented ignored.
- Detached focus when target closed: no-op (no window created); pressed inside current window:
  no-op.

## Known risks / caveats

- macOS cannot strip the global NSApp menu per window; detached macOS windows still see the
  shared app menu at the OS top (documented in GRILL and Rust module docs).
- Native menu commands on macOS are emitted to the main window (`emit_to("main")`), matching the
  existing command contract; JS `GlobalShortcutHost` handles chords in every window, but an OS
  menu accelerator fired while a detached window is focused may route to main.
- Panel-window API shortcut opens/focuses via `openApiWorkspaceWindow`; browser panel documents
  have no overlay fallback and treat it as a no-op.
- Detached list store is runtime-only (not persisted); startup recovers from `listPanelWindows`
  + `fnscope-panel-closed` + workspace recovery as before.
- `App.tsx` was kept at its exact debt ceiling by compacting a few lines/blank lines; orchestrator
  should re-run modularity immediately if other stacks edit `App.tsx`.

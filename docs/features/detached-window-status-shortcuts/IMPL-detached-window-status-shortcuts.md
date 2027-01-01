# IMPL — detached-window-status-shortcuts

## Files added

- `ui/src/state/shortcutEvents.ts` — shortcut action event names + `dispatchShortcutEvent`.
- `ui/src/state/detachedWindows.ts` — pure detached-window catalog, labels, event payload
  resolution, list normalization, current window detection, switcher filtering.
- `ui/src/state/useDetachedWindows.ts` — cross-window store, BroadcastChannel/native lifecycle
  sync hook, read hook, open/close note actions, open-window list refresh.
- `ui/src/state/useShortcutEvents.ts` — App-level Live Operator and panel-window API Workspace
  shortcut event listeners.
- `ui/src/components/GlobalShortcutHost.tsx` — capture-phase global shortcut dispatcher mounted
  once inside `ThemeProvider`.
- `ui/src/components/DetachedWindowStatusBar.tsx` — shared minimal detached footer with identity,
  optional detail, and other-window switcher tabs.
- `ui/src/apiworkbench/WorkbenchStatusDetail.tsx` — compact API request/verdict summary used in
  the shared detached bar.
- `docs/features/detached-window-status-shortcuts/{GRILL,PRD-TRD,IMPL,VERIFY}-*.{txt,md}`.

## Files changed

- `ui/src/state/shortcuts.ts` — new key constants, catalog entries/groups, matcher,
  action resolution, modal/typing guard helpers.
- `ui/src/state/panelSync.ts` — additive `detached-windows` message type + normalization.
- `ui/src/state/useWorkspaceSync.ts` — ignore `detached-windows` in snapshot state flow.
- `ui/src/state/webviewGuards.ts` — allow unblocked global app chords to reach the host.
- `ui/src/components/AppShell.tsx` — optional `statusBar` slot.
- `ui/src/components/DetachedWindowStatusBar` wiring in `App.tsx` via `statusBar` prop;
  `useDetachedWindowSync`, `useShortcutEvents`, panel open/close note calls in `updatePanel`/
  reconcile. `App.tsx` remains at its 3435-line ceiling (line compaction used, no debt raised).
- `ui/src/source-control/useSourceControlHost.ts` — listens for Source Control toggle event.
- `ui/src/source-control/SourceControlTrigger.tsx` — shortcut title/aria hints.
- `ui/src/components/ProvenanceStrip.tsx` — Live Operator and Workspace shortcut hints.
- `ui/src/components/ThemeProvider.tsx` — mounts `GlobalShortcutHost`; listens theme toggle event.
- `ui/src/components/ThemeSwitch.tsx` — theme shortcut title/aria hints.
- `ui/src/components/AppMenuBar.tsx` — panel/API document guard, five new View menu items,
  global chord guard handoff; remains <=450 lines.
- `ui/src/components/ShortcutHelpDialog.tsx` — adds `Windows` group ordering.
- `ui/src/platform/nativeCommands.ts` — five new native command ids/actions/event dispatch.
- `ui/src/apiworkbench/workspaceWindow.tsx` — API trigger hints + toggle event listener,
  note-open calls, `useDetachedWindowSync` in API window.
- `ui/src/apiworkbench/WorkbenchHeader.tsx` — Live Operator/theme hints + API-window Live
  Operator event listener.
- `ui/src/apiworkbench/ApiWorkbench.tsx` — replaces footer with shared detached status bar;
  remains <=450 lines.
- `ui/src/input.css` — detached status styles and panel-window bottom-bar layout fixes.
- `apps/desktop/src-tauri/src/main.rs` — panel close id helper/emission for all labels, main-only
  Windows/Linux menu attachment, non-macOS panel menu removal, helper unit test.
- `apps/desktop/src-tauri/src/native_menu.rs` — five new View items/accelerators and ids; count
  test 21 -> 26; macOS caveat comment.
- `ui/scripts/test-lib.mjs` — updated existing shortcut-hint expectations; added tests for
  catalog/matcher/normalization/switcher/status-bar render/source wiring/menu stripping.
- Docs: `docs/contract/rust-api.md`, `docs/drift.md` (D-146), and addenda in
  `docs/features/{workspace-ui,api-workbench,desktop-ide,assistant-ui-upgrade,native-filesystem-workspace}/`.

## Implementation phases

1. **Pure catalog + sync primitives:** `shortcutEvents.ts`, extended `shortcuts.ts`,
   `detachedWindows.ts`, `panelSync.ts` message, `useDetachedWindows.ts` store.
2. **Shared bar + app mounting:** `DetachedWindowStatusBar`, `AppShell` slot, App statusBar +
   window sync/notes, API workspace bar/footer, CSS.
3. **Menu stripping + native menu parity:** `main.rs`, `native_menu.rs`, `nativeCommands.ts`,
   `AppMenuBar` guard/items.
4. **Shortcut host + visible hints:** `GlobalShortcutHost`, `ThemeProvider`, `useShortcutEvents`,
   `useSourceControlHost`, trigger/strip/api/theme/header hints, webview guard handoff.
5. **Tests and docs:** update existing assertions, add new tests, feature pack, contract/drift.

## Test additions

- `detached window catalog labels, normalization and switcher exclusion stay pure` — descriptors,
  labels, short/full payload normalization, invalid payload rejection, switcher exclusion/order,
  sync message normalization.
- `global shortcut catalog covers status actions and detached window focus` — catalog entries,
  uniqueness, platform labels, matcher modifier/code fallback, action resolution, suppression.
- `detached status bar renders other-window tabs with shortcut hints and focuses them` — source
  markers, no main-only controls, app/shell/api mounting, CSS layout hooks.
- `detached status bar static render excludes the current window and degrades gracefully` —
  assistant/API windows, empty list, overlay no-switcher fallback.
- `global shortcut host, visible hints and detached window menu stripping are wired` — event
  wiring, hints, menu guard/items, native command parity, Rust menu/close handling.
- Rust: `every_panel_window_label_emits_its_panel_id_on_close`,
  `every_menu_command_maps_back_to_itself` (26 ids).

## Modularity / contract notes

- New files stay under 450 lines; `App.tsx` kept exactly 3435; `AssistantPanel.tsx` untouched.
- No locked Rust types or JSON schemas changed. New Tauri command-id strings are additive in
  both `MENU_COMMAND_IDS` and `NATIVE_MENU_COMMAND_IDS`.
- Detached focus shortcuts intentionally no-op when the target window is not open.
- Shortcut map: Source Control `Mod+Shift+G`, Live Operator `Mod+Shift+H` (`Mod+Shift+O` was
  rejected because native File > Open File owns `CmdOrCtrl+Shift+O`), API Workspace
  `Mod+Shift+W`, Workspace `Mod+Shift+P`, Switch Theme `Mod+Shift+T`, focus
  Assistant/Inspector/API Workspace/Terminal `Mod+Alt+1..4`.

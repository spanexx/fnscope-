# IMPL: fnscope workspace UI

**Slug:** workspace-ui
**Status:** Approved (delegated)
**Date:** 2026-11-26

## Phase Plan

### Phase 0: Guardrails, drift and pack lock

**Build:**
- Add the Preview→Story drift entry and record the server `fn_graph` comment-vs-code validation
  gap in `docs/drift.md` before touching either area.
- Add a path-specific origin mapping so the new UI/scope modules require
  `docs/features/workspace-ui/`; keep the base mapping for untouched base files.
- Add `ui/scripts/check-ui.mjs` and `scripts/check-ui-contract.mjs` with `--self-test` fixtures
  that prove both a good and a bad input (no false-green check without a negative probe).
- Add `ui/package.json` scripts `check`, `check:source`, and `test`; add the pure-helper test.
- Add the UI build and checks to `scripts/test-all.sh` before the release build (the chosen
  freshness mechanism), and wire `check-ui-contract.mjs` into `scan-fixture.sh`.
- Add `.gitattributes` (`* text=auto eol=lf`) and normalize the tracked files that still carry
  CR bytes in the committed fixtures; use `tr -d '\r'`, never `sed 's/\r$//'`.
- Lock the pack documents; freeze the additive contract addendum shape.

**Verify:**
- [ ] `bash scripts/check-culture.sh --self-test` -> `CULTURE_SELFTEST_OK`
- [ ] `bash scripts/check-culture.sh` -> `CULTURE_OK` (pack present, GRILL locked, no CRLF/paths)
- [ ] `node ui/scripts/check-ui.mjs --self-test` -> `UI_CHECK_SELFTEST_OK`
- [ ] `node scripts/check-ui-contract.mjs --self-test` -> `UI_CONTRACT_SELFTEST_OK`
- [ ] `git diff --check` clean

**Blocked by:** nothing.

### Phase 1: Server scope registry and additive API

**Build:**
- New `crates/fnscope-server/src/workspace.rs` (or `scope.rs`) with `ScopeConfig`,
  `WorkspaceConfig`, `ScopeDescriptor`, `ScopeList`, per-scope cache and error handling.
- Additive routes: `/api/scopes`, `/api/scopes/{id}/fn-graph.json`, `/api/scopes/{id}/invoke`;
  default-scope wrappers for the existing routes.
- Contract addendum in `docs/contract/rust-api.md`; the **orchestrator writes it**, no locked
  symbol renamed/removed.
- Path canonicalization, scope-id whitelist, Host/Origin checks, CSP header for embedded assets,
  manifest/request size and count limits, loopback default/no CORS, Node timeout/process cleanup,
  concurrency cap, no source in logs.
- Tests: two-scope isolation, same `fnId` collision, unknown/corrupt scope, default compatibility,
  cache invalidation, traversal rejection, origin rejection.

**Verify:**
- [ ] `cargo fmt --all -- --check`
- [ ] `cargo test -p fnscope-server`
- [ ] `cargo test --workspace`
- [ ] `bash scripts/smoke-server.sh` still prints `SERVER_SMOKE_OK`

**Blocked by:** Phase 0.

### Phase 2: CLI workspace configuration and multi-scope watching

**Build:**
- `fnscope.workspace.json` parsing and validation; relative-path resolution; duplicate/empty id
  rejection; absolute-path warning.
- `open` flags `--workspace`, `--scope ID=PATH`, `--default-scope`; env equivalents.
- Workspace scan into `.fnscope/scopes/<id>/fn-graph.json`; single-scope behavior unchanged.
- Multi-scope watcher with per-scope failure isolation; keep the existing single-scope watcher.
- Tests for parsing, precedence, single-scope compatibility, watcher fingerprints.

**Verify:**
- [ ] `cargo fmt --all -- --check`
- [ ] `cargo test -p fnscope-cli`
- [ ] A two-scope fixture scan produces both manifests
- [ ] `bash scripts/test-all.sh` -> `ALL_TESTS_OK`

**Blocked by:** Phase 1 public route/type shape.

### Phase 3: UI foundation, theme and shell

**Before this phase:** run the `opensrc` skill for the OFL `@fontsource` IBM Plex packages and
record the dependency analysis below.

**Build:**
- `ui/src/lib/{types,graph,format}.ts`, `ui/src/api.ts`, `ui/src/state/*`.
- `ui/src/components/{AppShell,ScopeSwitcher,ThemeProvider,Toast,EmptyState,Badge,Button,
  IconButton,CodeBlock}.tsx`.
- `ui/src/main.tsx` fetch/mount only; scope list fetch with compatibility fallback.
- Paper/Graphite CSS variables, bundled IBM Plex, Tailwind build, no CDN; one asset bundle.
- Loading/empty/error states; provenance strip; platform-aware shortcut hints; global shortcut
  registry; focus/inert primitives.

**Verify:**
- [ ] `node ui/scripts/check-ui.mjs --source` -> `UI_CHECK_OK`
- [ ] `npm test` pure-helper tests green
- [ ] Reviewer PASS; the orchestrator runs `bash ui/build.sh` after integration and records
      emitted sizes
- [ ] The build works from PowerShell/WSL and emits one bundle

**Blocked by:** Phase 1 JSON shape; Phase 0 guardrails.

### Phase 4: Explorer

**Build:**
- `ui/src/explorer/{Explorer,Search,FunctionList,ModuleTree,entryPoints}.tsx|ts`.
- Graph-derived entry points with 24-item cap and show-all; module tree; search; selection and
  reveal; breadcrumb prepend/append/truncate/back.
- Scope switch resets selection/trail/search/run/step state; remount by scope id.
- Disjoint from views/invoke; imports only Phase 3 types/primitives.

**Verify:**
- [ ] `node ui/scripts/check-ui.mjs --source`
- [ ] Reviewer PASS on the changed files
- [ ] Orchestrator browser audit after integration: scope switch, entry/module/search,
      breadcrumb/back, no stale selection

**Blocked by:** Phase 3 shell/types.

### Phase 5: Story, 1-Hop, Split and Raw

**Build:**
- `ui/src/views/{StoryView,MapView,SplitView,RawView,HeaderCard,StepList,Panels}.tsx`.
- Real `FnRecord` data: caller/inputs/steps/returns/errors; six-step display with expansion;
  full source; complete raw JSON; copy actions.
- 1-Hop caller/current/callee jumps; outside-scope handling; empty states.
- No curated overrides or invented step ids.

**Verify:**
- [ ] `node ui/scripts/check-ui.mjs --source`
- [ ] Reviewer PASS
- [ ] Orchestrator browser audit after integration: all four views, step expansion,
      caller/callee jumps, raw copy

**Blocked by:** Phase 3 shell/types; Phase 4 selection/trail contract.

### Phase 6: Invoke drawer

**Build:**
- `ui/src/invoke/{InvokeDrawer,ArgsEditor,TraceOutput,useInvoke}.tsx|ts`.
- Per-scope invoke route; real `InvokeResponse`; trace join by step id; measured duration.
- JSON validation/focus recovery; reset; run token/AbortController; late-response guard.
- Simulate/live capability from scope descriptor; honest labels; no fake delay.
- Error/fallback rendering.

**Verify:**
- [ ] `node ui/scripts/check-ui.mjs --source`
- [ ] Reviewer PASS
- [ ] Orchestrator browser audit after integration: valid run, invalid JSON, `ok:false`, HTTP
      error, scope switch during run
- [ ] `node scripts/check-ui-contract.mjs` -> served fields/scope/invoke checks green

**Blocked by:** Phase 3 shell/types; Phase 4 selection; Phase 5 step ids.

### Phase 7: Accessibility, responsive and public polish

**Build:**
- Focus trap/restore for drawer/menu; skip link; `aria-live` toasts; `aria-current`;
  `aria-pressed`/`aria-expanded`; visible focus; reduced motion.
- Sidebar/drawer overlays below 1180px; backdrop; no page overflow; 44px targets; 200% zoom.
- Remove fake actions; add copy-path/refresh behavior; real empty/error copy; offline assets.
- Optional hash deep links if the core is green; otherwise record the deferral.

**Verify:**
- [ ] Keyboard-only path: search → select → views 1–4 → drawer → Run → Escape
- [ ] Viewports 375×667, 768×1024, 1440×900: no horizontal scroll, overlays and focus return
- [ ] Reviewer PASS
- [ ] Orchestrator runs the build and offline check after integration: no external requests, no
      CDN strings in `ui/dist`

**Blocked by:** Phases 3–6.

### Phase 8: Acceptance harness, post-impl sim, drift and full gate

**Build:**
- `docs/features/workspace-ui/simulate.sh` (or `.html`) starting the real two-scope fixture;
  API assertions and the browser checklist.
- `.reports/ui-workspace-audit.md` with recorded PASS/FAIL/PARTIAL per scenario. Drive the real
  browser with the `browse` MCP (real Chrome) or the in-app `browser` tool; record the tab/URL,
  assertions and relative screenshot names under `.reports/ui-workspace-audit/`.
- `docs/features/workspace-ui/VERIFY.md` with exact markers.
- Drift check sub-agent; resolve or log gaps; reconcile simulations.
- Update `docs/STATUS.md`, `README.md`, `CONTEXT.md` if terms emerged.

**Verify:**
- [ ] `bash ui/build.sh`
- [ ] `node ui/scripts/check-ui.mjs`
- [ ] `node scripts/check-ui-contract.mjs`
- [ ] `cargo fmt --all -- --check`
- [ ] `cargo test --workspace`
- [ ] `bash scripts/test-all.sh` -> `ALL_TESTS_OK`
- [ ] `bash scripts/smoke-server.sh` -> `SERVER_SMOKE_OK`
- [ ] `bash scripts/check-culture.sh --self-test` then `CULTURE_OK`
- [ ] Recorded browser audit covers every PRD scenario
- [ ] Drift report settled; PR-ready evidence

**Blocked by:** Phases 0–7.

## Phase Dependencies

```
0 -> 1 -> 2
0 -> 3 -> 4 -> 5 -> 6 -> 7 -> 8
1 ---------^    ^
2 --------------^ (CLI scope fixture for acceptance)
```

Phases 1 and 2 can overlap only after Phase 1 freezes the public type shape. Phases 4, 5 and 6
can run in parallel after Phase 3, with disjoint directories. Phase 7 waits for all three. Phase 8
is serial integration.

## Test Strategy

- Rust: unit/integration tests beside the server/CLI modules; scope isolation and security cases
  are mandatory.
- UI pure helpers: bundle with the existing esbuild into a temp `.mjs` and run with `node:test`.
- Asset/contract: `ui/scripts/check-ui.mjs` and `scripts/check-ui-contract.mjs`.
- Rendered behavior: recorded real-browser audit; every PRD scenario gets PASS/FAIL/PARTIAL, with
  screenshots or DOM assertions.
- No new test framework in this pack unless the audit proves insufficient; that would be a new
  pack/dependency decision.
- **Build ownership:** workers never run `bash ui/build.sh` or write `ui/dist`. They run the
  source check and their pure-helper tests. The orchestrator builds after each integration and
  owns the embedded assets.

## Dependency Analysis (opensrc)

**Before Phase 3:** `@fontsource/ibm-plex-sans`, `@fontsource/ibm-plex-mono`,
`@fontsource/ibm-plex-serif`.

- **Name + version:** `@fontsource/ibm-plex-{sans,mono,serif}@5.3.0`.
- **License:** OFL-1.1.
- **Maintenance:** active; npm registry `time.modified` is 2026-07-19 for all three.
- **Why:** self-hosted IBM Plex woff2 files keep the validated typography and make the app
  offline/self-contained. The CDN version is rejected (external request, privacy, flake).
- **Alternatives considered:** system sans/mono stack (loses the approved identity), Google Fonts
  CDN (rejected for offline/privacy), copying Windows fonts (not portable/licensed).
- **Call pattern:** import the family CSS from `ui/src/input.css`/`ui/src/main.tsx`; esbuild and
  the Tailwind build bundle the woff2 assets into the single embedded asset set.
- **opensrc note:** the `opensrc` CLI is not installed in this environment; npm registry metadata
  was checked instead. The packages are small OFL assets with no runtime code. If the source is
  needed later, run `opensrc path @fontsource/ibm-plex-sans --cwd ui` after installing the CLI.

No other new runtime dependency is planned. If a test framework is added, it needs its own
opensrc entry and IMPL update.

## Rollout

- Feature branch `feature/workspace-ui`; the orchestrator commits the integrated tree. Workers
  may commit locally in their own worktrees only under the documented fast-mode exception; they
  never merge, push or touch the integration branch.
- Single-scope users keep the existing routes and behavior; workspace users opt in with config.
- Old UI fallback: a new UI against an old server gets 404 from `/api/scopes` and falls back to
  the default `/api/fn-graph.json`; an old UI against the new server uses the default wrappers.
- No `main` merge or release without the human PR gate.

## Risk Notes

- The additive scope API is the largest contract risk; freeze its shape in Phase 1 and review it.
- Per-scope caller semantics change entry-point counts; test with a shared function name.
- Full source/steps can be large; optimize rendering before adding an endpoint.
- Node invoke is RCE; security checks are must-ship, not polish.
- The UI is a near-total rewrite; keep the object-arg repair and single asset bundle to avoid
  breaking TS/JS invocation.

## Invoke drawer compact preview and run replay (2026-12-07)

- `ui/src/lib/jsonPreview.ts` owns the escaped syntax highlighter, shape summary and safe parse
  used by every preview.
- `ui/src/invoke/JsonBlock.tsx` replaces the permanent textarea: highlighted read-only preview by
  default, one `Edit`/`Preview` toggle, copy, max height, and error focus/caret.
- `InvokeDrawer` now uses `JsonBlock` for Arguments and Constructor. The receiver is one collapsed
  row with a shape summary; the long mode note is a tooltip plus a one-line containment note.
- The drawer is expandable from the header: 320px normal, 560px desktop, `min(680px, 100vw - 1rem)`
  in the overlay breakpoint; `ws-drawer-inner` follows at `width: 100%`.
- `ui/src/lib/invocation.ts` and `ui/src/state/useInvocationVisual.ts` replay the returned trace:
  running hold 380ms, 140–300ms per step, 1.1s budget. `stdout`/`exception` are trace details, not
  replay steps; a failed trace maps to the last manifest step when needed.
- `HeaderCard` gets the run ring and status pill; `StepList` marks pending/active/done/failed and
  scrolls the active step into view; `MapView` rings the centre and pulses the active callee;
  `SplitView`/`RawView` show the same status. Reduced motion turns off the pulse.
- No server, route or response-schema change. UI helpers gained tests; `UI_CHECK_OK` covers 65
  source files.

## Desktop presentation and brand (2026-12-08)

- The desktop window is frameless (`decorations(false)`); macOS uses `TitleBarStyle::Overlay` with
  a hidden title so the traffic lights sit inside the app header. `TopBar` is the drag region
  (`data-tauri-drag-region="deep"`) and `WindowControls` calls the Tauri window API; both hide when
  the UI is not inside the desktop shell.
- The webview loads `http://127.0.0.1:<ephemeral>`, so the window commands need the capability
  `remote.urls` entry for `http://127.0.0.1:*` plus minimize/toggle-maximize/close/start-dragging.
- `.ws-canvas` is an inline-size container. Story becomes a main column plus a
  `minmax(320px, 400px)` context rail at `>=1120px`; closing either sidebar gives the canvas the
  reclaimed width. Split, Map and Raw use `.ws-canvas-frame` (full width, bounded gutters) instead
  of fixed `max-w-*` columns.
- The brand mark is the supplied glossy golden target-eye artwork on a dark rounded tile,
  stored as `apps/desktop/src-tauri/icon-source.png`; `ui/src/components/BrandMark.tsx` renders
  an embedded 128px PNG generated from it, and `ui/index.html` carries a matching 64px favicon
  (`ui/src/components/brandMarkAsset.ts` holds the header data URL).
- The logo stands alone as the explorer control: a 36px button holds only the 28px mark, and the
  redundant `fnscope` wordmark was removed on 2027-01-01 so File/Edit/View/Help follow directly.
  Hovering swaps the mark for the `PanelLeft` toggle icon and opens the sidebar after 180ms on
  windows `>=980px`; clicking toggles it, and leaving restores the mark. Narrow windows stay
  click-only so a stray hover never flashes the modal backdrop. The separate `PanelLeft` button
  was removed.

> 2026-12-08: the 180ms hover-open was removed; the explorer is click-only and resizable, and a
> terminal, folder scan and viewport-fit Node view were added. Those changes are specified in
> `docs/features/desktop-ide/`.

## Status bar activity and footer cleanup (2026-12-08)

- The provenance footer is the single canonical place for the scope root, counts, generated time
  and invoke mode. The explorer's own bottom footer repeated the root and carried a development
  note (`local manifest only / no sample graph`), so it was removed.
- **2026-12-30 — IDE file management (D-122).** Added
  `crates/fnscope-server/src/routes/file_mutation_routes.rs` (`create_scope_file`,
  `rename_scope_file`, `delete_scope_file`) with containment/SAVE_LOCK/rescan and
  `tests/part25.rs`; `ui/src/files/{fileManagement.ts,fileApi.ts,useFileWorkspace.ts}`,
  `explorer/{FileActionDialog.tsx,Explorer.tsx,ModuleTree.tsx}`, file editor surfaces and
  `state/panelSync.ts`/`useWorkspaceSync.ts` add New file / Rename / Delete in docked and
  detached editors. Verification: `npm --prefix ui test` → 261 pass, 0 fail;
  `npm --prefix ui run check` → `UI_CHECK_OK`; `MODULARITY_OK`; `cargo fmt --all -- --check`;
  `cargo test -p fnscope-server file_route -- --test-threads=1` → 6 passed.
- **2026-12-30 — repository keyword search modal (D-120).**
  `crates/fnscope-server/src/routes/repo_search.rs` adds `GET /api/scopes/{id}/search`
  (`search_scope_files_sync`, bounded case-insensitive line matches) with a Rust unit test;
  `ui/src/files/repoSearchApi.ts` normalizes matches, `ui/src/files/RepoSearchModal.tsx` is
  the focus-trapped modal with debounce/grouping/keyboard navigation, and `Explorer.tsx` adds
  the `Search in repository…` trigger, `fnscope:open-repo-search` listener and modal wiring.
  `AppMenuBar`/`shortcuts.ts` add Edit > Search in repository and `Mod+Shift+F`.
  Verification: `npm --prefix ui test` → 261 pass, 0 fail; `npm --prefix ui run check` →
  `UI_CHECK_OK (308 source files)`; `bash ui/build.sh`; `MODULARITY_OK` (788 files, 59 debt
  entries); Rust `cargo fmt` + `repo_search` test recorded in VERIFY.
- **2026-12-30 — desktop menu bar and shortcuts (D-118).** `AppMenuBar` adds File/Edit/View/Help
  menus, desktop context-menu suppression and F5/Mod+R blocking, and global shortcuts for
  explorer/new project/open folder/assistant/help. `ShortcutHelpDialog` + `SHORTCUT_CATALOG` +
  `shortcutLabel`/`shortcutTitle` provide the filterable help surface and tooltip hints;
  `state/editorMenu.ts` bridges File/Edit save/quote commands to `FileEditor`; `--ws-titlebar-h`/
  `--ws-menubar-h`/`--ws-header-h: 70px` add the menu row and hide it in panel windows.
  Verification: `npm --prefix ui test` → 260 pass, 0 fail; `npm --prefix ui run check` →
  `UI_CHECK_OK (306 source files)`; `bash ui/build.sh`; `CULTURE_OK`; `MODULARITY_OK`.
- **2026-12-30 — desktop-style title bar (D-117).** TopBar now groups brand/scope, breadcrumb and
  right-side actions; ViewSwitcher, flat New project/Workspace toolbar buttons, a bordered
  folder/terminal/assistant/theme icon cluster and native window controls replace the previous
  ragged bordered buttons; the titlebar uses a subtle surface-to-bg gradient, hairline and inset
  highlight. The API workbench trigger moved to the far-right status bar (`ApiWorkspaceControl`,
  `Waypoints` icon + `API workspace` text).
- `ActivityState` is passed to the status bar for live work: a folder scan (`Scanning folder ·
  <name>`) or a terminal command (`Running command · <command>`). It renders a spinner, detail and
  elapsed seconds with `role="status"`; the idle shield returns when nothing is active.
- Scanning starts the activity after the native picker returns and clears it in `finally`, so a
  slow scan has a visible, honest indicator without a fake progress percentage.

## Scope search, function picker and toast wrapping (2026-12-08)

- Toast messages use `overflow-wrap: anywhere`, so long scan paths wrap inside the card instead of
  spilling across the screen.
- The scope popover is a fixed-header/footer flex column capped at `min(75vh, 560px)`. The header
  holds a filter input; the scope cards live in a scrolling body. Filtering matches label, id,
  note, root and language names.
- The current breadcrumb is a function picker. It opens a folder/scope tab set with a filter and
  lists other functions, showing name, class and file; selecting one calls the normal function
  selection path (resetting the trail). Older crumbs still navigate the trail.

### 2026-12-30 — file mutation hold guard (verification fix)

- Browser verification of the open-file delete flow showed the server rescan SSE arrived
  before the DELETE response, so `FileEditor.checkExternal` fetched the already-removed path
  and logged a 404. New `ui/src/files/fileMutationGuard.ts` tracks in-flight rename/delete
  paths (`holdFilePaths`/`isFilePathHeld`); `useFileWorkspace` releases them in `finally`, and
  `FileEditor.checkExternal` skips held paths. `FileEditor` stays at its 450-line cap via the
  single-line guard. Added a unit/source test and browser retest (no 404, clean console).

### 2026-12-30 — inline explorer creation, folders, context menu and critic fixes

- Removed `FileActionDialog`; new `explorer/FileInlineInput.tsx` renders the naming input in the
  sidebar for file/folder/rename, `ExplorerContextMenu.tsx` provides the right-click menu,
  `ExplorerDeleteDialog.tsx` keeps delete confirmation, and `ExplorerSearchButton.tsx` keeps the
  repo-search trigger. `Explorer.tsx` accepts `directories`/`onCreateFolder` and wires inline
  submit (create file with empty content, folder, rename) plus copy/expand/collapse actions.
- `file_mutation_routes.rs` adds `create_scope_folder`; `file_scan.rs` adds
  `list_scope_directories_sync` and `file_routes.rs` returns `directories`; `useFileWorkspace`
  stores directories and exposes `createFolder`; `fileApi.ts` adds `createScopeFolder`.
  `grouping.ts` renders empty folders as groups; `ModuleTree.tsx` handles folder rows and
  expand/collapse-all actions.
- `files/languageSuggestion.ts` detects TypeScript/Python/JavaScript/Rust content in
  extensionless files; `components/FileEditorLanguageHint.tsx` offers the rename in the editor.
  `files/saveAs.ts` implements Save As (`Ctrl/Cmd+Shift+S`, File menu, editor bridge).
- Code-review critic fixes: Live Operator HUD is gated out of detached panel windows
  (`!PANEL_WINDOW`), remote quote delivery no longer reveals the HUD, API workbench overlay
  sits above the HUD (`z-[130]`), AssistantHeader omits the detach button in panel windows
  instead of relying on `hidden`, shortcut help/terminal help drop the removed suggestion
  popup copy, LoadTab hides horizontal scroll, quote comment input widened to 250px, delete
  confirmations use danger styling, and the Live Operator width handle supports keyboard
  arrows + ignores non-drag clicks.

### 2026-12-30 — remove duplicate explorer create buttons

- Removed the `New file` / `New folder` header buttons from `Explorer.tsx` so the inline
  creation flow is reached from the right-click context menu, File menu, or `Ctrl+N`/`Alt+N`
  shortcuts only; updated source assertions and docs.
- Module tree rewritten over `fileTree.ts` (`buildExplorerFileTree`, `collectTreeFolderPaths`,
  `ancestorFolderPaths`, `resolveInlineFolder`, `treeFunctionCount`): real recursive folder/file
  nodes with indentation, folders-first sorting, no flat `frontend/e2e` groups or synthetic
  `(root)`. New `explorerTreeState.ts` caches expanded folders/files and scroll offset per scope;
  `ModuleTree` restores it on mount, only auto-expands when `selectedId` changes, and
  `FunctionList` scrolls only on false→true selection; `Explorer` restores/saves the scroll
  container. Test count 267.
- Function layer follow-up: `explorerTreeState` gains an `initialized` flag; on first mount
  `ModuleTree` expands all function-bearing files plus the selected function's ancestor folders,
  and `FunctionRow` renders the full `signature(fn)` in indent/module-tree mode. Inline input
  uses plain `border-line` with no accent glow/ring.
- Inline input now renders inside the target folder node via `ModuleTree` `inlineFolder` /
  `inlineInput` (nearest-folder fallback) with `FileInlineInput embedded`.
  Removed `ExplorerSearchButton`; the single Explorer search renders `ExplorerSearchResults`
  (function matches + debounced `/search` content matches under Files). `FileWorkspacePanel`
  passes `showModeSwitch={false}` so detached file-editor explorers show only the file tree.

### 2026-12-30 — single floating/native panel window chrome (D-128)

- New `components/panelWindowChrome.tsx` (`FloatingPanelFrameProvider` / `useFloatingPanelFrame`);
  `DetachablePanel` owns one header (pop out, minimize/dock, maximize/restore with saved bounds,
  close) and wraps children in the floating context. Child headers hide duplicate window
  controls only while keeping toolbars.
- `panelWindowTitle` in `state/panelRecovery.ts` names panel windows; `platform/desktop.ts`
  creates native panel windows through Tauri's `plugin:webview|create_webview_window` async
  path (default decorations provide native minimize/maximize/close), avoiding the blank
  window produced by the custom `create_panel_window` IPC command while keeping it registered
  for compatibility. App panel windows omit `TopBar`, sidebar, canvas and provenance
  authoritatively; detached API workspace hides duplicate brand/close chrome.

### 2027-01-01 — decluttered header and target-eye brand mark (D-149)

- Removed the `fnscope` wordmark span (`.ws-brand-text`) from `TopBar.tsx`; the header brand
  group is now the 28px brand button, File/Edit/View/Help menus, divider and project selector,
  followed by the existing back arrow and call-path breadcrumb. `ui/src/input.css` drops the
  obsolete narrow-width `.ws-brand-text` rule.
- Replaced the old function-graph/magnifier mark with the user-supplied glossy golden target-eye
  logo (crosshair ring, `< >` code eye with center dot, magnifier handle). The supplied PNG is
  cropped to its artwork bounds, composited over the dark rounded tile and saved as the single
  master `apps/desktop/src-tauri/icon-source.png` (1024×1024); the stale
  `icon-source.svg` was removed.
- `ui/src/components/BrandMark.tsx` renders a 128px PNG data URL generated from the master
  (`brandMarkAsset.ts`); `ui/index.html` uses the matching 64px PNG as its favicon. Replaced
  `apps/desktop/src-tauri/icons/{32x32.png,128x128.png,128x128@2x.png,icon.ico,icon.icns}`
  and added `icons/icon.png` (512×512) to the Tauri bundle config, all generated from the same
  master (ICO: 16/24/32/48/64/128/256; ICNS: 16–1024).

### 2027-01-01 — resizable detached explorer (D-142)

- New shared `components/resizableWidth.ts`, `components/useResizableWidth.ts` and
  `components/ResizableSeparator.tsx`: viewport-bounded width clamp, pointer-capture drag with
  ArrowLeft/ArrowRight 24px steps, double-click reset and guarded localStorage persistence.
- `files/FileWorkspacePanel.tsx` renders `data-file-workspace-resizer` between the Explorer aside
  and editor: 200–520px bounds, 250px default/reset, 200px viewport reserve,
  `maxWidth: calc(100% - 200px)`, persisted in `fnscope.fileWorkspaceExplorerWidth`.
- `input.css` widens `.ws-sidebar-resizer`, `.ws-assistant-resizer` and `.ws-drawer-resizer` to
  an 8px hit area with a resting hairline and accent hover/focus/active state, keeping every
  existing class, selector and `:active + .ws-drawer` rule unchanged.
- Source/unit assertions added in `ui/scripts/test-lib.mjs`; orchestrator verifies UI tests,
  build, modularity/culture and surface gates.

### 2027-01-01 — explorer function-count badges hide zero counts (D-143)

- `ui/src/explorer/fileTree.ts` adds pure `functionCountBadgeLabel(count)` returning the
  formatted count only for positive values (`null` for zero/negative); `treeFunctionCount` is
  unchanged.
- `ui/src/explorer/ModuleTree.tsx` uses the helper for folder descendant totals and per-file
  function counts, renders a badge only when the count is positive, and gives positive badges a
  `1 function` / `N functions` title plus `data-folder-function-count` /
  `data-file-function-count` attributes.
- `ui/scripts/test-lib.mjs` pins the helper semantics and asserts via render and source checks
  that zero-function folders/files show no count chip. Full gates are left to the orchestrator.

# VERIFY — workspace UI

**Status:** implementation verified, awaiting the human PR/merge gate.
**Date:** 2026-11-27
**Branch:** `feature/workspace-ui` (local; `main` untouched)

## Gate evidence

Run in WSL Debian from the feature worktree.

| Gate | Command | Result |
| --- | --- | --- |
| Format | `cargo fmt --all -- --check` | clean |
| Rust | `cargo test --workspace` | green (includes `cargo test -p fnscope-server` = 26) |
| UI build | `bash ui/build.sh` | `dist/app.js` ~251 kB, `dist/app.css` ~37 kB, `dist/theme.js` |
| UI source/dist | `node ui/scripts/check-ui.mjs` | `UI_CHECK_OK (53 source files)` |
| UI self-test | `node ui/scripts/check-ui.mjs --self-test` | `UI_CHECK_SELFTEST_OK` |
| UI helpers | `npm --prefix ui test` | `# pass 5`, `# fail 0` — format, entry ranking, search ranking, trail |
| Release + smoke | `bash scripts/test-all.sh` | `MANIFEST_OK: 9 functions, 8 call edges`, `UI_CONTRACT_OK (9 functions)`, `SERVER_SMOKE_OK`, `ALL_TESTS_OK` |
| Culture | `bash scripts/check-culture.sh` | `CULTURE_OK` |
| Culture self-test | `bash scripts/check-culture.sh --self-test` | `CULTURE_SELFTEST_OK` |
| Workspace simulation | `bash docs/features/workspace-ui/simulate.sh` | `WORKSPACE_SIM_OK`, `UI_CONTRACT_OK (2 functions)` |

## Recorded browser audit

`.reports/ui-workspace-audit.md`, screenshots under `.reports/ui-workspace-audit/`.
Scenarios 1–12 PASS or PASS with a recorded server-level check; Scenario 13
(deep links) is explicitly deferred by the PRD's own escape clause. No fake
delay, random duration or sample data is used: the invoke evidence includes a
real server duration and a `simulated: true` payload from the simulate scope.

**Post-audit typography polish (2026-11-27).** The type scale was raised once
(8–12 px labels to 10–14 px; headings to 18–22 px) after real-product feedback
that the UI required browser zoom at 100%. The 375 px header hides the wordmark,
the search placeholder is shortened, and long caller names truncate. Re-measured
at 375/768/1016/1440 with no horizontal overflow; screenshots were recaptured.

## Review and drift

- Independent reviews: J4 CLI PASS; J5 explorer PASS; J6 views PASS after one
  cosmetic fix (`f168c97`); J7 invoke PASS.
- Final integration review of `47f22ca` + `d3cf48a` returned **PASS** with
  `UI_CHECK_OK (52 source files, source only)`. Its one non-blocking finding
  (Escape in the mobile view menu could also close a docked drawer) is fixed in
  `8eb6a11`.
- Drift D-7 (Preview → Story) and D-9…D-12 (mobile view control, CSP inline
  script, literal `\u00b7`, fixture call edge) are Resolved in `docs/drift.md`.
- The culture gate caught a test-only absolute path in the CLI before commit;
  it is waived with a named test-input comment.

## Deferred / known limits

- Deep links (`#/scope/<id>/fn/<fnId>/<view>`) — deferred by PRD Scenario 13.
- Live Node invoke on the workspace fixture — both scopes are `simulate`; the
  server's Node tests and the earlier single-scope audit cover execution.
- A real zero-function scope was not produced by a fixture; the shared empty
  state is source-reviewed but not screenshotted.
- Bundled IBM Plex fonts are still pending; the product falls back to system
  fonts and loads no CDN asset.
- Cross-scope call resolution and multi-hop graphs are non-goals.

## Public surface

No `FnGraph`/`FnRecord`/`InvokeRequest`/`InvokeResponse` field was renamed or
removed. The workspace routes are additive; the legacy routes keep serving the
default scope. The no-workspace CLI path keeps the single-scope behaviour.

## Invoke drawer and run replay (2026-12-07)

- `npm --prefix ui test` -> 10 passed, including the JSON summary/highlighter and run-step state
  helpers.
- `node ui/scripts/check-ui.mjs` -> `UI_CHECK_OK (65 source files)`.
- Browser on the installed Python fixture: `shout` replayed 5/5 steps with the header ring and
  status; `scale` with `NeedsFactor` / `{"factor":3}` returned `12`; the drawer expanded to 560px;
  no console errors.
- No Rust or API change; the full Rust suite remains 337 passed.

## Decluttered header and target-eye brand mark (2027-01-01, D-149)

- Header render test: the brand group renders the 28px `BrandMark` (`data-brand-mark="target-eye"`)
  immediately followed by the File/Edit/View/Help menubar, then the project selector and back
  arrow/breadcrumb; no `.ws-brand-text` or visible `fnscope` wordmark remains in `TopBar.tsx`,
  `input.css` or rendered HTML.
- Asset parity test: the supplied artwork is the 1024×1024 master `icon-source.png` (the stale
  `icon-source.svg` is gone); header asset decodes to 128×128 PNG, favicon to 64×64 PNG; Tauri
  icons are 32/128/256/512 PNGs, a 7-entry ICO (16–256 incl. 256), a 7-chunk ICNS (16–1024), and
  `tauri.conf.json` lists `icons/icon.png` plus the existing four assets. Visually checked at
  16, 24, 28, 32, 128 and 512px over both paper and graphite backgrounds: the dark tile keeps
  the white code eye and gold ring legible and distinct from OpenCode's solid block icon.
- Gates: `npm --prefix ui test` → 300 pass, 0 fail; `npm --prefix ui run check` →
  `UI_CHECK_OK (375 source files)`; `bash ui/build.sh` → `dist/app.js` 2,758,883 bytes,
  `dist/app.css` 99,384 bytes, `dist/index.html` 10,913 bytes; `bash scripts/check-modularity.sh`
  → `MODULARITY_OK: scanned 936 files, 57 debt entries`. Surface rebuild/install remains in the
  stack's final surface gate.

## Limits mitigation (2026-12-07, 0.10.0)

- `FnRecord.className` is optional and additive; a discovered method prefills the
  receiver class without a manual rename. Older manifests without the field still load.
- The drawer saves `{text, receiverOpen, receiverClass, receiverText}` under
  `fnscope-invoke-draft:<scope>:<function>`. Switching functions never mixes drafts;
  Reset clears the current draft and restores the manifest template.
- `useInvoke` posts to `.../invoke/stream` and renders the real NDJSON stage
  (`loading`, `preparing`, `running`) while the request is in flight; a server
  without the stream route falls back to the JSON route before the run starts.
- `npm --prefix ui test` in WSL -> 10 passed. `npm --prefix ui run build` ->
  `dist/app.js` 473,871 bytes and `UI_CHECK_OK`.
- Server evidence: `workspace::tests::invoke_stream_emits_stages_then_the_response`
  and the full `fnscope-server` suite -> 102 passed.

## Single header, fluid canvas and standalone logo (2026-12-08)

- The desktop window is frameless and the workspace header is the title bar
  (`data-tauri-drag-region="deep"`), so there is one header row; minimize/maximize/close sit at
  its right. macOS uses `TitleBarStyle::Overlay` with a hidden title.
- The canvas no longer has fixed caps: `.ws-canvas-frame` is fluid, and Story switches at
  `>=1120px` to a main column plus a `minmax(320px, 400px)` rail. At 1900px the browser measured a
  1900px canvas and `1432px + 400px` columns; closing the explorer gives the content the reclaimed
  width.
- Brand mark: the supplied glossy golden target-eye artwork (crosshair ring, `< >` code eye and
  magnifier handle) on a dark rounded tile, stored as
  `apps/desktop/src-tauri/icon-source.png`; the header (`BrandMark.tsx` + `brandMarkAsset.ts`,
  128px PNG), favicon (`ui/index.html`, 64px PNG) and all Tauri icons are generated from it.
  This supersedes the earlier function-graph/magnifier vector redraw.
- Explorer control: the logo is a standalone 36x36 button and the `fnscope` wordmark is a sibling
  outside it. Hovering swaps the mark for the `PanelLeft` icon and opens the sidebar after 180ms
  on windows `>=980px`; moving the pointer away restores the mark; clicking toggles the sidebar.
  Narrow windows stay click-only.
- Installed NSIS build evidence: button 36x36 at (10,5), wordmark at x=54 with
  `wordmarkInsideButton: false`; real-cursor hover -> `mark: none`, `panel: block`,
  `hovered: true`; pointer away -> `mark: block`, `panel: none`; click closed the sidebar and
  hover reopened it; the maximize/restore header buttons changed `is_maximized`
  false -> true -> false and the window 1280x860 -> 1920x1032 -> 1280x860.
- Gates: UI 16 passed; `UI_CHECK_OK (72 source files)`; `CULTURE_OK`.

## Status bar activity and footer cleanup (2026-12-08)

- The explorer footer duplication was removed; the provenance footer is now the only place that
  shows the root, counts and invoke mode.
- Live activity uses the same footer: `Scanning folder · <name>` during a picker scan and
  `Running command · <command>` while a terminal command runs, each with a spinner and elapsed
  seconds (`role="status"`). The idle state is the green-shield `Local only` label.
- Browser smoke: the explorer no longer renders the duplicate root/`no sample graph` footer; the
  status bar still shows `root: …`, counts and invoke mode. Desktop runtime evidence follows the
  final installer check.

## Desktop status-bar evidence (2026-12-08)

- Installed the final Windows bundle from Desktop run `48034956894`.
- Idle: `Local only · root · counts · generated · invoke`; the explorer footer duplication is gone.
- Terminal: `Start-Sleep -Seconds 4` showed `Running command / Start-Sleep -Seconds 4 / 0s` in the
  status bar with `role="status"`, then returned to Local only.
- Scan: the native picker selected `setup`; the status bar showed `Scanning folder / setup / 0s`
  then `2s`, and after completion became `Local only` with the new root `setup` and 184 functions.
  The test scope was removed afterward and the original project restored.
- Maximize/restore: canvas stayed 788 px; the dock went from 120 px to the full 46..834 workspace
  band and back. Input stayed below the output.

## Scope search, function picker and toast wrapping (2026-12-08)

- Toast: the message paragraph now uses `overflow-wrap: anywhere`; long scanned paths stay inside
  the toast card.
- Scope menu: capped at `min(75vh, 560px)` with a fixed header/footer and a scrolling body; the
  filter input matches label/id/note/root/languages. Browser: `abp` filtered to no matches without
  opening a different scope.
- Function picker: the current `add()` crumb opened Folder 6 / Scope 6 tabs, listed the other five
  functions, filtered by name, and selecting `classify()` changed the crumb and canvas to
  `classify()`. No console errors.
- Toast visual verification on the installed `0.12.0` build: the long scanned-path message wrapped
  inside the 320 px toast (message 248 px wide, `overflow-wrap: anywhere`, scrollWidth ==
  clientWidth). The test scan was removed and the original scope restored.

## Addendum — unified selection and schema-aware views (D-27, 2026-12-09)

- Helper tests: 64/64 (`npm --prefix ui test`), 7 new selection tests (`selectionKey`,
  labels, `resolveSelection` for all four states, junk parsing, schema neighbourhood,
  draft targets).
- `node ui/scripts/check-ui.mjs`: `UI_CHECK_OK (109 source files)`.
- Browser (scope `usv`, 2 functions, 2 schemas, 1 draft):
  - Schema `Wallet` selected in Node, then Story → `STORY · SCHEMA` with fields,
    constraints, relations and "MUTATED BY POST /checkout"; Split → fields + "Referenced by
    POST /checkout MUTATES"; 1-Hop → inbound MUTATES / outbound split; Raw →
    `schema-sch_wallet.json`.
  - Raw `Full Project` → `project.json` with `blueprint`, `schemas` (2), `drafts` (1),
    `functions` (2).
  - InspectSwitcher → `createOrder()` → Story function mode unchanged.
  - InspectSwitcher → Scope overview → `STORY · SCOPE` with blueprint, counts and entry
    points.
  - Selection persisted across Story → Split → 1-Hop → Raw; zero console errors.
- Screenshots: `.reports/unified-selection/{story-scope,story-schema,raw-full-project}.png`.

## Addendum — drawer form controls and unified styling (D-28, 2026-12-09)

- KIND, relation kind and preset field/input types are real `<select>` controls: every option is
  listed when the control opens, and an off-list value is preserved as an option. Freeform types
  keep a Custom mode with the same aria-label. No `<datalist>`/`list=` remains in either drawer.
- Both drawers share one form class set: 36px inputs/selects with thin chevrons, 8px field
  cards, bordered field names, 26px constraint pills + dashed `+ Rule`, 36px relation rows,
  `resize-none` descriptions/errors, dashed empty sections in the draft editor, and a pinned
  36px footer (primary/danger/neutral).
- 2026-12-30 IDE file management: UI tests for file-management helpers/messages + source guards
  for Explorer dialogs/actions and detached sync; `npm --prefix ui test` → 261 pass, 0 fail;
  `npm --prefix ui run check` → `UI_CHECK_OK`; `bash ui/build.sh`; `MODULARITY_OK`;
  `cargo fmt --all -- --check`; `cargo test -p fnscope-server file_route -- --test-threads=1`
  → 6 passed (create/rename/delete/containment/rescan).
- 2026-12-30 repository search modal: `normalizeRepoSearchResult` test plus source guards for
  the `/search` route/API, focus-trapped modal, Explorer trigger/event/open-at-line, and Edit
  menu/shortcut entry. `npm --prefix ui test` → 261 pass, 0 fail; `npm --prefix ui run check` →
  `UI_CHECK_OK (308 source files)`; `bash ui/build.sh`; `MODULARITY_OK` (788 files, 59 debt
  entries); Rust `repo_search` test covers case-insensitive lines, truncation and empty query.
- 2026-12-30 desktop shell chrome: `SHORTCUT_CATALOG`/`shortcutLabel`/`shortcutTitle` tests,
  source guards for `AppMenuBar` (File/Edit/View/Help, F5/Mod+R and context-menu guards,
  editor-menu commands, shortcut labels), `ShortcutHelpDialog` (focus trap/filter/catalog),
  TopBar tooltip hints, `editorMenu` bridge, and title-bar/menu CSS variables/hide rules.
  `npm --prefix ui test` → 260 pass, 0 fail; `npm --prefix ui run check` →
  `UI_CHECK_OK (306 source files)`; `bash ui/build.sh`; `MODULARITY_OK` (785 files, 59 debt
  entries).
- UI helper tests 71/71; `UI_CHECK_OK (113 source files)`; graphite browser pass: KIND lists
  controller/service/function/handler, Custom type swaps to text and back, empty inputs/steps
  render dashed helpers, errors keep both placeholder lines without clipping, and the footer
  stays fixed while the body scrolls. Zero console errors.

## 2026-12-30 — post-browser file-mutation fix

- Browser lane reproduced a 404 `GET /file/content` after deleting an open file (rescan SSE
  raced the DELETE response). Added `fileMutationGuard` hold + `FileEditor` guard.
- Retest in a fresh tab: create `src/zz_probe3.ts`, open it, delete it via Explorer → only
  initial 200 content GET and DELETE in network log, file gone, editor closed, zero console
  errors. Gates: `npm --prefix ui test` → 266 pass, 0 fail; `npm --prefix ui run check` →
  `UI_CHECK_OK (313 source files)`; `bash ui/build.sh`; `MODULARITY_OK` (796 files, 59 entries).

## 2026-12-30 — inline explorer creation and critic fixes

- UI tests cover inline path joining/validation, folder collision rules, language suggestions,
  inline Explorer wiring, context menu items and folder route/API (`npm --prefix ui test` →
  266 pass, 0 fail); `npm --prefix ui run check` → `UI_CHECK_OK (319 source files)`;
  `bash ui/build.sh`; `bash scripts/check-modularity.sh` → `MODULARITY_OK (802 files, 59 debt
  entries)`; `bash scripts/check-culture.sh` → `CULTURE_OK`.
- Rust: `cargo fmt --all -- --check`; `cargo test -p fnscope-server part25 -- --test-threads=1`
  → 2 passed (folder create/conflict/escape/directories list in the file-route test).
- Browser retest after rebuild: inline New File input creates `sdk` (no extension) on Enter,
  New Folder creates `src/newfolder`, context menu lists New File/New Folder/Copy/Expand,
  no modal; script-like extension hint appears when content is typed.
- Follow-up: header `New file`/`New folder` buttons removed; source test asserts neither button
  is rendered and the context menu remains. `npm --prefix ui test` → 266 pass, 0 fail;
  `npm --prefix ui run check` → `UI_CHECK_OK (319 source files)`; `MODULARITY_OK`.
- Browser follow-up: right-click `src` → New File renders the inline input directly below the
  `src` folder row (inside its group, above the files); Explorer shows one search field with no
  separate repository-search button; typing `tokenize` returns `1 function · 11 file matches`
  (function row + clickable file/line rows); detached file-editor source test confirms
  `showModeSwitch={false}`. Fresh-tab console clean.
- Inline row shows only the `file-name`/`folder-name` placeholder (no header text/icon). Blur
  commits a non-empty changed name and cancels an empty/unchanged rename; invalid input keeps
  the field open and refocused. Source assertions cover `commitOnBlur` and label removal.
- Recursive tree tests: `buildExplorerFileTree` nests `frontend` once with `e2e`, `src`,
  `package.json` under it (root `empty`, `frontend`, `README.md`); folder/file expansion and
  scroll state round-trip per scope; `npm --prefix ui test` → 267 pass, 0 fail;
  `UI_CHECK_OK (321 source files)`; `MODULARITY_OK (804 files, 59 debt entries)`.
- Function layer follow-up: browser fresh tab showed `src` → `utils` → `errors.ts`/`strings.ts`
  expanded with signature rows (`constructor(code: string, details: Record<string, unknown>)`,
  `slugify(value: string): string`, `format(value: string): string`) immediately; inline input
  computed `borderColor: rgb(90, 82, 70)`, `boxShadow: none`, parent border `0px` (no glow).
  Screenshot `10-function-layer-tree.png`; gates 269 pass, `UI_CHECK_OK (322 source files)`,
  `MODULARITY_OK`, `CULTURE_OK`.
- Detached/floating chrome: source/unit tests cover `panelWindowTitle`, `create_panel_window`
  flags/title, single floating header (minimize/dock, maximize/restore, close, pop out),
  floating-context duplicate control suppression, and native panel windows omitting
  TopBar/sidebar/canvas/provenance; `npm --prefix ui test` → 269 pass, 0 fail;
  `UI_CHECK_OK (322 source files)`; `CULTURE_OK`; `MODULARITY_OK` (InvokeDrawer 574,
  SchemaInspector 828); `cargo check --target x86_64-pc-windows-gnu` in `apps/desktop/src-tauri`
  passed (Linux check blocked by missing javascriptcoregtk system package).
- Detached window blank fix: `platform/desktop.ts` uses
  `plugin:webview|create_webview_window` with resizable/focus and native decorations;
  source test asserts the plugin path is used and `create_panel_window` is not invoked.
  `npm --prefix ui test` → 269 pass, 0 fail; `UI_CHECK_OK (322 source files)`;
  `MODULARITY_OK`; `CULTURE_OK`. Tauri desktop package `0.30.3` installed and
  `check-surfaces.sh` → `SURFACES_OK`.

## 2027-01-01 — resizable detached explorer (D-142)

- Source/unit coverage added in `ui/scripts/test-lib.mjs`: `clampResizableWidth` min/max and
  viewport-reserve cases; `FileWorkspacePanel` uses `useResizableWidth` with
  `data-file-workspace-resizer`, 200–520px constants, 250px default and the `calc(100% - 200px)`
  guard; shared separator exposes `role="separator"`, vertical ARIA, `tabIndex={0}` and
  hover/focus accent classes; the shared hook wires `setPointerCapture`/`releasePointerCapture`,
  ArrowLeft/ArrowRight, double-click reset and guarded `localStorage`; main-window resizer classes
  and `:active + .ws-drawer` marker remain in `input.css`.
- Not yet run in this worktree: UI tests, `ui/build.sh`, `check-modularity.sh`,
  `check-culture.sh` and browser/desktop surface checks; orchestrator verifies them.

## 2027-01-01 — explorer function-count badges (D-143)

- `functionCountBadgeLabel` in `ui/src/explorer/fileTree.ts` returns `null` for `0` and negative
  inputs and formatted positive counts (`1`, `1,068`); `treeFunctionCount` behavior is unchanged.
- `ui/src/explorer/ModuleTree.tsx` renders folder descendant totals and per-file function counts
  only when positive, with `1 function` / `N functions` titles and
  `data-folder-function-count` / `data-file-function-count` attributes; zero-function folders
  (`.agents`, `goals`, `skills`) and files show no `0` chip.
- Focused UI tests added in `ui/scripts/test-lib.mjs` (helper values, rendered Explorer HTML and
  ModuleTree source guards). Verification gates were not run in this delegated worktree; the
  orchestrator runs them after integration.

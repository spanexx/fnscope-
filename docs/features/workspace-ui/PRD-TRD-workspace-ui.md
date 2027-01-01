# PRD-TRD: fnscope workspace UI

**Slug:** workspace-ui
**Status:** Approved (delegated)
**Date:** 2026-11-26

## Why This Exists

fnscope already scans code and exposes a function graph, but the current UI is a single dark
explorer that opens on a hardcoded fixture function, silently falls back to sample data, and
shows every function in one flat strip. A reviewer cannot tell which project they are looking at,
cannot isolate two scanned repositories, and cannot move from a caller to a callee without losing
the thread. The validated prototype fixes that with scopes, an entry-point/module explorer, a
story canvas, and a sandbox that follows the selected function.

This pack replaces the old explorer surface with the validated design while keeping the locked
Rust API and CLI compatible. The result should let someone understand a function's inputs,
callers, execution story and outputs without reading the source first, and without accidentally
mixing two codebases.

## Behavioral Spec

### Scenario 1: Single-scope compatibility

**Given** a user runs `fnscope open <dir>` with no workspace configuration
**When** the server starts
**Then** one implicit `default` scope is served, `/api/fn-graph.json` and `/api/invoke` behave as
before, and the UI shows that project without a scope switcher or fake demo data.

### Scenario 2: Workspace scopes

**Given** a `fnscope.workspace.json` names two or more scopes
**When** the user opens the workspace
**Then** `/api/scopes` lists each scope with id, label, relative root, counts, languages,
availability and invoke mode; the UI opens the configured default; a scope card switches the
whole explorer to that scope's own manifest and call edges.

### Scenario 3: Scope switch resets state

**Given** a function is selected with an open drawer and an expanded step list
**When** the user switches scope
**Then** selection becomes the new scope's default function, the trail resets, search clears,
the drawer run/args/error reset, step expansion resets, and any in-flight invoke cannot attach to
the new selection.

### Scenario 4: Entry points and show-all

**Given** a scope is loaded
**When** the explorer is in Entry points mode
**Then** functions with zero resolved internal callers are ranked by step count and name, the
first 24 are shown, and a control reveals the remaining candidates with a visible count. No
hardcoded function-name allowlist is used.

### Scenario 5: Module tree and search

**Given** a scope is loaded
**When** the user expands a group/file or types in search
**Then** the module tree groups by real paths, shows per-file function counts only when positive, auto-expands the selected
function, and search matches name/id/module/file path case-insensitively with results capped and
an explicit match count. Clearing restores the previous list.

### Scenario 6: Selection and breadcrumb

**Given** a function is selected
**When** the user follows a caller or callee, clicks a breadcrumb, or presses Back
**Then** the trail records the path, the current crumb is distinct, earlier crumbs truncate the
trail, Back is disabled at the root, and an in-scope callee opens the real function record.

### Scenario 7: Story view

**Given** a function record
**When** Story is active
**Then** the header shows module, language, purity, entry-point state, signature, description,
file:line, id, step count and caller count; sections show Triggered by, Inputs, Execution story
(real step ids, six visible, expandable), Returns and Declared errors; empty states are explicit.

### Scenario 8: 1-Hop, Split and Raw

**Given** a function record
**When** the user selects 1-Hop, Split or Raw
**Then** 1-Hop shows callers/current/callees with jumps; Split shows the real source beside the
story; Raw shows the complete `FnRecord` JSON and copies it. None of these views synthesize facts
that are absent from the manifest.

### Scenario 9: Invoke

**Given** a selected function and valid JSON arguments
**When** the user runs it
**Then** the UI posts to the selected scope's invoke route, shows the real `InvokeResponse`,
joins trace entries by step id, displays measured duration, and renders `ok:false`, HTTP errors,
invalid JSON and unknown-function errors as recoverable failures. No fake delay or random
duration is used. Live mode is available only when the server/scope is configured for Node and is
labelled honestly; otherwise the UI explains that the scope is simulate-only.

### Scenario 10: Theme, keyboard and responsive layout

**Given** the app is open
**When** the user toggles Paper/Graphite, uses Cmd/Ctrl+K, `/`, `1`–`4`, Escape, Alt+Left or
Cmd/Ctrl+Enter, or narrows the window
**Then** the theme persists; shortcuts do not fire while typing; the drawer becomes an overlay
with a working backdrop below 1180px; the view switcher remains reachable; the page has no
horizontal overflow; and focus returns after closing overlays.

### Scenario 11: Loading, empty and error states

**Given** the manifest is loading, missing, corrupt or empty
**When** the app boots or the user retries
**Then** the UI shows a named loading/error/empty state with the exact command or retry action,
never sample data presented as real. Scope-level errors do not break other scopes.

### Scenario 12: Local security boundaries

**Given** a request with an unknown scope id, traversal path, foreign Origin/Host, or an oversized
manifest
**When** it reaches the server
**Then** it is rejected without exposing another scope's source or executing a path outside the
scope root; Node invoke is opt-in, bounded and cleaned up.

### Scenario 13: Optional deep links

**Given** the core is green
**When** the user copies a link or refreshes
**Then** `#/scope/<id>/fn/<fnId>/<view>` restores the scope, function and view; browser Back
returns the previous state. If the core is not green, this is deferred and recorded.

## Simulation Contract

The pre-impl simulation is the validated prototype under `wireframe/fnscope-workspace/`; the
post-impl simulation must start the real server with a two-scope fixture and demonstrate:

```bash
# API-level isolation
curl /api/scopes                         # two scopes, correct default, no absolute roots
curl /api/scopes/alpha/fn-graph.json     # alpha-only functions/edges
curl /api/scopes/beta/fn-graph.json      # beta-only functions/edges
curl /api/scopes/alpha/invoke            # alpha fn works; beta fn is unknown
curl /api/fn-graph.json                  # default-scope compatibility route
curl /api/invoke                         # default-scope compatibility route

# UI acceptance (recorded browser audit)
# open the served URL, run the checklist in docs/features/workspace-ui/simulate.sh:
# scope switch, entry points, module tree, search, breadcrumb, Story/1-Hop/Split/Raw,
# invoke simulate/live/error, theme, shortcuts, responsive overlay, loading/error/empty.
```

The recorded audit must include screenshots or captured DOM assertions for every checklist item,
not a prose claim. Use the `browse` MCP (real Chrome) or the in-app `browser` tool; record the
tab/URL, assertions and relative screenshot names in `.reports/ui-workspace-audit.md` (images
under `.reports/ui-workspace-audit/`). The post-impl sim is not the prototype with a different
stylesheet.

## Technical Design

### Server

- New `workspace` module in `crates/fnscope-server`:
  `ScopeConfig { id, label, note, scan_root, display_root, manifest_path, default_function_id,
  invoke_mode }`, `WorkspaceConfig { scopes, default_scope, bind, invoke_mode }`,
  `ScopeDescriptor`, `ScopeList`.
- Additive routes: `GET /api/scopes`, `GET /api/scopes/{id}/fn-graph.json`,
  `POST /api/scopes/{id}/invoke`. Existing `/api/fn-graph.json` and `/api/invoke` remain as
  default-scope wrappers. Unknown scope is 404; a corrupt scope is `available:false` in the list
  and does not fail others.
- Per-scope cache keyed by manifest stamp; serve the locked `FnGraph` schema unchanged. Validate
  the graph before serving. The scope id is a whitelist key; it is never joined into a path.
  Canonicalize `scan_root` and Node module paths.
- Add a contract addendum to `docs/contract/rust-api.md` for the new routes/types. Do not rename
  or remove locked symbols. Record the server's comment-vs-code validation gap in
  `docs/drift.md` before touching it.
- Security: loopback default, no CORS, Host/Origin checks, CSP for embedded assets, request/
  manifest size and count limits, Node timeout and process-tree cleanup, concurrency cap, no
  source in logs.

### CLI and configuration

- `fnscope.workspace.json` with `version`, `defaultScope`, `scopes[]` (`id`, `label`, `note`,
  `path`, optional `include`/`exclude`/`invoke`/`defaultFunctionId`). Relative paths resolve
  against the config file; absolute paths are rejected or warned.
- `open` flags: `--workspace`, repeatable `--scope ID=PATH`, `--default-scope`; env
  `FNSCOPE_WORKSPACE`/`FNSCOPE_SCOPE` optional. No workspace config = exact single-scope
  behavior. Workspace mode writes `.fnscope/scopes/<id>/fn-graph.json`; enrichment cache stays
  shared.
- Watcher: one loop over scopes, rescan only changed roots, log and continue on one scope's
  failure. Do not change locked `ScanOptions` defaults or auto-discover repos.

### UI

- Replace the monolithic `FunctionExplorer` with:
  `ui/src/lib/{types,graph,format}.ts` (pure helpers), `ui/src/state/*` (scope/selection/trail/
  invoke), `ui/src/components/{AppShell,ScopeSwitcher,ThemeProvider,Toast,EmptyState,Badge,
  Button,IconButton,CodeBlock}.tsx`, `ui/src/explorer/*`, `ui/src/views/*`,
  `ui/src/invoke/*`, and `ui/src/api.ts`.
- `main.tsx` only fetches scope data and mounts the shell. Keep the existing TS/JS object-arg
  repair adapter unless the new invoke path proves it unnecessary.
- Theme: CSS variables for Paper/Graphite, bundled IBM Plex (OFL `@fontsource` packages, pending
  opensrc analysis), lucide-react, existing Tailwind build. No CDN. Default Paper; persist.
- State: scope switch remounts by scope id; function selection resets run/args/step expansion;
  in-flight runs use a token or AbortController.
- Views: Story, 1-Hop, Split, Raw; six initial steps; full source from `sourceCode`; no curated
  overrides. Deep links are optional after core green.
- Accessibility/responsive: landmarks, focus trap/restore, aria-live, aria-current, skip link,
  focus-visible, reduced motion, 270px sidebar/320px drawer, overlay below 1180px, 44px targets.

### Tests and evidence

- Rust: server scope isolation, default-scope compatibility, unknown/corrupt scope, cache
  invalidation, concurrent requests, path traversal, origin/host checks; CLI parsing/config/
  watcher tests.
- UI: `ui/scripts/check-ui.mjs` (assets, markers, no absolute/CDN paths, source/dist freshness,
  self-test), pure-helper tests via esbuild + `node:test`, `scripts/check-ui-contract.mjs`
  (manifest/scope/invoke fields, self-test), and a recorded real-browser audit.
- Gates: `bash ui/build.sh`, `npm --prefix ui test`, `node ui/scripts/check-ui.mjs`,
  `node scripts/check-ui-contract.mjs`, `cargo fmt --all -- --check`,
  `cargo test --workspace`, `bash scripts/test-all.sh`, `bash scripts/smoke-server.sh`,
  `bash scripts/check-culture.sh --self-test`, `bash scripts/check-culture.sh`.

## Non-Goals

- No vulnerability scanning in this pack; only stable identity and a future findings seam.
- No cloud, accounts, telemetry, remote sync or directory picker.
- No per-request invoke mode; mode is a server/scope capability.
- No new language adapters or parser changes.
- No manual server-side rescan endpoint in v1; the watcher and client refresh are the behavior.
- No Playwright/Vitest dependency in this pack unless the recorded browser audit proves
  insufficient.
- No change to `FnGraph`/`FnRecord`/`InvokeRequest`/`InvokeResponse`/`schemaVersion`.

## Out of Scope (Future)

- Security findings UI, SARIF export and analyzer plugin crate.
- Source/step lazy-load endpoints for very large manifests.
- Playwright/Vitest harness, visual regression and performance budgets.
- Cross-scope call resolution and multi-hop graphs.
- Additional execution runtimes beyond Node.

## Addendum — unified selection and schema-aware views (D-27, 2026-12-09)

The inspection views are no longer function-only. A single `CanvasSelection`
(`{kind:'fn'|'schema'|'draft'; id}` or `null`) travels across Node, Raw, Split,
One Hop and Story. Selecting a function, a Schema Block or a draft block clears
the other primary selections; canvas multi-select stays a Node-only concern.
A null selection is **scope mode**, not an error.

- **Raw**: function/schema/draft JSON, or the full project object
  (`blueprint + schemas + drafts + functions`) when nothing is selected. A
  `Selected | Full Project` toggle switches without changing the selection.
- **Split**: function → source + story (unchanged); schema → fields, constraints
  and relations beside the functions/drafts that reference it; draft → inputs,
  steps, errors and edges beside its schema targets; scope → a grouped list of
  schemas, drafts and functions with a live preview.
- **One Hop**: function → callers/callees (unchanged); schema → inbound and
  outbound relations plus mutating/reading drafts; scope → a centered picker.
- **Story**: function → execution narrative (unchanged); schema → data lifecycle
  (creates/reads/mutates/relations); scope → blueprint and entry-point overview.
- Every non-Node view carries an inline Function/Schema (and draft) switcher and
  a way back to scope mode. The Node switcher keeps its existing focus button.
- Function selection remains persisted in `UiState.selectedFnId`; schema/draft
  selection is in-memory so a restart does not strand the app on a deleted block.

D-27 records the gap this closes. The parsed READS/WRITES touchpoints from the
schema-scanning feature are rendered as badges in Split and One Hop when present;
before that feature they are simply absent.

## Desktop shell chrome, menus and shortcuts (2026-12-30)

- The workspace window uses a two-row desktop chrome: a 46px title bar plus a 24px application menu
  bar (`--ws-titlebar-h`, `--ws-menubar-h`, `--ws-header-h: 70px`), hidden in detached panel
  windows. The menu bar exposes `File` (New project, Open folder, Save active file), `Edit`
  (Search in project, Quote selection to assistant), `View` (five canvas views, Explorer,
  Terminal, Assistant) and `Help` (Keyboard shortcuts), with shortcut labels on rows.
- Global shortcuts are documented in `SHORTCUT_CATALOG` (`ui/src/state/shortcuts.ts`) and shown in
  the filterable `ShortcutHelpDialog` opened by Help or `Mod+/`: search (`Mod+K`), explorer
  (`Mod+Shift+E`), new project (`Mod+Shift+N`), open folder (`Mod+O`), terminal (`Mod+J`),
  assistant (`Mod+Shift+A`), views `1`–`5`, back (`Alt+Left`), save (`Mod+S`), quote
  (`Mod+Shift+L`), run (`Mod+Enter`), assistant background (`Mod+B`), and terminal keys.
- Tooltips for title-bar/terminal/assistant/search/save/quote controls include their platform
  shortcut in parentheses; `File`/`Edit` menu commands bridge to the mounted editor through
  `fnscope:editor-menu`.
- In the native desktop shell the browser context menu is suppressed and `F5`/`Mod+R` page
  reloads are blocked so the window behaves like a desktop application rather than a browser tab.

## IDE file management (2026-12-30)

- Additive scoped file mutation routes (all path-contained in the scope root and followed by a
  rescan with source `"editor"`):
  - `POST /api/scopes/{id}/files` `{path, content?}` creates a text file (parent dirs created,
    409 on existing target, rejects binary extensions/NUL/traversal);
  - `PATCH /api/scopes/{id}/file` `{path, newPath}` renames/moves a file (409 target conflict);
  - `DELETE /api/scopes/{id}/file?path=` deletes a file only;
  - existing `GET /files`, `GET /file/content` and `PUT /file` save are unchanged.
- Explorer provides a `New file` dialog plus per-file hover/context `Rename` and `Delete`
  actions with confirmation; creating opens the new file, renaming updates an open file path and
  reveal/dirty state, deleting closes the open editor when it targets that file. Detached editor
  windows follow rename/delete through `file-renamed`/`file-removed` workspace-sync messages in
  addition to SSE refresh. Save remains `Ctrl/Cmd+S` and the File menu Save action.

## Repository keyword search modal (2026-12-30)

- `GET /api/scopes/{id}/search?q=<keyword>&limit=<1..300>` runs a bounded case-insensitive
  line search over the scope's editable text inventory (default 100 matches, max 300,
  preview capped at 240 chars) and returns `{ok, matches:[{path,line,text}], truncated,
  scannedFiles}`; empty queries return 400.
- Explorer shows a `Search in repository…` trigger (`[data-open-repo-search]`, `Mod+Shift+F`)
  that opens a focus-trapped `RepoSearchModal`; Edit > Search in repository and the global
  `Mod+Shift+F` shortcut open the same modal. The modal filters as you type (160 ms debounce),
  groups matches by file with line numbers, supports ↑/↓/Enter and click-to-open at the matched
  line, and closes via Esc, X or backdrop.
- The shortcut catalog/help dialog lists `Search in repository` alongside the existing explorer
  filter shortcut (`Mod+K`).

## References

- `docs/features/workspace-ui/GRILL-workspace-ui.txt`
- `docs/features/workspace-ui/research/discovery-synthesis.md`
- `wireframe/fnscope-workspace/` — validated pre-impl simulation
- `docs/contract/rust-api.md` — locked API and additive addendum
- `docs/drift.md` — Preview→Story and validation gaps

## Inline explorer creation and context menu (2026-12-30)

- File/folder creation and rename happen inline inside the Explorer sidebar input row
  (`data-explorer-inline-input`), not in a modal, rendered inside the target folder row/group
  where the entry will be created (`inlineFolder` in `ModuleTree`, falling back to the nearest
  group or root). The row shows only the `file-name` / `folder-name` placeholder input (no
  "NEW FILE in …" header copy). Enter commits, Escape cancels, and blurring the field commits
  when it holds a changed non-empty name (IDE-style) or cancels/vanish when empty (or unchanged
  rename); invalid input keeps the field open with an inline error. No initial content prompt.
  Bare names are saved exactly as typed (treated as plain text; the editor offers an extension
  suggestion when content clearly looks like TypeScript/Python/JavaScript/Rust).
- Module tree is a recursive parent-child file tree (IDE-style): each top-level folder is
  one expandable node whose subfolders nest underneath (folders before files, alphabetical),
  root files sit at the bottom without a synthetic `(root)` row, and empty folders come from
  `directories`. Folder expansion state and the Explorer scroll offset persist per scope across
  unmounts/mode switches (`explorerTreeState`); selected functions are only auto-revealed when
  `selectedId` changes to a new function, and function rows scroll into view only on a real
  false→true selection transition, so leaving and returning never jumps back to a previously
  focused function after the user collapsed/scrolled away.
- The folder → file → function hierarchy is restored on first load: before any saved tree
  state exists, function-bearing files start expanded and the selected function's ancestor
  folders open, so files show their fnscope function signatures (`name(params): return`,
  line/steps) immediately; user collapse/expand state persists afterwards. Inline creation
  inputs use a plain line border with no accent glow/ring.
- The Explorer has one search field (`#explorer-search`, placeholder `Search functions & files…`)
  that returns matching functions plus repository content matches under Files; there is no
  separate Search in repository button in the sidebar. The detached file-editor explorer shows
  files only and hides the Entry points / Module tree switch (`showModeSwitch={false}`).
- The explorer header shows no duplicate New file / New folder buttons; right-clicking the
  explorer (or File menu / `Ctrl+N` / `Alt+N`) is the single entry point.
- Right-clicking the explorer opens an IDE-style context menu (`data-explorer-context-menu`):
  New File (`Ctrl+N`), New Folder (`Alt+N`), Rename/Delete for a file, Find in Folder…,
  Copy Path, Copy Relative Path, Expand All and Collapse All. Folder rows target the folder
  for creation (`data-folder-row`).
- Additive `POST /api/scopes/{id}/folders` `{path}` creates a contained empty folder (409 on
  conflict); `GET /api/scopes/{id}/files` now also returns `directories: string[]` so empty
  folders appear in the Module tree. `POST /files` accepts truly empty content and gets the
  same JSON body allowance as save.
- Module tree count badges are function counts only: a folder badge is that folder's descendant
  function total (`treeFunctionCount`), a file badge is that file's parsed function count, and a
  badge renders only when the count is positive. Zero-function folders (for example `.agents`,
  `goals`, `skills`) and zero-function files show no `0` chip; positive badges carry an
  accessible `1 function` / `N functions` title (`data-folder-function-count` /
  `data-file-function-count`).
- `Ctrl/Cmd+Shift+S` and File → Save active file as… open the save picker (`showSaveFilePicker`)
  with a download fallback so a file can be copied to another computer location.

## Detached and floating panel window chrome (2026-12-30)

- Floating `DetachablePanel` windows have one window header with normal desktop controls:
  Pop out, Minimize to dock, Maximize/Restore (16px viewport margin, saved bounds preserved)
  and Close, plus drag/resize. A `FloatingPanelFrameProvider` context tells child tools they
  are inside a floating panel so AssistantHeader, Terminal, FileEditorHeader, InvokeDrawer,
  InvokeEmpty, SchemaInspector and DraftInspector hide duplicate close/detach/float/expand
  controls while keeping their content toolbars (tabs, model/status, path/language, fields).
- Native panel windows (assistant, terminal, inspector, API workspace) are created through
  Tauri's async-safe `plugin:webview|create_webview_window` path so content always loads, with
  native decorations on (OS minimize/maximize/close) and one OS titlebar; the in-app
  `TopBar`/sidebar/canvas/provenance are not rendered in panel windows, duplicate in-app close
  buttons are removed, and the detached API workspace header keeps only API
  target/base URL/auth/theme/tabs (no duplicate brand/close chrome).

## Decluttered header and target-eye brand (2027-01-01, D-149)

- The main header is icon-first: the app mark stands alone as the explorer toggle (28px inside
  its 36px button) immediately followed by the inline File/Edit/View/Help menus, then the
  project selector, then the existing back arrow and call-path breadcrumb ("No function
  selected" when empty). No `fnscope` wordmark text appears in the header.
- The mark is the supplied glossy golden target-eye logo (gold target ring with four crosshair
  ticks and magnifier handle, white `< >` code eye with center dot) on a dark rounded tile,
  readable at 16–28px. `apps/desktop/src-tauri/icon-source.png` is the single 1024×1024 master
  for the header (128px PNG data URL), favicon (64px PNG data URL) and Tauri icons
  (32/128/256/512 PNGs, 7-size ICO, 16–1024 ICNS; `icons/icon.png` is bundled).

## Resizable detached explorer and dock separators (2027-01-01)

- The detached file workspace explorer sidebar (`FileWorkspacePanel`) is drag-resizable between
  200px and 520px with its separator (`data-file-workspace-resizer`) between the explorer and
  editor; the width is viewport-clamped with 200px reserved for the editor, double-click resets
  to 250px, ArrowLeft/ArrowRight adjust by 24px, and the width persists in
  `fnscope.fileWorkspaceExplorerWidth` (local state fallback). The editor uses the remaining
  `min-w-0 flex-1` space and the aside is capped at `calc(100% - 200px)` on narrow windows.
- Main-window dock separators (`.ws-sidebar-resizer`, `.ws-assistant-resizer`,
  `.ws-drawer-resizer`) keep their existing classes, ARIA and drag/keyboard/reset wiring, with
  an 8px hit area and a resting hairline that highlights accent on hover, focus-visible and
  active drag.

## Detached status bar, main-only menus and shortcut audit (2027-01-01)

- Detached windows (Assistant, Inspector, Terminal, API Workspace) no longer show a File/Edit/View
  menu: Windows/Linux attach the native Tauri menu to `main` only, and `AppMenuBar` hides itself
  in panel/API documents. macOS keeps its shared global NSApp menu (documented caveat).
- Every detached window renders the shared minimal `DetachedWindowStatusBar` at the bottom
  (`data-detached-status-bar`): Local-only/workspace identity, current window title, optional API
  request/verdict detail, and a switcher listing every other open detached window
  (`data-detached-window-tab`, current excluded) with its focus shortcut hint. Clicking focuses
  via `focus_panel_window`. The main `ProvenanceStrip` remains the full main-window footer.
- Open/dock/close sync uses `list_panel_windows`, `fnscope-panel-closed` (now for every
  `fnscope-panel-*` label including API workbench), and the additive workspace BroadcastChannel
  message `{ type: 'detached-windows', open }`; browser lanes show no tabs without errors.
- Added dedicated global shortcuts with visible hints and `SHORTCUT_CATALOG` entries: Source
  Control `Mod+Shift+G`, Live Operator `Mod+Shift+H`, API Workspace `Mod+Shift+W`, Workspace
  `Mod+Shift+P`, Switch Theme `Mod+Shift+T`, and detached focus `Mod+Alt+1..4`
  (Assistant/Inspector/API Workspace/Terminal). All are suppressed while typing or in an
  `aria-modal` dialog; focus shortcuts no-op when the target is not open. View menu (HTML and
  native) includes matching items/accelerators and native command ids grew to 26.


# Goal: serial stacked UI corrections with browser evidence

## Goal Contract

- **Outcome:** All user-thrown corrections 1–14 land as one stacked PR chain and are then merged/installed/released: status-bar/assistant strip cleanup, bounded assistant side rail, active-provider model picker, done-patch Blueprint traceability, detached panel/terminal reliability, bounded API workbench sidebar + detached workspace, Load simulation restyle, desktop header/API status-bar entry, desktop shell + shortcuts + help, IDE file management, quote comments, repo search modal, terminal behavior/default cwd, and horizontal Live Operator resize.
- **Acceptance evidence:** Each item passes its own UI/Rust gates; the stack is registered with `gh stack`; final browser evidence includes screenshots under `.reports/surgical-corrections/` for each visible change; `bash scripts/check-surfaces.sh` passes after surface delivery; main is pulled and v0.30.0 release notes/tag/changelog pass scripts.
- **Scope:** `ui/src/` (assistant, ai, apiworkbench, terminal, editor, components, state), Rust store/server planning/watcher/terminal paths where required, UI/Rust tests, affected feature docs, contract §63 when behavior changes, drift log, modularity ratchet, release notes/changelog, surface installs. No unrelated rewrite.
- **Authority:** delegated by user 2026-12-30 for design/layout/ordering decisions; **Human gates waived by user 2026-12-30**: merge all PRs, install all surfaces, pull main locally, and release v0.30.0 after local gates pass. Record every decision/drift; do not merge red.
- **Budget:** 2 attempts per failure class; bounded waits; stop only on a red gate that needs redesign or a genuine blocker.
- **Stop conditions:** green verified stack merged/installed/released as v0.30.0, with ledger, handoff and screenshots recorded.

## Stack plan (bottom to top)

1. `fix/status-bar-icon-controls` — PR #128 (base `main`, commit `f236317`)
2. `fix/assistant-sidebar-bounds` — PR #129 (base `fix/status-bar-icon-controls`, commit `6f5c8db`)
3. `fix/model-picker-active-provider` — PR #131 (base `fix/assistant-sidebar-bounds`, commit `374f7d9`)
4. `fix/plan-blueprint-traceability` — PR #132 (base `fix/model-picker-active-provider`, commits `afad520`, `fa4c8e7`)
5. `fix/detached-panel-resume` — base item 4, commit `186a9a1` (detached assistant/terminal state, close, Ctrl+C; docs/ledger commit pending)
6. `fix/api-workbench-sidebar-detach` — base item 5 (bounded API workbench sidebar + detached workspace)
7. `fix/load-simulation-style` — base item 6 (restyle Load simulation; source commit `85ec052` already on parallel branch based on item 4, rebase pending)
8. `fix/header-api-status-bar` — base item 7 (desktop-style header; API workspace icon+text far right of status bar)
9. `fix/desktop-shell-shortcuts` — base item 8 (desktop app shell, menu bar, shortcuts help, shortcut tooltips, block browser refresh/context menu)
10. `fix/file-management` — base item 9 (create/rename/delete/save files docked + detached)
11. `fix/quote-comments` — base item 10 (optional comment on file quote chips)
12. `fix/repo-search-modal` — base item 11 (IDE-style repo keyword search modal)
13. `fix/terminal-behavior-cwd` — base item 12 (terminal behaves like native terminal; open in active repo root; simplify)
14. `fix/live-operator-horizontal-resize` — base item 13 (Live Operator composer horizontally resizable + vertical)

## Queued user requests (items 4–14)

- Item 4: enforce schemaIds/draftIds traceability on done plan patches when schemas/drafts exist, update builtin-flow/planning guidance, keep WARN backstop, add store/server tests, run cargo fmt + relevant tests.
- Item 5: smooth detached panel state (assistant context/messages missing or slow after detach; terminal close/Ctrl+C reliability) while keeping detach behavior.
- Item 6: API workbench sidebar Routes/Scenarios/Variables bounded max heights with scroll; open API workbench as detached window instead of overlay.
- Item 7: restyle Load simulation to look better.
- Item 8: make header look like desktop software; move API workspace icon to far right of status bar with icon + "API workspace" text.
- Item 9: desktop app feel: block Ctrl+R/browser context menu, File/Edit/View-style menu bar, shortcuts everywhere, shortcut help place, shortcuts in hover hints.
- Item 10: normal IDE file management (create/rename/delete/save files, docked and detached).
- Item 11: add optional comment to file quote before quoting to assistant; carry comment as context.
- Item 12: repo keyword search modal.
- Item 13: terminal behaves like native terminal; starts in active project repo root instead of user home; simplify terminal UX.
- Item 14: Live Operator composer adjusts horizontally as well as vertically so the reply/thread can be wider.

## Iterations

### 1 — 2026-12-30 — status-bar icon controls (PR #128)

- Action: removed duplicated invoke/Live Operator from `LiveStatusStrip`; made status-bar Live Operator and Source Control triggers icon-only; updated three feature packs and drift D-110.
- Verification: `npm --prefix ui test` -> 253 pass, 0 fail; `npm --prefix ui run check` -> `UI_CHECK_OK (294 source files)`; `bash ui/build.sh` -> rebuilt; `CULTURE_OK`; `MODULARITY_OK`.
- Verdict: pass (branch pushed, PR open; merge gate stays with human).
- Next: item 2 in `fix-assistant-sidebar-bounds`.

### 2 — 2026-12-30 — assistant sidebar bounds (branch `fix/assistant-sidebar-bounds`)

- Action: added pure `ui/src/assistant/sideRail.ts` (`watcherRailSummary`, `scrollEdges`); bounded Tasks `196px`, Watchers `204px`, Blueprint `212px` with hidden-scrollbar `RailScroll` and directional animated Chevron hints; watcher list filtered to enabled rows with `{enabled}/{total}` count and clickable `{N} off · open Watchers to enable` hint; Blueprint Inspect button pinned outside scroller. Docs PRD-TRD/IMPL/VERIFY updated; drift D-111 added and resolved. Implementation delegated to same-model `general` subagent, reviewed and gated by orchestrator.
- Verification: `npm --prefix ui test` -> 254 pass, 0 fail; `npm --prefix ui run check` -> `UI_CHECK_OK (295 source files)`; `bash ui/build.sh` -> rebuilt `ui/dist`; `bash scripts/check-culture.sh` -> `CULTURE_OK`; `bash scripts/check-modularity.sh` -> `MODULARITY_OK: scanned 770 files, 59 debt entries`.
- Verdict: pass. Next: commit, push, open stacked PR, then item 3 in `fix/model-picker-active-provider`.

### 3 — 2026-12-30 — active provider model resolution (branch `fix/model-picker-active-provider`)

- Action: new `ui/src/ai/profileModels.ts` (`profileModelOptions`, `composerPickerModels`) resolves active profile tabs from live provider catalog models, prefers live ids over stale saved ids, preserves offline saved fallback and pending previews; `ModelBrowser`/`ComposerModelControl` resolve selected option from scoped list; `profiles.ts` (`applyProviderPreset`, `applyProviderBaseUrl`, `applyFetchedModels`) + `ProviderProfilesPanel` clear/replace stale model ids across endpoint changes; docs/drift D-112 updated.
- Verification: `npm --prefix ui test` -> 254 pass, 0 fail; `npm --prefix ui run check:source` -> `UI_CHECK_OK (296 source files, source only)`; `bash ui/build.sh` -> rebuilt `ui/dist`; `npm --prefix ui run check` -> `UI_CHECK_OK (296 source files)`; `bash scripts/check-culture.sh` -> `CULTURE_OK`; `bash scripts/check-modularity.sh` -> `MODULARITY_OK: scanned 771 files, 59 debt entries`.
- Verdict: pass. Next: commit, push, open stacked PR; then item 4/5/6 implementation and final browser evidence.

### 4 — 2026-12-30 — done-patch Blueprint traceability (branch `fix/plan-blueprint-traceability`)

- Action: `save_plan` rejects done patches with empty `schemaIds`/`draftIds` when any schema/draft exists (empty-store exempt; planned/in_progress allowed; no new opt-out field); unknown IDs hint list tools; added `builtin-flow` `patches-no-blueprint-links` backstop; updated `plan.upsert` catalog, goal spec, guidance, skills, strategies, watcher instructions; contract §63, planning-watcher-flow PRD/IMPL/VERIFY and drift D-113 updated. Implementation delegated to same-model General subagent, rebased onto item 3 by orchestrator.
- Verification: `cargo fmt --all -- --check` pass; `cargo test -p fnscope-store -- --test-threads=1` -> 119 pass; `cargo test -p fnscope-model -- --test-threads=1` -> 38 pass; `cargo test -p fnscope-server -- --test-threads=1` -> 587 pass; `bash scripts/check-modularity.sh` -> `MODULARITY_OK` (774 files, 59 debt entries). Culture gate to run on docs commit.
- Verdict: pass. Next: commit docs, push, open stacked PR base `fix/model-picker-active-provider`, register stack; then item 5.

### 5 — 2026-12-30 — detached panel close/resume (branch `fix/detached-panel-resume`)

- Action: added native `closePanelWindow()` and routed detached assistant/terminal/inspector close/dock/move-to-background through it; hid detach/pop-out controls in panel windows; main window sole `uiState` writer; added `assistant/turnMerge.ts` + `assistant/windowSync.ts` snapshot handoff and seq dedupe (hydration + SSE + snapshot preserve earlier/live turns); detached terminal forces PTY, auto-focuses xterm on mount/focus, keeps Cards runs alive on detach, cancels on explicit close/pagehide, and handles Cards Ctrl+C. Docs/drift D-114 updated. Implementation delegated to same-model General subagent, rebased onto item 4 by orchestrator.
- Verification (subagent, pre-docs): `npm --prefix ui test` -> 257 pass, 0 fail; `npm --prefix ui run check` -> `UI_CHECK_OK (300 source files)`; `bash ui/build.sh`; `CULTURE_OK`; `MODULARITY_OK`. Orchestrator re-gate on docs commit pending.
- Verdict: pass. Next: docs/culture commit, push, open stacked PR base `fix/plan-blueprint-traceability`, register stack; then item 6.

### 6 — 2026-12-30 — API workspace detached + bounded rails (branch `fix/api-workbench-sidebar-detach`)

- Action: added `API_WORKSPACE_LABEL`/`parseApiWorkspaceWindow`/`API_WORKSPACE` and desktop `PanelWindowSize`; App opens detached native `fnscope-panel-api-workbench` window at 1280×860 (min 900×600), focuses if open, browser/creation failure falls back to overlay; standalone App branch renders only `ApiWorkbench` and closes natively; TopBar delegates via `onOpenApiWorkbench`. Added `apiworkbench/railScroll.ts` + `RailScroll`; EndpointsTab bounds Routes 260px, Scenarios 150px, Variables 220px; ScenariosTab bounds list 260px and Variables 220px with hidden scrollbars and animated directional chevrons. Docs/drift D-115 updated.
- Verification: `npm --prefix ui test` -> 258 pass, 0 fail; `npm --prefix ui run check` -> `UI_CHECK_OK (303 source files)`; `bash ui/build.sh`; `CULTURE_OK`; `MODULARITY_OK: scanned 782 files, 59 debt entries` (App 3471; tightened manifest 3473 -> 3471 after extracting `state/errors.ts`).
- Verdict: pass. Next: commit/push/PR base `fix/detached-panel-resume`; rebase item 7 onto item 6; then item 8.

### 7 — 2026-12-30 — Load simulation restyle (branch `fix/load-simulation-style`)

- Action: `LoadTab.tsx` now defaults rail to 360px with 300px minimum, groups header/Target request/Load profile sections in cards, adds target status summary + dashed honest-labelling callout, replaces icon-only run button with full-width labelled amber `Run load simulation` button with spinner, and adds a centred empty report state. Source test added. Docs/drift D-116 updated. Branch was developed in parallel on item 4 and rebased onto item 6 by orchestrator (dist/test conflicts resolved by keeping both tests and rebuilding).
- Verification: `npm --prefix ui test` -> 259 pass, 0 fail; `npm --prefix ui run check` -> `UI_CHECK_OK (303 source files)`; `bash ui/build.sh`; `CULTURE_OK`; `MODULARITY_OK` (782 files, 59 debt entries).
- Verdict: pass. Next: commit docs, push, open PR base `fix/api-workbench-sidebar-detach`, register stack; then item 8.

### 8 — 2026-12-30 — desktop title bar + status-bar API workspace (branch `fix/header-api-status-bar`)

- Action: removed API workbench button/overlay state from TopBar; `workspaceWindow.tsx` now owns `useApiWorkspace` + `ApiWorkspaceControl` rendering the far-right status-bar trigger (`Waypoints` icon + `API workspace` text) and overlay portal fallback; ProvenanceStrip renders it last. TopBar regroups brand/scope, breadcrumb, and right actions (`ViewSwitcher`, flat New project/Workspace toolbar buttons, bordered folder/terminal/assistant/theme icon cluster, native window controls) with title-bar gradient/hairline/inset highlight. App 3470 lines; manifest tightened 3471 -> 3470. Docs/drift D-117 updated.
- Verification: `npm --prefix ui test` -> 259 pass, 0 fail; `npm --prefix ui run check` -> `UI_CHECK_OK (303 source files)`; `bash ui/build.sh`; `CULTURE_OK`; `MODULARITY_OK` (782 files, 59 debt entries). (Final re-gate on docs/build below.)
- Verdict: pass. Next: commit/push/PR base `fix/load-simulation-style`; then item 9.

### 9 — 2026-12-30 — desktop shell menus and shortcuts (branch `fix/desktop-shell-shortcuts`)

- Action: added `AppMenuBar` with File/Edit/View/Help menus, shortcut labels, desktop context-menu suppression, F5/Mod+R blocking, and global explorer/assistant/new-project/open-folder/shortcut-help shortcuts; added `ShortcutHelpDialog` + `SHORTCUT_CATALOG`/`shortcutLabel`/`shortcutTitle` and help menu/Mod+/ entry; updated TopBar hints; added `state/editorMenu.ts` bridge for File Save/Edit Quote and 24px menubar row (`--ws-header-h: 70px`, hidden in panel windows); `FileEditor.tsx` kept at 450 lines via bridge. Docs/drift D-118 updated.
- Verification: `npm --prefix ui test` -> 260 pass, 0 fail; `npm --prefix ui run check` -> `UI_CHECK_OK (306 source files)`; `bash ui/build.sh`; `MODULARITY_OK` (785 files, 59 debt entries). Culture gate on docs commit pending.
- Verdict: pass. Next: commit/push/PR base `fix/header-api-status-bar`; then item 10.

### 10 — 2026-12-30 — IDE file management (branch `fix/file-management`)

- Action: added `file_mutation_routes.rs` (`POST /files`, `PATCH /file`, `DELETE /file`) with containment/SAVE_LOCK/rescan + `tests/part25.rs`; `files/fileManagement.ts`, `fileApi.ts`, `useFileWorkspace.ts`, `explorer/FileActionDialog.tsx`, `Explorer.tsx`, `ModuleTree.tsx`, `FileEditorSurface.tsx`, `FileWorkspacePanel.tsx`, `panelSync.ts`/`useWorkspaceSync.ts` add New file/Rename/Delete with detached-window sync; docs/PRD/IMPL/VERIFY and drift D-122 updated. Implementation delegated to same-model General subagent.
- Verification: `npm --prefix ui test` -> 261 pass, 0 fail; `npm --prefix ui run check` -> `UI_CHECK_OK`; `MODULARITY_OK`; `cargo fmt --all -- --check`; `cargo test -p fnscope-server file_route -- --test-threads=1` -> 6 pass. Orchestrator rebuild/gates on docs commit below.
- Verdict: pass. Next: rebuild dist/docs commit, push/PR base `fix/desktop-shell-shortcuts`; then item 11.

### 11 — 2026-12-30 — quote comments (branch `fix/quote-comments`)

- Action: added optional `comment` to `QuotedFileRange` (UI + server), normalized/capped 500, emitted `User comment:` in prompt section, `FileEditorQuoteAction` comment input (`data-quote-comment`), FileEditor submits `{ ...quoteRange, comment }`, composer chip shows comment, server `quote_comment_tests` covers assembly. Contract §60, context-assembly PRD/IMPL/VERIFY, drift D-119 updated. Rebased onto item 10.
- Verification: `npm --prefix ui test` -> 260 pass, 0 fail; `npm --prefix ui run check` -> `UI_CHECK_OK (306 source files)`; `bash ui/build.sh`; `MODULARITY_OK` (786 files, 59 debt entries); Rust `cargo fmt` + `quote_comment_tests` recorded in VERIFY.
- Verdict: pass. Next: re-gate/rebuild after rebase, push/PR, then item 12.

### 12 — 2026-12-30 — repository keyword search modal (branch `fix/repo-search-modal`)

- Action: added `GET /api/scopes/{id}/search?q=&limit=` (`routes/repo_search.rs`, case-insensitive bounded line search, Rust unit test), `files/repoSearchApi.ts`, focus-trapped `files/RepoSearchModal.tsx` (debounce/grouping/keyboard nav/open-at-line), Explorer `Search in repository…` trigger + `fnscope:open-repo-search` listener, and Edit > Search in repository/`Mod+Shift+F` + shortcut catalog entry. PRD-TRD/IMPL/VERIFY and drift D-120 updated. Branch started from item 9 and will rebase onto item 11.
- Verification: `npm --prefix ui test` -> 261 pass, 0 fail; `npm --prefix ui run check` -> `UI_CHECK_OK (308 source files)`; `bash ui/build.sh`; `MODULARITY_OK` (788 files, 59 debt entries); Rust `cargo fmt` + `repo_search` test recorded in VERIFY.
- Verdict: pass. Next: rebase onto item 11, push/PR; then item 13.

### 13 — 2026-12-30 — terminal scope cwd and UX simplification (branch `fix/terminal-behavior-cwd`)

- Action: additive `CreateRequest.scopeId` / `SessionView.scopeId` and loopback-only `GET /api/terminal/scope-cwd?scopeId=`; omitted `cwd` now starts in the canonical active scope root (explicit `cwd` still overrides); scope switching selects/creates a scoped shell; terminal header simplified to one compact row, Cards relabeled Commands, suggestion popup removed; modularity manifest tightened. `terminal-tabs` PRD-TRD/IMPL/VERIFY and drift D-123 updated; Rust `part25.rs` test merged with item 10's `part25.rs` tests. Implementation delegated to same-model General subagent.
- Verification: `npm --prefix ui test` -> 264 pass, 0 fail; `npm --prefix ui run check` -> `UI_CHECK_OK (311 source files)`; `bash ui/build.sh`; `CULTURE_OK`; `MODULARITY_OK` (794 files, 59 debt entries); `cargo fmt --all -- --check`; `cargo test -p fnscope-server terminal_ -- --test-threads=1` -> 8 pass.
- Verdict: pass. Next: push/PR base `fix/repo-search-modal`; then item 14.

### 14 — 2026-12-30 — Live Operator horizontal resize (branch `fix/live-operator-horizontal-resize`)

- Action: added `HUD_PANEL_MIN_RESIZE`/`MAX_RESIZE`, `clampHudPanelWidth`, shared `viewportSize` in `hud.ts`; new `assistant/useHudWidthResize.tsx` (`useHudWidthResize` + `HudWidthHandle`) with pointer drag, 280–760 clamp, localStorage persistence, double-click reset to auto width; `LiveOperatorHud` renders the vertical edge separator and passes chosen width to `hudPanelLayout`; LiveOperatorHud shrank to 530 lines (manifest tightened 532 → 530). Docs/drift D-121 updated. Branch will rebase onto item 13.
- Verification: `npm --prefix ui test` -> 261 pass, 0 fail; `npm --prefix ui run check` -> `UI_CHECK_OK (307 source files)`; `bash ui/build.sh`; `MODULARITY_OK` (786 files, 59 debt entries).
- Verdict: pass. Next: rebase onto item 13, push/PR; then full stack verification/release.

### 15 — 2026-12-30 — browser verification and post-verification fixes (branch `fix/live-operator-horizontal-resize`)

- Browser lane: fresh WSL server (`FNSCOPE_ALLOW_REMOTE_TERMINAL=1` for the Windows browser), mock LLM on 4399, fresh DB; screenshots saved under `.reports/surgical-corrections/` (`01`–`14`). Verified: desktop header/menu bar/icon-only status bar + far-right API workspace text; detached assistant side rail with bounded Tasks/Watchers/Blueprint State, `0/2` enabled-only watchers and clickable enable hint; model picker showing only active-provider `mock-model`; detached terminal and docked terminal starting in the canonical scope root with `Commands` label; API workbench bounded Routes/Scenarios/Variables; restyled Load simulation with full-width amber `Run load simulation`; Help → Keyboard shortcuts dialog; file create/rename/delete Explorer dialogs + detached sync; quote comment chip; repo search modal (`tokenize`, 11 matches, GET `/search`); Live Operator width drag 420→560 persisted in `localStorage` and double-click reset 420.
- Found bugs and fixes: (1) deleting an open file raced rescan SSE and logged a 404 content fetch → added `fileMutationGuard` hold in `useFileWorkspace` and `isFilePathHeld` guard in `FileEditor`; fresh-tab retest clean. (2) shortcut help still said `Cards terminal log` after Commands relabel → updated to `Commands`.
- Verification: `npm --prefix ui test` -> 266 pass, 0 fail; `npm --prefix ui run check` -> `UI_CHECK_OK (313 source files)`; `bash ui/build.sh`; `MODULARITY_OK` (796 files, 59 debt entries); browser fresh-tab console errors `0` for delete flow and main scenarios (earlier 404 before fix reproduced then eliminated).
- Verdict: pass pending critics; next: critics, full gates, merge stack, surfaces, release 0.30.0.

### 16 — 2026-12-30 — inline explorer creation, folders and context menu (branch `fix-inline-explorer-create`)

- New user request after first browser pass: remove the New file pop-up; create files/folders inline in the Explorer sidebar like an IDE (type name, Enter commits; bare name stays plain text), right-click context menu, folder creation, language extension hint, and Ctrl/Cmd+Shift+S Save As picker.
- Action: removed `FileActionDialog.tsx`; added `explorer/FileInlineInput.tsx`, `ExplorerContextMenu.tsx`, `ExplorerDeleteDialog.tsx`, `ExplorerSearchButton.tsx`; Explorer/ModuleTree accept `directories`/`onCreateFolder` and render inline inputs/context menu/folder groups; `useFileWorkspace` stores directories + `createFolder`; `fileApi.ts` adds `createScopeFolder`; server adds `POST /api/scopes/{id}/folders` (`create_scope_folder`) and `directories` in `GET /files` (`list_scope_directories_sync`), plus `part25` assertions; added `files/languageSuggestion.ts` + `FileEditorLanguageHint.tsx` and `files/saveAs.ts` (Mod+Shift+S + File menu); updated shortcut catalog/AppMenuBar/help copy.
- Critic verdicts (3 read-only same-model agents): Metrics PASS; Reliability PASS; Behavior FAIL (P1: HUD leaked into detached panel windows and above API overlay; P2s: hidden detach button still rendered, stale suggestion help copy, LoadTab horizontal scrollbar, stale search screenshot, 150px quote input, HUD handle keyboard/click freeze, amber delete confirm). Fixed P1 via `!PANEL_WINDOW` HUD gate + reveal only on shared quotes + API overlay z-130; fixed all P2 code items (hide detach button conditionally, help copy, LoadTab overflow-x-hidden + hidden scrollbar, 250px quote input, HUD handle keyboard + moved guard, danger ConfirmDialog, manifest tightened). Remaining P2 notes: zero headroom on capped files, bundle +1.98%, truncated search scannedFiles semantics (documented follow-up).
- Verification: `npm --prefix ui test` -> 266 pass, 0 fail; `npm --prefix ui run check` -> `UI_CHECK_OK (319 source files)`; `bash ui/build.sh`; `CULTURE_OK`; `MODULARITY_OK` (802 files, 59 debt entries); `cargo fmt --all -- --check`; `cargo test -p fnscope-server part25 -- --test-threads=1` -> 2 pass. Full workspace test and fresh browser lane/recapture pending on this branch.
- Verdict: pass. Next: build server, browser verify inline creation/context menu + recapture screenshots, push/PR stack, final gates, merge, surfaces, release 0.30.0.

### 17 — 2026-12-30 — final browser evidence, stack merge, surfaces and v0.30.0 release

- Browser verification on `fix/inline-explorer-create` fresh tab: inline New File `sdk` created on Enter (no modal, empty plain-text file), inline New Folder `sdk-folder` created and shown as folder row, explorer context menu (`New File`, `New Folder`, Find, Copy, Expand/Collapse) opened from folder right-click and launched inline `in src/`, TypeScript content hint `Use .ts` renamed `sdk` → `sdk.ts`, repo-search file header `README.md` and line result `src/nlp/roles.ts:4` both opened the editor (`data-file-editor`), Explorer function search click selected `clamp` and double-click opened `src/legacy/helpers.js`, fresh-tab console errors 0. Screenshots recaptured (02, 03, 06, 07, 09, 10-*, 11, 12) and stale modal shots removed.
- Full workspace gate: `cargo test --workspace -- --test-threads=1` → 1198 passed, 0 failed; `npm --prefix ui test` → 266 passed; `npm --prefix ui run check` → `UI_CHECK_OK (319 source files)`; `CULTURE_OK`; `MODULARITY_OK` (802 files, 59 debt entries).
- PR/stack: pushed `fix/inline-explorer-create` (PR #143), linked all 15 PRs into stack #130, `gh stack merge 143 --yes --merge` merged #128, #129, #131–#143 into `main` at `3869eaa`; local `main` fast-forwarded.
- Release: added `docs/releases/v0.30.0.md` + CHANGELOG v0.30.0 (`8eeb25b`), ran `scripts/release.sh 0.30.0` (bumped workspace/desktop versions to 0.30.0, commit `9d4c327`, annotated tag `v0.30.0`), pushed `main --follow-tags`; Release workflow 52809088518 and Desktop workflow 52809088410 succeeded; GitHub Release `v0.30.0` published with Windows/Linux CLI + desktop installers + SHA256SUMS.
- Surfaces: reinstalled WSL CLI 0.30.0; installed Windows CLI from `cli-windows-x64`; installed Tauri desktop from `desktop-windows-x64` NSIS bundle; launched `fnscope-desktop.exe` (responding, title `fnscope`); `bash scripts/check-surfaces.sh` → `SURFACES_OK: browser, WSL CLI, Windows CLI and Tauri desktop all carry UI sources e4ae20cce0c08910`.
- Cleanup: stopped mock LLM/browser server, removed browser temp dir/artifacts, restored stashed untracked main artifacts (`pre-surgical-untracked-status-bar`, dropped stash), left only user stashes/untracked work as restored.
- Verdict: complete — all corrections delivered, merged, installed on four surfaces and released as v0.30.0.

### 18 — 2026-12-30 — remove duplicate explorer create buttons (branch `fix/remove-explorer-create-buttons`)

- User correction: "there is no for this is right click does same" with screenshot of `+ New file` / `+ New folder` header buttons — remove them because the right-click context menu already provides New File/New Folder.
- Action: removed the `data-file-new` / `data-folder-new` button row and unused `shortcutLabel` import from `Explorer.tsx`; updated source tests to assert no header create buttons; updated workspace-ui PRD/IMPL/VERIFY, drift D-125 and ledger. Inline creation still launches from the explorer context menu, File menu, `Ctrl+N` and `Alt+N`.
- Follow-up user corrections: (a) inline input must open inside the folder where it will create, not a top banner → `ModuleTree` now renders `inlineFolder`/`inlineInput` directly below the target folder row (nearest-group fallback) using `FileInlineInput embedded`; (b) Entry points / Module tree switch not needed in the file editor → `FileWorkspacePanel` passes `showModeSwitch={false}`; (c) only one search in Explorer → removed `ExplorerSearchButton`, new `ExplorerSearchResults` combines function matches with debounced repository content matches under Files.
- Follow-up label correction: remove "NEW FILE in src/" / "New folder" header text and icon from the inline creation row — the `file-name` / `folder-name` placeholder alone is enough.
- Follow-up IDE blur behavior: clicking away commits a non-empty changed name and cancels/vanishes an empty name (or unchanged rename); invalid input keeps the field open with an inline error and focus.
- Follow-up recursive tree/state correction: user reported `frontend/e2e`, `frontend/public`, `frontend/src/assets` appeared as top-level siblings of `frontend` (flat directory grouping) and that leaving/returning re-expanded and jumped back to the focused function after collapsing/scrolling away. Added `fileTree.ts` recursive tree builder (`buildExplorerFileTree`) and rewrote `ModuleTree` to render nested folders/files at indented depth (folders first, empty dirs included); added `explorerTreeState.ts` persisting expansion + scroll per scope; auto-reveal only on `selectedId` change; `FunctionList` scrolls only on false→true selection; Explorer restores/saves scroll container.
- Verification: `npm --prefix ui test` → 266 pass, 0 fail; `npm --prefix ui run check` → `UI_CHECK_OK (319 source files)`; `bash ui/build.sh`; `CULTURE_OK`; `MODULARITY_OK` (802 files, 59 debt entries); browser fresh tab: no New file/New folder header buttons, right-click `src` → New File renders input directly under `src` row (`parentClass=px-3 pb-2 pl-8`, top == folder bottom), single search `tokenize` shows `1 functions · 11 file matches` with clickable file/line rows, no repo-search button, console clean.
- Verdict: pass. Next: commit/push/PR, merge, update surfaces, release v0.30.1.

### 19 — 2026-12-30 — detached/floating panel window chrome (branch `fix/detached-window-chrome`)

- User correction delegated to same-model `general` subagent: all detachable windows showed two headers/duplicate window controls and lacked ordinary minimize/maximize behavior. Subagent added `ui/src/components/panelWindowChrome.tsx` (`FloatingPanelFrameProvider`), unified `DetachablePanel` header with pop out, minimize/dock, maximize/restore (saved bounds, 16px margin), drag/resize/close; hid duplicate inner window controls in AssistantHeader/Terminal/FileEditorHeader/InvokeDrawer/InvokeEmpty/SchemaInspector/DraftInspector while keeping content toolbars; added Tauri `create_panel_window` (decorated/resizable/minimizable/maximizable/closable) + `panelWindowTitle`; native panel windows omit TopBar/sidebar/canvas/provenance; detached API workspace hides duplicate brand/close chrome. Commits `d81edc6`, `4e12734` (rebased onto PR #144 main).
- Verification: `npm --prefix ui test` → 269 pass, 0 fail; `bash ui/build.sh`; `npm --prefix ui run check` → `UI_CHECK_OK (322 source files)`; `CULTURE_OK`; `MODULARITY_OK` (InvokeDrawer 574, SchemaInspector 828); Tauri `cargo check --target x86_64-pc-windows-gnu` passed.
- Verdict: pass. Next: push/PR base main, merge, release v0.30.1 and refresh all surfaces.

### 20 — 2026-12-30 — restore folder/file/function signature layer, remove input glow (branch `fix/explorer-function-layer`)

- User correction: (1) remove the orange glow/border from the inline create input; (2) the recursive IDE tree hid the fnscope function layer on first load—wanted folder → file → functions with function signatures visible; release as next 0.30 patch.
- Action: `explorerTreeState` gains `initialized`; on first scope load (no cached state) `ModuleTree` expands all function-bearing files and the selected function's ancestor folders; persisted collapse/scroll still applies afterwards; `FunctionRow` in tree mode renders full `signature(fn)` (`name(params): return`, line/steps); `FileInlineInput` uses plain `border-line`/`focus:border-line-strong` with no accent glow/ring. Docs/drift D-129/ledger/screenshot updated.
- Verification: `npm --prefix ui test` → 269 pass, 0 fail; `UI_CHECK_OK (322 source files)`; `bash ui/build.sh`; `CULTURE_OK`; `MODULARITY_OK` (805 files, 59 debt entries); browser fresh tab showed `src → utils → errors.ts/strings.ts` expanded with `constructor(...)`, `slugify(value: string): string`, `format(value: string): string` signature rows and inline input `boxShadow: none`, `borderColor: rgb(90, 82, 70)`, parent border 0px. Screenshot `10-function-layer-tree.png`.
- Verdict: pass. Next: commit/push/PR, merge, release v0.30.2 and refresh surfaces.

### 21 — 2026-12-30 — fix blank detached assistant window (branch `fix/detached-panel-blank`)

- User report/screenshot: detached Assistant window opened with correct native title but blank white content in installed v0.30.2. Cause: `platform/desktop.ts` called the custom `create_panel_window` Rust IPC command added in v0.30.1; browser `?panel=assistant` rendered fine, so the new window-creation path was the blank source.
- Action: reverted `createPanelWindow` to Tauri's async-safe `plugin:webview|create_webview_window` path (resizable/focus, native decorations default on for OS controls); kept single-header floating/native chrome fixes. Updated tests/docs/drift D-130/ledger.
- Verification: `npm --prefix ui test` → 269 pass, 0 fail; `UI_CHECK_OK (322 source files)`; `bash ui/build.sh`; `CULTURE_OK`; `MODULARITY_OK`.
- Verdict: pass. Next: commit/push/PR, merge, release v0.30.3 and refresh surfaces.

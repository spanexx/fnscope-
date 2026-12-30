# Goal: serial stacked UI corrections with browser evidence

## Goal Contract

- **Outcome:** Three user-directed surgical UI corrections land as a stacked PR chain: (1) assistant strip dedupe and icon-only status-bar controls, (2) bounded scrolling assistant side-rail sections with enabled-only watchers, (3) model picker reflects the active provider's models and reasoning levels.
- **Acceptance evidence:** Each item passes its own UI tests, `npm --prefix ui run check`, `bash ui/build.sh`, `bash scripts/check-culture.sh`, `bash scripts/check-modularity.sh`; the stack is registered with `gh stack`; final browser evidence includes screenshots under `.reports/surgical-corrections/` showing the new controls/sidebar/model picker; `bash scripts/check-surfaces.sh` passes after surface delivery.
- **Scope:** `ui/src/assistant/`, `ui/src/ai/`, `ui/src/components/ProvenanceStrip.tsx`, `ui/src/source-control/SourceControlTrigger.tsx`, UI tests, affected feature docs, drift log, modularity ratchet. No backend routes, schema, or locked contract changes.
- **Authority:** delegated by user 2026-12-30. Decide reversible layout/style details and record them here and in feature docs; do not merge, publish, or move stable without the human gate.
- **Budget:** 2 attempts per failure class; bounded waits; stop only on a red gate that needs redesign, a contract change, or the human merge gate.
- **Stop conditions:** green stack with open PRs ready for review; any hard gate or genuine blocker recorded in this ledger.

## Stack plan (bottom to top)

1. `fix/status-bar-icon-controls` — PR #128 (base `main`, commit `f236317`)
2. `fix/assistant-sidebar-bounds` — PR #129 (base `fix/status-bar-icon-controls`, commit `6f5c8db`)
3. `fix/model-picker-active-provider` — PR #131 (base `fix/assistant-sidebar-bounds`, commit `374f7d9`)
4. `fix/plan-blueprint-traceability` — base `fix/model-picker-active-provider` (Rust plan.upsert linkage enforcement; this branch)
5. `fix/detached-panel-resume` — base item 4 (same-model subagent running: detached assistant/terminal state, close, Ctrl+C)
6. `fix/api-workbench-sidebar-detach` — base item 5 (bounded API workbench sidebar + detached workspace)
7. `fix/load-simulation-style` — base item 6 (restyle Load simulation)
8. `fix/header-api-status-bar` — base item 7 (desktop-style header; API workspace icon+text far right of status bar)
9. `fix/desktop-shell-shortcuts` — base item 8 (desktop app shell, menu bar, shortcuts help, shortcut tooltips, block browser refresh/context menu)
10. `fix/file-management` — base item 9 (create/rename/delete/save files docked + detached)
11. `fix/quote-comments` — base item 10 (optional comment on file quote chips)
12. `fix/repo-search-modal` — base item 11 (IDE-style repo keyword search modal)
13. `fix/terminal-behavior-cwd` — base item 12 (terminal behaves like native terminal; open in active repo root; simplify)

## Queued user requests (items 4–13)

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

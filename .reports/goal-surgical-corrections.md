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
3. `fix/model-picker-active-provider` — base `fix/assistant-sidebar-bounds` (this branch)
4. `fix/plan-blueprint-traceability` — base `fix/model-picker-active-provider` (Rust plan.upsert linkage enforcement; same-model subagent in parallel worktree)
5. `fix/detached-panel-resume` — base item 4 (detached assistant/terminal state, close, Ctrl+C smoothing)
6. `fix/api-workbench-sidebar-detach` — base item 5 (bounded API workbench sidebar sections + detached workspace)

## Queued user requests (items 4–6)

- Item 4: enforce schemaIds/draftIds traceability on done plan patches when schemas/drafts exist, update builtin-flow/planning guidance, keep WARN backstop, add store/server tests, run cargo fmt + relevant tests.
- Item 5: smooth detached panel state (assistant context/messages missing or slow after detach; terminal close/Ctrl+C reliability) while keeping detach behavior.
- Item 6: API workbench sidebar Routes/Scenarios/Variables bounded max heights with scroll; open API workbench as detached window instead of overlay.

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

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
2. `fix/assistant-sidebar-bounds` — base `fix/status-bar-icon-controls`
3. `fix/model-picker-active-provider` — base `fix/assistant-sidebar-bounds`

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

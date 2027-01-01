# VERIFY — assistant UI upgrade + Blueprint Issues modal

Worktree: `fnscope-worktrees/fnscope/feature-assistant-ui-upgrade`, branch
`feature/assistant-ui-upgrade`, base `main` `566f4b7`. Date: 2026-12-27.

## Gates run

| Gate | Command | Result |
|---|---|---|
| UI unit + SSR render tests | `npm --prefix ui test` | 230 pass, 0 fail (221 baseline + 9 new) |
| UI bundle/source check | `npm --prefix ui run check` | `UI_CHECK_OK (202 source files)` |
| UI build | `bash ui/build.sh` | four assets built and stamped |
| Culture gate | `bash scripts/check-culture.sh` | `CULTURE_OK` |
| Rust format | `cargo fmt --all -- --check` | pass |
| Rust workspace tests | `cargo test --workspace -- --test-threads=1` | 1080 passed, 0 failed across 17 test binaries/doc-test targets (`EXIT=0`) |
| Surface gate | `bash scripts/check-surfaces.sh` | `SURFACES_OK` — browser, WSL CLI, Windows CLI and Tauri desktop all PASS on `f64ddd7f770caf1b` (commit `fbc07b7`, Desktop workflow run `52166214203`, NSIS `desktop-windows-x64` + `cli-windows-x64` artifacts installed) |

## New tests

- UI (`ui/scripts/test-lib.mjs`):
  - assistant stream verbs drop `Run`, durations stay tabular, thought durations suppress 0–1s.
  - file badges, new-file detection, unified diff numbering, token-level LCS segments.
  - search/shell failure/test-runner parsers incl. PowerShell `NativeCommandError` wrapper collapse.
  - group summaries count commands, searches, failures, reads, edits and writes.
  - header pill, header label (fn and project scopes), strip status/tone, relative session time.
  - Blueprint inspection normalizer drops unknown rule buckets, partitions auto-fix vs review.
  - Blueprint inspect/fix/annotation API URL + body + normalization + compatibility rejection.
  - source invariants for header popover, modal focus trap/busy guard/sections, rail, status strip,
    responsive `62cqw` column, preserved warm tokens and App wiring.
  - server-rendered `AssistantScopeStream`: grouped file card, token diff rows, search pill,
    shell `Exit 1` + error line, test card with pass/fail pills, wrapper row and failure block.
- Rust:
  - `fnscope-core`: `blueprint_inspect` five checks, stable keys, pruning patches, anchors,
    determinism and no invented buckets.
  - `fnscope-store`: schema 30 migration columns, project target kind, anchor round-trip after
    reopen, invalid line-range rejection.
  - `fnscope-server`: `blueprint_inspect` scope inspect/fix/annotate helper flow with
    agent-authored anchored notes and idempotent dedupe; native OpenCode tool observation JSON
    (edit/write/bash/grep) and quiet labels.

## Browser walkthrough (in-app browser, 1126x920)

Server: debug `fnscope` binary built from this worktree on port 4321 with a temporary
project/database, a `Wallet` schema, an empty `AuditEvent` schema, a `loadWallet` draft and a
deleted peer draft (real dangling draft edge).

- Docked panel at `assistantWidth=520` (519px measured): single-line header
  `project ▾` + pill `OpenCode · MCP · 1`, `⋯` / `↗` / `×`, flattened strip
  `Blueprint · Not run · 2 steps · 0 callers` + `Inspect →`, compact composer card, bottom strip
  `Ready · CTRL B` + `invoke: simulate | Live Operator` on Graphite tokens.
- Session popover: ENGINE `OpenCode Live`, MODE segmented `MCP | Both | CLI | Code`; clicking
  `Both` saved `toolMode=both` (verified via `/api/ai/settings`), pill changed to
  `OpenCode · Both · 1`, toast `Tool mode set to Both`; SESSION/SESSIONS/Export/Dock/Settings
  present; Esc closed it.
- Blueprint Issues modal: opened from `Inspect →` without refresh; summary
  `3 issues · 1 auto-fixable · 2 need review`; sections AUTO-FIXABLE (1) and NEEDS REVIEW /
  ANNOTATION (2); per-row Create Annotation on an already-noted issue skipped cleanly and showed
  `Annotation created`; batch Create Annotations (1) created the `annotations-active` agent note;
  Re-check refreshed to `3 active annotation(s)`; Apply Auto-Fixes (1) pruned the dangling edge
  (API returned `edges: []`), rescanned and updated the strip to
  `Blueprint · 2 issues · 2 steps · 0 callers`; Dismiss hid the info row (summary `1 issue`);
  Warnings tab filtered to `schema-empty`; Esc and backdrop click closed the modal; zero console
  errors. Screenshots captured for docked, popover, modal and detached states.
- Detached `?panel=assistant` at 1126px: left rail with TASKS / WATCHERS / BLUEPRINT STATE
  (2 steps · 0 callers, `loadWallet()`), sticker bar hidden, centered transcript/composer column.
- Final debug binary re-check (embedded stamp `f631a016968d71f7`): detached `?panel=assistant`
  at 1126px measured `.assistant-col` 698.1px = 62% of the 1126px panel with the 236px rail
  visible and the sticker bar `hidden`; docked panel at 519px showed header `Default` (no
  duplicate `project · project`) and the same flattened strip/composer/live strip; zero console
  errors.
- Header feedback fix (`f64ddd7f770caf1b`): left title is a static label (no click, no caret),
  duplicate `⋯` trigger removed, pill/popover radius changed from capsule/`xl` to 6px
  (`rounded-lg`); verified in the live browser tab (title `DIV`, no `Assistant options` button,
  computed radius `6px`); UI tests 230/230 and bundle rebuilt.
- Windows app built/installed from this revision: commit `fbc07b7` pushed to
  `feature/assistant-ui-upgrade`, `Desktop` workflow run `52166214203` succeeded
  (`publish=false`), `desktop-windows-x64` NSIS installer exited 0, `cli-windows-x64` installed
  with `scripts/install-windows-cli.sh`, WSL CLI updated from the matching release build, and
  the reinstalled `fnscope-desktop.exe` launched. `bash scripts/check-surfaces.sh` ->
  `SURFACES_OK` on `f64ddd7f770caf1b`.

## Decisions recorded under delegated authority

- GRILL `docs/features/assistant-ui-upgrade/GRILL-assistant-ui-upgrade.txt` (locked, no open
  questions); ADR `docs/decisions/0010-assistant-ui-upgrade.md`; contract §59.
- Auto-fix scope is limited to pruning dangling edges/relations; no invented inverse-relation
  bucket. Dismiss is session-local. Annotation target kind `project` added additively.

## Remaining user-only gates

- PR merge, release blessing and cleanup (the branch is committed and pushed only because the
  user asked to build and install the Windows app for this revision; no merge or release was
  performed).

## 2026-12-30 — status strip dedupe and icon-only status controls

- `LiveStatusStrip` keeps the live status, `Move to background`, and `CTRL B` only; the
  duplicated `invoke: {mode}` and Live Operator toggle were removed from the assistant panel.
  `AssistantPanel` and `App` no longer pass those props.
- `ProvenanceStrip` keeps `invoke: {mode}` in the bottom status bar and renders the Live
  Operator toggle as an icon-only `OperatorMark` button (`aria-label`, `aria-pressed`, active
  accent treatment); `SourceControlTrigger` is icon-only with its count in `aria-label`/`title`.
- Verification: `npm --prefix ui test` → 253 passed, 0 failed; `npm --prefix ui run check` →
  `UI_CHECK_OK (294 source files)`; `bash ui/build.sh` → assets rebuilt. Browser/Desktop surface
  verification recorded after surface rebuild.

## 2026-12-30 — assistant side rail bounds and enabled-only watchers

- `AssistantSideRail` now bounds Tasks (`max-h-[196px]`), Watchers (`max-h-[204px]`) and
  Blueprint State (`max-h-[212px]`); each card is a fixed-header flex column with a `RailScroll`
  internal scroller (hidden scrollbar, `scrollEdges` + scroll/resize/content updates, animated
  `ChevronUp`/`ChevronDown` hint shown only for the available direction and disabled under
  reduced motion). Blueprint keeps the `Inspect Blueprint` button shrink-0 outside the scroll
  area so it stays visible; the rail itself scrolls with a hidden scrollbar on short viewports.
- Watchers render only rows with `enabled === true` via `watcherRailSummary`, keep the
  `{enabled}/{total}` header count, show `No enabled watchers` when all are off, and show a
  clickable Eye hint (`{N} off · open Watchers to enable`) that calls `onOpenWatchers`.
- Gates run in the worktree (`fix/assistant-sidebar-bounds`):
  `npm --prefix ui test` → 254 passed, 0 failed (new
  `side rail helpers show enabled watchers only and hint scroll direction` test plus extended
  assistant UI upgrade source invariants); `npm --prefix ui run check` →
  `UI_CHECK_OK (295 source files)` after `bash ui/build.sh` rebuilt the tracked `ui/dist`
  assets; `bash scripts/check-culture.sh` → `CULTURE_OK`;
  `bash scripts/check-modularity.sh` → `MODULARITY_OK: scanned 770 files, 59 debt entries`.
- Browser screenshot evidence for the final stack build will be recorded by the orchestrator.

## 2027-01-01 — resizable assistant side rail (D-142)

- Source/unit coverage added in `ui/scripts/test-lib.mjs`: `clampResizableWidth` bounds and
  viewport-reserve cases (rail 200–420px, 280px reserve); `AssistantSideRail.tsx` preserves
  `data-assistant-rail`, `aria-label="Assistant side rail"`, `w-[236px]`, `data-rail-tasks`,
  `data-rail-subagents`, `data-rail-watchers`, `data-rail-blueprint` and wires
  `useAssistantRailWidth` + `AssistantRailResizer`; `AssistantRailResizer.tsx` carries
  `data-assistant-rail-resizer`, 236px default/reset, 200–420px bounds and the localStorage key;
  the shared hook covers pointer capture, ArrowLeft/ArrowRight, double-click reset and guarded
  persistence.
- Not yet run in this worktree: UI tests, `ui/build.sh`, `check-modularity.sh`,
  `check-culture.sh` and browser/desktop surface checks; orchestrator verifies them.

## 2027-01-01 — assistant nested scroll chaining

- Removed `overscroll-contain` from all Assistant thread/panel nested scrollers (`code.run`
  input/result/logs/raw JSON, thought detail, permission preview, terminal digest/tail, shell
  output/live tail, file diffs, orchestrator tool output, Live Operator parts/reply/HUD, Tasks
  sticker, session list and side rail) so wheel/trackpad scrolling chains to the parent thread
  by default; `BlueprintIssuesModal` body keeps containment as the documented modal-overlay
  exception.
- Focused source/render assertions added in `ui/scripts/test-lib.mjs`; audit found no wheel
  listeners, no scroll-handler `preventDefault`/`stopPropagation`, no thread/step focus trap
  (only the Blueprint Issues modal uses `useFocusTrap`) and no global overscroll rule in
  `ui/src/input.css` or shared viewers. Full gates/surface rebuild pending orchestrator.

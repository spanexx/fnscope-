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
| Surface gate | `bash scripts/check-surfaces.sh` | browser, WSL CLI and Windows CLI `PASS` on `f631a016968d71f7`; Tauri desktop `FAIL` (installed exe carried concurrent branch stamp `8f5043f08cd5fe50`; needs integrated/merged rebuild — user-only gate) |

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

## Decisions recorded under delegated authority

- GRILL `docs/features/assistant-ui-upgrade/GRILL-assistant-ui-upgrade.txt` (locked, no open
  questions); ADR `docs/decisions/0010-assistant-ui-upgrade.md`; contract §58.
- Auto-fix scope is limited to pruning dangling edges/relations; no invented inverse-relation
  bucket. Dismiss is session-local. Annotation target kind `project` added additively.

## Remaining user-only gates

- Commit, push, PR/merge (per `AGENTS.md` agents never commit or merge). The Windows CLI and
  Tauri desktop installs are rebuilt from merged CI artifacts; `scripts/check-surfaces.sh`
  reports those installed binaries stale until that workflow runs.

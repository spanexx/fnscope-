# VERIFY — persistent read-only watchers (Phase 4)

Pack: `watcher-orchestration`
Date: 2026-12-19
Worktree branch: `feature/watcher-orchestration` (stacked on `feature/session-tree-watchers`)
GRILL: `docs/features/watcher-orchestration/GRILL-watcher-orchestration.txt`
PRD-TRD: `docs/features/watcher-orchestration/PRD-TRD-watcher-orchestration.md`
Contract: `docs/contract/rust-api.md` §53

## Gates

| Gate | Result |
| --- | --- |
| `cargo fmt --all -- --check` | pass |
| `cargo test --workspace` | pass (`TESTS_EXIT:0`; server 336, parser 185, store 93, CLI 67, agent 59, core 50, model 31, enrich 12, doc 7) |
| `npm --prefix ui test` | pass (186 tests) |
| `npm --prefix ui run check` | `UI_CHECK_OK (179 source files)` |
| `bash ui/build.sh` | pass |
| `bash scripts/check-culture.sh` | `CULTURE_OK` |

## Store evidence (schema 27)

The store tests cover `watcher_profiles` round-trip, partial update, unknown-id error and
delete; `watcher_scope_state` enablement idempotency with the other fields kept; reset
clearing a populated row and creating a disabled missing one; `open_findings` upsert by
key (reopening), resolve idempotency, open-only newest-first listing with the watcher
filter; and `forget` removing scope state and findings while the global profile
survives.

## Server evidence

`verdicts_rank_errors_and_audit_mode_never_stages` proves the verdict rules:
- a warning yields `nudge` and a staged prompt containing the finding;
- an error yields `halt` regardless of other findings;
- `audit_only` keeps the verdict but stages nothing;
- a clean check yields `complete` with no prompt.

The routes are wired and compile: profiles CRUD, scoped list/enable, run and reset.
`run_manual_check` runs the zero-token checks (empty schema, dangling schema relation,
draft edge to an unknown target, unreviewed graph changes, active annotations), stores
findings, enables the watcher for the project and returns the staged prompt.

## UI evidence

`npm test` bundles `ui/src/assistant/watcher.ts` and covers verdict labels/tones, the
finding summary, staged prompt selection, mode labels and that mutating tools are not in
the read-only default. The AI Settings **Watchers** tab and the assistant supervisor
strip compile in the production bundle (`bash ui/build.sh`).

## Deviations (documented in GRILL)

- The manual check is deterministic in this item. An isolated persistent LLM watcher
  session needs a second engine session per project, which the current
  `assistant_sessions.scope_id UNIQUE` and `engine_sessions` key cannot express without
  the session-binding rework. The LLM wake, presence-aware countdown, auto-continue
  dispatch and multi-watcher veto are the next item (`WATCHERS-PLAN.md`).
- The read-only policy for that wake is plan mode plus limited access.

## Surface delivery

Desktop workflow run `50423566625` on the stack top (`feature/watcher-orchestration`)
completed `success` (all five package jobs; publish skipped). Installed from its
artifacts: WSL CLI (`cargo install`, `/api/health` `ui_hash: 1b3d58185e06e744` on
port 4310), Windows CLI (`scripts/install-windows-cli.sh`, stamp
`1b3d58185e06e744`), and the Tauri NSIS bundle over the per-user install; the
reopened desktop app reports `ui_hash: 1b3d58185e06e744`, `version: 0.19.0`,
`ok: true` on loopback port 62460. `bash scripts/check-surfaces.sh` ->
`SURFACES_OK: browser, WSL CLI, Windows CLI and Tauri desktop all carry UI sources
1b3d58185e06e744`. This delivery covers the whole stack (#63 -> #64 -> #66 -> #67).

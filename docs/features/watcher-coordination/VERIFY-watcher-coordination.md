# VERIFY — watcher coordination and liveness

Status: Implemented 2027-01-01 (schema 38); orchestrator full suite/surfaces
remain the final stack gate.

## Functional cases

- [x] Two watchers (`builtin-flow`, `builtin-planning`) both return a prompt for
      the same patch: one claim is scheduled; the other is recorded as `deduped`
      with the owner named (`part29::watcher_coordinator_dedupes_flow_and_planning_patch_prompt`).
- [x] Patch becomes `done` before countdown expiry: dispatch cancels with
      `satisfied` and no assistant turn starts
      (`part29::watcher_claim_is_skipped_when_patch_completed_before_dispatch`).
- [x] Changed plan/patch fingerprint classifies `Stale`; model freshness tests
      cover changed `updatedAt`, done patch and covered/missing goal areas
      (`watcher_intent_tests`).
- [x] A single project execution lease prevents two `dispatching|running` claims;
      wrong-generation completion/runner fencing is rejected; release allows the
      queued claim (`part29::watcher_claim_board_dedupes_fences_and_releases_project_lease`).
- [x] Same canonical intent proposed twice returns `Duplicate` while active;
      freeform normalized text dedupes by hash.
- [x] A `halt` verdict still drains project countdowns, marks active claims
      superseded and vetoes auto-continue (existing `part14` halt test).
- [x] `maxConsecutiveTurns`, disabled profile and human preemption still block or
      cancel dispatch with existing stop reasons (existing `part16` + `part15` tests).
- [x] Manual Run check and human chat still execute; manual run cancels its own
      pending countdown/claim and clears stop (`part15`).
- [x] Active claims expire on restart (`expire_all_active_watcher_claims` tested in
      `part29`; `AppState::new` records visible `expired` stops) and never replay.
- [x] Watcher scope rows include the active claim and new stop labels/tones render
      via the existing sidebar/sticker/session notices (`presentation.ts`, UI tests).

## Evidence collected

- `cargo test -p fnscope-model watcher_intent -- --test-threads=1` → 4 passed.
- `cargo test -p fnscope-server part29 -- --test-threads=1` → 3 passed after the
  route-helper extraction.
- Existing watcher filter (`cargo test -p fnscope-server watcher -- --test-threads=1`)
  → 55 passed, 0 failed after updating `part14` to use distinct `Keep A going` /
  `Keep B going` prompts (the old test deliberately queued two identical prompts;
  coordination now dedupes identical freeform prompts).
- Store suite (`cargo test -p fnscope-store`) → 128 passed, 0 failed (including the
  schema 38 version expectations).
- UI: `npm --prefix ui test` → 299 passed, 0 failed; `bash ui/build.sh`;
  `npm --prefix ui run check` → `UI_CHECK_OK (374 source files)`.
- Modularity: `bash scripts/check-modularity.sh` → `MODULARITY_OK: scanned 944 files,
  57 debt entries`; culture: `CULTURE_OK`; `cargo fmt --all -- --check` clean.
- Full workspace Rust suite, browser/CLI/Tauri surface install checks: pending final
  orchestrator integration gate.

## Unit/integration evidence

- Store/board: atomic claim-row operations, unique active-intent index, generation
  fencing, project lease, TTL/restart expiry.
- Model: canonical patch key from differently worded prompts, flow priority over
  planning, satisfied/stale freshness, freeform hash dedupe.
- Server: `part29` end-to-end wake/dedupe/stale-dispatch/board-route coverage.

## Gates

- `cargo fmt --all -- --check`
- Targeted Rust tests for model/store/server watcher modules
- `npm --prefix ui test`, `bash ui/build.sh`, `npm --prefix ui run check`
- `bash scripts/check-modularity.sh`, `bash scripts/check-culture.sh`
- `bash scripts/verify-local.sh` before push; install all four surfaces.

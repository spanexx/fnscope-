# VERIFY — assistant orchestrator kernel

Pack: `assistant-orchestrator-kernel`

## Baseline (before slice 1 edits)

- `git status` clean in `main` worktree; only user untracked files outside tracked paths.
- Existing assistant turns table schema 34, `TurnController` startup marked dangling turns
  `interrupted`; no waits/questions/subagent message/repl snapshot tables.

## Evidence log

### Slice 1 — foundation

Commands and outputs are appended as slices complete. Final local CI replica and browser evidence
must be recorded here; a passing unit test alone is not enough for UI/runtime claims.

### Slice 1 — foundation (PR #148, branch `feat/assistant-kernel`, commit `5acd91b`)

- `cargo test -p fnscope-store -- --test-threads=1` → **122 passed, 0 failed** (includes new
  `part21` journal/suspend/discard and wait/question/subagent/repl round trips).
- `cargo test -p fnscope-server agent::model::tests` → **15 passed** (prompt ordering updated).
- `cargo test -p fnscope-server prompt_assembler` → **2 passed**.
- `cargo test -p fnscope-server ...turn_info...` → **1 passed** (queue/interrupt policy).
- `bash scripts/check-culture.sh` → `CULTURE_OK`; `bash scripts/check-modularity.sh` →
  `MODULARITY_OK` after tightening model debt and splitting `turns_parts/lease.rs`.

### Slice 2 — waits & questions (branch `feat/assistant-waits`)

- `cargo test -p fnscope-server orchestrator_tools` → **2 passed** (wait persist/list/cancel;
  question persist + one-answer guard).
- `cargo test -p fnscope-server agent::waits` → **2 passed** (timer resolves; event ignores other
  names and resolves its own).
- `bash scripts/check-modularity.sh` → `MODULARITY_OK: scanned 814 files, 58 debt entries`
  (registry builder extracted to `agent/run/registry.rs`; `run/mod.rs` debt entry removed).

### Slice 3 — durable sub-agents & Code Mode REPL (branch `feat/assistant-subagents`)

- `cargo test -p fnscope-server agent::subagents` → **2 passed** (spawn/send/inspect/compact/close
  keeps one session and durable messages; dangling rows park as suspended).
- `cargo test -p fnscope-server code_mode_repl_keeps` → **1 passed** (helpers + variables survive
  across two `code.run` calls; `repl_snapshots` persisted with `base:40`).
- `cargo test -p fnscope-server agent::code_mode` → **29 passed, 0 failed** (all existing sandbox,
  permission, timeout, cancellation and SDK tests remain green after the persistent worker change).
- `bash scripts/check-culture.sh` → `CULTURE_OK`; `bash scripts/check-modularity.sh` →
  `MODULARITY_OK: scanned 819 files, 58 debt entries` (code_mode ceiling tightened 2592 → 2577).

### Slice 4 — chat scroll physics & orchestrator UI (branch `feat/assistant-chat-ui`)

- `npm --prefix ui test` → **269 passed, 0 failed** (scrollLockState lock/jump/alert assertions;
  source assertions for question options, suspended-turn card, wait strip, orchestrator tool card).
- `bash ui/build.sh` → rebuilt `ui/dist` (2,785,118 bytes total); `npm --prefix ui run check` →
  `UI_CHECK_OK (324 source files)`.
- `bash scripts/check-modularity.sh` → `MODULARITY_OK: scanned 821 files, 58 debt entries`.

### Surgical correction 1 — detached file editor loading (PR #152, `656d192`)

- `npm --prefix ui test` → **270 passed, 0 failed**; `UI_CHECK_OK (324 source files)`;
  `CULTURE_OK`; `MODULARITY_OK` (`App.tsx` debt tightened 3470 → 3466).
- Browser reproduction before fix: detached panel opening `app/reconciliation/run-daily-reconciliation.py`
  issued no `/file/content` request while duplicate panel SSE streams held the connection pool.

### Surgical correction 2 — Code run, Read/Grep, parallel tools, empty answer (branch `fix/code-run-tools`)

- `cargo fmt --all -- --check` clean; `cargo check -p fnscope-agent -p fnscope-server` finished clean.
- `cargo test -p fnscope-server read_file_accepts_start_and_end_line_ranges -- --nocapture` →
  **1 passed, 0 failed**.
- `npm --prefix ui test` → **271 passed, 0 failed** (detached SSE guard, Code run input/nested
  calls/result, small Grep preview default-open, Read range catalog/source assertions).
- `bash ui/build.sh` → rebuilt `ui/dist`; `npm --prefix ui run check` → `UI_CHECK_OK (328 source files)`.
- Modularity debt tightened: `controller/mod.rs` 905 → 851, `agentEvents.ts` 719 → 662,
  `streamFormat.ts` 852 → 791, `catalog.rs` 1043 → 1032; new sibling modules remain under 450 lines.
- CI fix + culture gate on `fix/code-run-tools` (`8dc0b90`, PR #153): clean-source bundle stamp
  rebuilt; `.githooks/pre-push` blocks pushes without a `verify-local.sh` stamp matching clean
  `HEAD^{tree}`; `scripts/verify-local.sh` mirrors CI Verify locally; `check-culture.sh` enforces
  the hook/docs; `LOCAL_VERIFY_OK tree=a335d91a…` and push accepted with
  `LOCAL_VERIFY_STAMP_OK`.

### Surgical corrections 3-5 — integrated top branch (`fix/runtime-ui`, local commits)

- `cargo fmt --all -- --check`, `cargo check`, targeted recovery/compaction/REPL/OpenCode/model/
  question tests and full `cargo test --workspace` are run by `scripts/verify-local.sh` on the
  integrated branch before any push.
- UI evidence from subagent worktrees: compaction UI 275 pass; composer/API operator 272 pass;
  stop-reason 274 pass; restart persistence 273 pass; each rebuilt `ui/dist`, passed
  `check-ui` and `check-modularity.sh`.
- Hub integration resolves `lib.rs`/`agent_sessions.rs`/UI conflict merges and re-runs
  `MODULARITY_OK` (875 files, 58 debt entries) before final surface install.

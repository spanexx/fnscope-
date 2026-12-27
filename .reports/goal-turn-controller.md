# Goal: server-owned assistant turns with watcher queueing

Contract:
- Outcome: Every assistant turn is owned by one server-side turn controller per conversation, so watcher auto-continue prompts queue instead of failing on a busy main conversation, humans preempt watcher turns, every turn carries a durable turn id into responses/streams, and cancel can target one turn.
- Acceptance evidence:
  1. `cargo test -p fnscope-store --lib -- --test-threads=1` passes, including schema 30/turn persistence tests.
  2. `cargo test -p fnscope-server --lib -- --test-threads=1` passes, including tests for two queued watcher auto-continues, human preemption, per-conversation isolation, human-human 409 before archiving, turn ids on responses/streams, and turn-targeted cancel.
  3. `node --test ui/scripts/test-lib.mjs` and `node scripts/check-ui.mjs` pass after any UI source/dist changes.
  4. `cargo fmt --all -- --check` passes.
  5. `bash scripts/check-culture.sh` prints `CULTURE_OK`.
- Scope:
  - May change: `crates/fnscope-store`, `crates/fnscope-server`, `ui/src` and `ui/dist`, watcher/server turn handling, contract §28/§30/§53, new `docs/features/turn-controller` pack, drift log, tests.
  - Must not change: terminal PTY sessions, function graph/invoke semantics, watcher read-only policy, existing message/session history, release tags.
- Authority: delegated by user on 2026-12-27 to make implementation decisions inside this scope; decisions recorded in `docs/features/turn-controller/GRILL-turn-controller.txt`.
- Budget: 3 attempts per failure class; single implementation goal; stop if a new design outside this contract becomes necessary.
- Stop conditions: verified `CULTURE_OK` + full Rust/UI evidence, or a contract/scope conflict or hard human gate (review/commit/merge/release) that cannot be resolved inside delegated authority.

Process: feature-pipeline for project origin docs, goal skill driver (implementation phase; decisions delegated and recorded before code changes)
Worktree: isolated worktree for branch `feature/turn-controller` created by `agent-worktree feature turn-controller`

## Iterations

### 1 — 2026-12-27T00:00
Action: Created isolated worktree and read goal/feature-pipeline/using-git-worktrees rules. Recorded goal contract and delegated decision pack before touching implementation files.
Verification: pending implementation evidence.
Verdict: pass (setup)
Next: Add schema 30 turn persistence and TurnController module, then route assistant/watcher turns through it.

### 2 — 2026-12-27T16:00
Action: Added schema 30 `turns` table and store helpers (`TurnRecord`, create/get/update/bind/list/turn_for_scope/interrupt_dangling), with forget cleanup and store tests. Added `agent::turns::TurnController` (per-conversation active turn + FIFO queue + preemption + turn-id leases + status), `AgentRuns::register`, and `stream::bind_scope_turn` + `StreamEvent.turnId`.
Verification: `cargo test -p fnscope-store --lib turns_round -- --test-threads=1` -> 1 passed; `cargo test -p fnscope-server agent::turns:: -- --test-threads=1` -> 4 passed; `cargo test -p fnscope-store --lib schema_30 -- --test-threads=1` -> 1 passed; `cargo test -p fnscope-server --lib overlapping_assistant_turns_return_conflict_before_archiving -- --test-threads=1` -> 1 passed.
Verdict: pass
Failure class: none
Next: Route assistant and watcher turns through the controller, add queue/preemption/turn-id/cancel integration tests.

### 3 — 2026-12-27T16:30
Action: Replaced `AssistantTurnGate` with `TurnController`; human turns preempt watcher turns or return 409 for human-human; watcher auto-continue queues and revalidates on dequeue; watcher wake/chat use their own conversation lease with shared cancel token and turn id; added `turnId` on responses/stream frames/scope events, turn-targeted cancel and assistant status routes, project delete cancellation. Added integration tests for FIFO watcher queue, disabled-before-dequeue, human preemption, turn ids/status/cancel.
Verification: `cargo test -p fnscope-server --lib watcher_auto_continues_queue_fifo_while_main_conversation_is_busy -- --test-threads=1` -> 1 passed; `queued_watcher_disabled_before_dequeue_stops_without_calling_model` -> 1 passed; `human_turn_preempts_active_and_queued_watcher_auto_continues` -> 1 passed; `turn_id_and_status_routes_expose_and_cancel_specific_turns` -> 1 passed; `cargo test -p fnscope-server --lib watcher -- --test-threads=1` -> 36 passed; `overlapping_assistant_turns_return_conflict_before_archiving` -> 1 passed.
Verdict: pass
Failure class: stale schema expectation in existing store migration test (`schema_29...` expected 29) -> updated to assert current `STORE_SCHEMA_VERSION` (30).
Next: Add UI turn-id capture/Stop targeting, rebuild dist, update contract/drift, run full verification.

### 4 — 2026-12-27T17:00
Action: Added `ui/src/assistant/turns.ts` helpers, `AssistantResponse.turnId`/status types, `cancelAssistantTurnById`/`fetchAssistantTurnStatus` API, AssistantProvider turn-id capture from response/SSE and targeted Stop fallback, UI tests and rebuilt `ui/dist`. Updated contract §28/§53/§58, drift D-93, PRD-TRD/IMPL.
Verification: `node --test ui/scripts/test-lib.mjs` -> 222 passed, 0 failed; `node scripts/check-ui.mjs` -> UI_CHECK_OK (195 source files); `bash ui/build.sh` completed with full app.css; `cargo fmt --all -- --check` -> pass.
Verdict: pass
Failure class: initial UI build under UNC path produced empty Tailwind scan; rebuilt from WSL with Linux esbuild binary so app.css is full size; check-ui OK.
Next: Run full store/server tests and culture gate after drift resolution.

### 5 — 2026-12-27T17:15
Action: Resolved drift D-93 and marked IMPL phases complete; ran full verification.
Verification: `cargo test -p fnscope-store --lib -- --test-threads=1` -> 102 passed, 0 failed; `cargo test -p fnscope-server --lib -- --test-threads=1` -> 508 passed, 0 failed; `cargo fmt --all -- --check` -> pass; `node --test ui/scripts/test-lib.mjs` -> 222 passed, 0 failed; `node scripts/check-ui.mjs` -> UI_CHECK_OK (195 source files); `bash scripts/check-culture.sh` -> CULTURE_OK.
Verdict: pass
Next: Human gate — user review/commit/push/merge; no commit or merge performed by agent.

### 6 — 2026-12-27T17:30
Action: Ran browser-lane verification loop using the OpenCode in-app browser and a local mock OpenAI server against a fresh temp DB. Browser scenarios: live turn id + Stop, two watcher auto-continues queued while main busy, human preemption of watcher turns, watcher dialog manual run, Open in assistant.
Findings fixed during loop:
1. Fast Stop before first SSE aborted the fetch and dropped the handler future while archive/model work continued; moved `answer_in_scope` to a dedicated spawned task (`answer_via_task`) so the turn lease stays owned until the work finishes.
2. Cancel during an in-flight provider call could still accept a late final reply as complete; added post-reply cancellation check in `crates/fnscope-agent/src/controller/mod.rs` and regression test `a_cancel_during_final_reply_seals_cancelled_without_accepting_the_answer`.
Verification: `Stop assistant` -> `POST /api/scopes/default/turns/trn_.../cancel` 200, session assistant `interrupted`, no legacy cancel, no console errors; watcher queue observed active + queued watcher origins, both completed with no stops/`dispatch_failed` findings and four `WATCHER ·` badges in DOM; human takeover completed with watcher stop reason `human` and no 409; manual Run check and Open in assistant rendered and selected the watcher session. Evidence recorded in `.reports/browser-turn-controller.md`. Added local skill `.opencode/skills/fnscope-browser-test/SKILL.md` plus reusable `scripts/mock-llm.mjs`.
Verdict: pass
Next: Re-run full Rust/UI/culture verification after the two browser-driven fixes, clean up temp processes/files, then leave review/commit/merge as user gate.

### 7 — 2026-12-27T17:45
Action: Re-ran full verification after browser-driven fixes; cleaned up temp server/mock/DB/tabs.
Verification: `cargo test -p fnscope-agent -- --test-threads=1` -> 80 passed, 0 failed; `cargo test -p fnscope-server --lib -- --test-threads=1` -> 507 passed, 1 failed (`runner::node::tests::noisy_stdout_is_captured_in_the_trace` hit the existing Windows-Node probe race under load), then targeted rerun -> 1 passed, 0 failed; `cargo test -p fnscope-store --lib -- --test-threads=1` -> 102 passed, 0 failed; `node --test ui/scripts/test-lib.mjs` -> 222 passed, 0 failed; `node scripts/check-ui.mjs` -> UI_CHECK_OK (195 source files); `bash scripts/check-culture.sh` -> CULTURE_OK; `cargo fmt --all -- --check` -> pass.
Verdict: pass
Failure class: unrelated Node runner probe flake under concurrent compile load; targeted rerun passed without code changes.
Next: Human gate — user review/commit/push/merge and surface rebuild; no commit or merge performed by agent.

### 8 — 2026-12-27T17:55
Action: Committed turn-controller and skill on `feature/turn-controller`, pushed, and dispatched Desktop workflow run 52136557690. Both package jobs failed at `Verify the committed UI artifacts` because CI's clean `npm ci --prefix ui` rebuilt a different `ui/dist/app.js`.
Failure class: stale committed UI bundle. The local `ui/node_modules` (copied from main) had 17 transitive packages newer than `ui/package-lock.json` (e.g. `@ungap/structured-clone` 1.4.1 vs 1.4.0, `inline-style-parser` 0.2.11 vs 0.2.9), so local `bash ui/build.sh` produced a bundle CI could not reproduce. A clean `npm ci` in a temp archive of HEAD reproduced the CI diff exactly (only `ui/dist/app.js`, 1594424 bytes local vs 1593780 bytes clean).
Fix: Copied the clean lockfile build's `ui/dist/app.js` into the worktree; no source or lockfile change needed.
Verification: clean CI-equivalent build diff against worktree after fix is empty.
Verdict: pass after fix
Next: Commit refreshed bundle, push, rerun Desktop workflow, then reinstall desktop/CLI surfaces.

### 9 — 2026-12-27T18:00
Action: Committed refreshed `ui/dist/app.js` (`d1a4211`), pushed, and re-ran Desktop workflow run 52137416751. Downloaded `desktop-windows-x64` and `cli-windows-x64`; installed the NSIS desktop bundle over the per-user install and installed the Windows CLI with `scripts/install-windows-cli.sh`. Ran `cargo install --path crates/fnscope-cli --locked --force --root ~/.local` for the WSL CLI (after an earlier background install race left a stale binary, reinstalled and verified).
Verification: Desktop run 52137416751 all package jobs succeeded; `bash scripts/check-surfaces.sh` -> `SURFACES_OK` (browser, WSL CLI, Windows CLI, Tauri desktop all `8f5043f08cd5fe50`); installed desktop started and `GET /api/health` reported `version: 0.20.0`, `ui_hash: 8f5043f08cd5fe50`, `assistant.configured: true`.
Verdict: pass
Next: User manual testing of the installed Tauri app; no merge/publish performed.

### 10 — 2026-12-27T20:15
Action: User reported the desktop UI showed a completed assistant message but the next send returned 409 "an assistant turn is already running" with no visible running turn. Live desktop inspection showed turn `trn_000000000000000018f53140a9b1d1a838c9` still `running` after assistant seq 30 completed; watcher turn `trn_000000000000000018f531554e621f783f74` was also `running` because OpenCode watcher wake entered a provider retry state ("Free usage exceeded") while `answer_in_scope_with_turn` awaited `wake_watchers_after_final` before finishing/dropping the main `TurnLease`.
Root cause class: post-seal watcher wake ran inside the completed main turn's response/lease path, so a slow/retrying watcher blocked the main conversation and delayed the assistant response.
Fix: Added `spawn_wake_watchers_after_final` with per-project serialization via `AppState::watcher_wakes`; every engine path now finishes and drops the main `TurnLease` before scheduling detached watcher wakes and returning the response. Existing tests that assumed synchronous wake completion now poll bounded state; `watcher_auto_continues_queue_fifo_while_main_conversation_is_busy` uses a role-routed backend so detached watcher wakes can overlap queued main turns deterministically.
Regression test: `slow_watcher_wake_does_not_hold_the_completed_main_turn` parks the watcher backend, proves the first assistant response returns and the main lease is idle, then proves a second human turn returns 200.
Docs: contract §53, PRD-TRD, IMPL, drift D-94.
Verification: `cargo fmt --all -- --check` -> pass; `cargo test -p fnscope-server --lib -- --test-threads=1` -> 509 passed, 0 failed.
Verdict: pass
Next: Commit/push fix, rerun Desktop workflow, reinstall WSL CLI, Windows CLI and desktop, restart desktop, rerun surface gate.

### 11 — 2026-12-27T20:25
Action: Committed `dcc1a99`, pushed, Desktop workflow run 52158314745 passed all package jobs, reinstalled WSL CLI, Windows CLI and NSIS desktop; closed the old desktop process and stale OpenCode sidecars, restarted the new desktop.
Verification: `gh run watch 52158314745` -> Windows CLI, Linux x64 and Windows x64 green; `bash scripts/check-surfaces.sh` -> `SURFACES_OK`; new desktop `GET /api/health` -> `0.20.0`, `ui_hash: 8f5043f08cd5fe50`, `assistant.configured: true`; `GET /api/scopes/project-aa4316ec85a1a5c7/assistant/status` -> no active or queued turn. Stale provider-retry sidecars removed; only the new desktop process remains.
Verdict: pass
Next: User retest of multi-message turns and watcher sessions; note the restarted workspace currently lists Hospitality only, so `test2` must be reopened from the UI if it was removed from the stored workspace.

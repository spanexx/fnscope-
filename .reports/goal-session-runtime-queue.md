# Goal: isolated session runtime with queued and steered human messages

Contract:
- Outcome: One server-owned Session module owns session identity, pending input inbox, turn admission/cancel, transcript/scopes hydration and stream notifications; the assistant UI can send more than one message while a turn is active, see a pending queue tray, steer or remove pending messages, and queued messages auto-run FIFO with partial stop output preserved.
- Acceptance evidence:
  1. `cargo test -p fnscope-store --lib -- --test-threads=1` passes, including schema 31 `session_inbox` CRUD/cascade tests.
  2. `cargo test -p fnscope-agent -- --test-threads=1` passes, including partial-output cancellation tests.
  3. `cargo test -p fnscope-server --lib -- --test-threads=1` passes, including session inbox admission/FIFO/steer/cancel/restart and existing route tests.
  4. `node --test ui/scripts/test-lib.mjs` and `node ui/scripts/check-ui.mjs` pass, including pending-input hydration and queue/steer API tests.
  5. `cargo fmt --all -- --check` passes and `bash scripts/check-culture.sh` prints `CULTURE_OK`.
  6. Browser lane against a fresh temp DB and mock model proves: send while active queues a visible pending card, second pending queues FIFO, remove cancels it without a model call, Steer cancels the active turn at its next boundary while keeping partial output and runs the steered message next, queued messages auto-run after idle, pending rows survive reload, console errors are clean and cancel/queue requests return 200.
- Scope:
  - May change: `crates/fnscope-store`, `crates/fnscope-server` (new `session` module + routes + stream inbox frames), `crates/fnscope-agent` only if needed for cancellation/steering, `ui/src/assistant`, `ui/src/api.ts`, `ui/src/lib/types.ts`, `ui/dist`, `docs/contract`, `docs/drift`, new `docs/features/session-runtime`, existing `docs/features/assistant-message-queue/README.md` pointer, tests.
  - Must not change: terminal PTY sessions, function graph/invoke semantics, watcher read-only policy, existing archived message history, release tags.
- Authority: delegated by user on 2026-12-27 to make implementation decisions inside this scope; decisions recorded in `docs/features/session-runtime/GRILL-session-runtime.txt`. Human review/merge/install remain user gates (no explicit waiver).
- Budget: 3 attempts per failure class; one goal; stop if a new design leaves this scope.
- Stop conditions: verified acceptance evidence recorded above, or a contract/scope conflict or hard human gate.

Process: goal skill + feature-pipeline docs; OpenCode V2 Session/Inbox/RunCoordinator as reference (`anomalyco/opencode` dev branch: `specs/v2/session.md`, `packages/core/src/session/inbox.ts`, `session/session.ts`, `run-coordinator.ts`).
Worktree: isolated git worktree for branch `feature/session-runtime-queue`, stacked on `fix/stop-preserve-output-revert`.

## Iterations

### 1 — 2026-12-27T22:00
Action: Locked goal contract and feature decisions; created isolated worktree; researched OpenCode's durable inbox/queue/steer/run-coordinator design.
Verification: pending implementation evidence.
Verdict: pass (setup)
Next: Add schema 31 `session_inbox` store helpers/tests, then server `session` module and routes.

### 2 — 2026-12-27T22:50
Action: Implemented schema 31 `session_inbox`, server `session` module (routes/runtime/snapshot/pump), inbox stream frames, UI pending queue strip/composer queueing, and targeted tests.
Verification: `cargo fmt --all -- --check`; `cargo check -p fnscope-server --tests`; `cargo test -p fnscope-store --lib -- --test-threads=1` (103 passed); `cargo test -p fnscope-agent -- --test-threads=1` (80 passed); `cargo test -p fnscope-server --lib -- --test-threads=1` (513 passed); `node --test ui/scripts/test-lib.mjs`; `node ui/scripts/check-ui.mjs` (`UI_CHECK_OK`); `bash ui/build.sh`.
Verdict: pass (automated checks)

### Browser-lane hard known checks (before browser run)
- HKC1: While the first human turn is active, sending another prompt from the composer queues it without blocking typing; a visible pending card shows text and `Queued`.
- HKC2: A second busy send queues FIFO after the first pending row (`pending[0]`, `pending[1]` seq order; UI order matches).
- HKC3: Remove on a pending card deletes it via `POST /api/scopes/default/assistant/inbox/{id}/cancel` (200) and makes no model call for it.
- HKC4: Steer on a pending card switches delivery to `steer` via `.../steer` (200), cancels the active human turn at the next safe boundary while keeping its partial output, and runs the steered prompt next; card shows `Steering`.
- HKC5: Busy follow-up inputs eventually auto-run FIFO after active turns become idle, with durable archived user/assistant messages.
- HKC6: Pending rows hydrate from `GET /api/scopes/default/assistant/session` (`pending`) after a browser reload and remain actionable.
- HKC7: `/assistant/status` and inbox routes reflect active/pending state consistently; no unintended legacy `/assistant/cancel` call; queue/steer/cancel requests return 200.
- HKC8: Browser console errors are clean for the fresh tab; no unrelated transcript/history regressions.

### 3 — 2026-12-27T23:05
Action: Browser lane found two real issues: (1) `AssistantProvider.ask` read `reply` before its declaration after queueing refactor (`ReferenceError: Cannot access 'da' before initialization` on Send), fixed by moving `const reply = replyTo` before payload construction and rebuilding UI + binary (embedded UI). (2) Built-in SSE provider read blocked without observing `CancelToken`, so Steer updated delivery to `steer` but left the active turn running until the mock response completed; added cancellable backend streaming methods, token checks per SSE frame, cancelled-usage guard, and `FenceModel` worker-thread cancellation returning partial streamed deltas promptly while non-streaming backends still finish their call (test `fence_model_streaming_cancel_returns_partial_delta_without_waiting_for_provider` passes; existing steering test passes).
Verification:
- Fresh browser tab, fresh temp DB, loopback mock with 120s stalled partial stream: sent `SLOW_STEER`, saw partial output; queued `Queued A` then `Change direction`; UI strip showed `Queued` rows; removed a pending row via UI (`POST .../cancel` 200, no model call); reloaded tab and pending rows rehydrated; clicked `Steer` on seq 2: `POST .../steer` 200, active turn sealed `interrupted` with exact `"Partial thought before steer. "`, `"Steered answer."` ran next, `"Queued A done."` auto-ran after; `/assistant/status` idle, `/assistant/inbox` empty; no legacy `/assistant/cancel`; console errors `[]`.
- Separate `SLOW_HOLD` + queued B/C run: transcript archived B and C FIFO and both auto-ran without manual action; console errors `[]`.
- `check-ui` passed before latest Rust-only edits; UI source unchanged since last build; binary rebuilt after Rust streaming fix.
Verdict: pass (browser HKCs)
Next: fmt, full crate/UI/culture checks, cleanup temp browser lane and ledger final entry, then commit/push/PR stacked on PR #81 without merging or installing.

### 4 — 2026-12-27T23:25
Action: Final gates and cleanup. Fixed `check-culture.sh` absolute-path report line in the goal ledger; removed temp browser-lane scripts/DB/logs and generated fixture `.agents`; stopped only processes started for the lane (ports 4318/4397).
Verification: `cargo fmt --all -- --check` pass; `cargo test -p fnscope-store --lib -- --test-threads=1` 103 passed; `cargo test -p fnscope-agent -- --test-threads=1` 80 passed (+doc tests); `cargo test -p fnscope-server --lib -- --test-threads=1` 514 passed; `node --test ui/scripts/test-lib.mjs` 223 passed; `node ui/scripts/check-ui.mjs` `UI_CHECK_OK`; `bash scripts/check-culture.sh` `CULTURE_OK`.
Verdict: pass (all automated gates; browser lane evidence in iteration 3)
Next: commit exact paths on `feature/session-runtime-queue`, push, open PR stacked on PR #81, stop at human review/merge/install gate.

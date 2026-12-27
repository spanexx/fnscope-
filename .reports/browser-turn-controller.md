# Browser verification — turn-controller

Worktree: `feature/turn-controller` (isolated agent worktree)
Browser: OpenCode in-app browser (`tools.browser`, Chromium 158)
Server: `target/debug/fnscope open tests/fixtures/sample_app --db <temp>/test.db --host 0.0.0.0 --port 4315 --no-watch`
Backend: local OpenAI-compatible mock on loopback (`scripts/mock-llm.mjs` pattern from the local browser-test skill)

## Scenarios and results

### 1. Human turn, live turn id and turn-targeted Stop

- Sent `SLOW_STOP browser stop final`; waited for the first live frame and
  `/api/scopes/default/assistant/status` showed an active human turn with
  `id = trn_...` and `ownerKind = human`.
- Clicked `Stop assistant`. Network log showed
  `POST /api/scopes/default/turns/trn_.../cancel` -> HTTP 200.
- No legacy `/assistant/cancel` request was made.
- After the provider call finished, `/api/assistant/session` showed the
  assistant placeholder as `status = interrupted` with empty content, and the
  status route had no active turn.
- Console errors: none.

**Finding fixed during the loop:** the first Stop attempt clicked before the
first SSE frame, so the UI used the legacy cancel route and aborting the fetch
let the handler future drop while its archive/model task continued, leaving an
unbound turn row and a streaming assistant placeholder. Fixed by running
`answer_in_scope` on its own server task (`answer_via_task`) so the turn lease
stays owned until the blocking work finishes; verified by the rerun above.

**Second finding fixed during the loop:** cancelling while the mock provider was
still sleeping returned a late final reply that the agent controller accepted as
`complete`. Added a post-model cancellation check in
`crates/fnscope-agent/src/controller/mod.rs` plus regression test
`a_cancel_during_final_reply_seals_cancelled_without_accepting_the_answer`;
rerun showed `interrupted`.

### 2. Two watcher auto-continues while main is busy

- Created and enabled two builtin `auto_continue` watchers through the browser
  API (`POST /api/watchers`, `POST /api/scopes/default/watchers/<id>/enable`).
- Sent `start watcher cycle`.
- Observed status: active turn with `ownerKey = watcher`, `origin = watcher:<id>`,
  and one queued turn with the other watcher origin.
- Both queued autos completed; session messages had both watcher-origin prompts
  and replies (`seq 5..8`) with origins preserved.
- `/api/scopes/default/watchers`: both rows had `stop = null`, no
  `dispatch_failed` finding.
- DOM showed four `WATCHER · WATCHER ...` badges and both watcher replies.
- Console errors: none.

### 3. Human preempts active + queued watcher auto-continues

- Reset mock budget to one continue and triggered `start preempt cycle`.
- Waited until status showed the active watcher turn (`origin = watcher:...`),
  then sent `human takeover now`; the server returned 200 (no 409).
- Session showed the watcher turn's user prompt, an `interrupted` watcher
  assistant row, then the human turn and `Human takeover completed.` complete.
- Watcher row for the active watcher had stop `{reason: "human", message:
  "Stopped: the human sent a turn."}`; the other watcher had no stop.
- No `already running for this session` error rendered; console errors: none.

### 4. Watcher workspace and manual run

- Opened Watchers from the sticker; dialog rendered two profiles, the human
  stop notice, structured verdict cards (verdict badge, rationale, next prompt
  with Stage, findings), and transcript.
- Clicked `Run check`: `[data-watcher-last-run]` rendered
  `COMPLETE / LAST MANUAL RUN` with the mock rationale.
- Clicked `Open in assistant`: dialog closed and the assistant panel selected
  the mapped watcher session (`[data-watcher-session-transcript]` visible,
  `[data-session-viewer] = fs_...`).
- Console errors: none.

## Automated checks after fixes

- `cargo test -p fnscope-agent -- --test-threads=1` (recorded in goal ledger)
- `cargo test -p fnscope-server --lib -- --test-threads=1`
- `cargo test -p fnscope-store --lib -- --test-threads=1`
- `node --test ui/scripts/test-lib.mjs`
- `node scripts/check-ui.mjs`
- `bash scripts/check-culture.sh`

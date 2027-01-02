---
name: fnscope browser test loop
description: Fast fnscope verification loop using the browser lane, a local mock OpenAI endpoint, and OpenCode/Chrome browser automation before rebuilding desktop installers.
---

# fnscope Browser Test Loop

Use this skill after changes under `ui/`, `crates/`, watcher/assistant routes,
or the turn controller. It is also the mandatory runtime lane in every
`recursive-improvement` wave (`/.agents/skills/recursive-improvement/SKILL.md`):
the browser evidence feeds the independent critics and must be rerun after
fixes before the next stacked slice. The browser lane builds and starts in
seconds; desktop and CLI reinstall comes later, after the behavior is proven in
a real browser.

## Inputs to lock first

1. Read `AGENTS.md`, the feature pack `GRILL`, `PRD-TRD`, and `IMPL`, and
   `docs/contract/rust-api.md` for the change.
2. Extract the **HKCs** — the hard, known checks from the locked spec — plus the
   associated automated tests. Write the checklist in the goal/report before
   testing:
   - API/server behaviors and edge cases,
   - UI states and selectors,
   - console/network cleanliness,
   - unrelated regressions named by the feature docs.
3. Work only inside an isolated worktree (`agent-worktree`), never on `main`.

## Build and start the browser lane

Use the worktree path as `<worktree>` and a temp directory outside the repo as
`<tmp>` (for example `mktemp -d` in WSL or `$env:TEMP\fnscope-browser-<slug>`).

1. Build UI and server:

   ```bash
   bash ui/build.sh
   cargo build -p fnscope
   ```

2. Create `<tmp>/ai.json` with a loopback OpenAI-compatible endpoint:

   ```json
   {
     "baseUrl": "http://127.0.0.1:4399/v1",
     "model": "mock-model",
     "modelSource": "provider",
     "enrichScans": false,
     "tokenCeiling": 200000,
     "compactionMode": "deterministic",
     "agentRuntime": "builtin",
     "toolMode": "mcp"
   }
   ```

3. Copy or adapt `scripts/mock-llm.mjs` beside it and create two tiny runner
   scripts in `<tmp>` (avoid quoting large WSL commands through
   `Start-Process`):

   ```bash
   # mock-run.sh
   cd <tmp>
   echo $$ > mock.pid
   exec node mock-llm.mjs
   ```

   ```bash
   # server-run.sh
   cp -R <worktree>/tests/fixtures/sample_app <tmp>/sample_app
   cd <worktree>
   echo $$ > <tmp>/server.pid
   export FNSCOPE_NO_OPEN=1
   export FNSCOPE_AI_CONFIG=<tmp>/ai.json
   exec ./target/debug/fnscope open <tmp>/sample_app \
     --db <tmp>/test.db --host 0.0.0.0 --port 4315 --no-watch \
     > <tmp>/server.log 2>&1
   ```

   Always open a scratch copy of the fixture, never the tracked
   `tests/fixtures/sample_app`, so test runs leave the fixture tree clean.

4. Start each detached, then verify ports separately (bounded waits, no
   server-and-test in one command):

   ```powershell
   Start-Process wsl.exe -ArgumentList @('-d','Debian','--exec','bash','<tmp>/mock-run.sh') -WindowStyle Hidden
   Start-Process wsl.exe -ArgumentList @('-d','Debian','--exec','bash','<tmp>/server-run.sh') -WindowStyle Hidden
   Invoke-RestMethod http://127.0.0.1:4399/health
   Invoke-RestMethod http://127.0.0.1:4315/api/health
   ```

   `http://127.0.0.1:4315` is reachable from the Windows browser even when the
   server runs in WSL. Use a fresh `<tmp>/test.db` per run unless testing reload.

5. Reset the mock between scenarios via `POST http://127.0.0.1:4399/control`
   (the script supports `watcherContinueBudget`, `watcherDelayMs`,
   `watcherAutoDelayMs`, `slowStopDelayMs`, `takeoverDelayMs`,
   `defaultDelayMs`, `resetCalls`).

## Browser automation

Use the OpenCode in-app browser through Code Mode (`tools.browser.*`) or Chrome
when the in-app browser is unavailable. Always pass the explicit `tabID`; open
a fresh tab or close the old one so console errors from an earlier document do
not pollute the new run.

Useful fnscope selectors and APIs:

- open assistant: `[aria-label="Assistant"]`
- composer: `textarea` (`[aria-label="Ask about ..."]` / `[aria-label="Ask the ..."]`)
- Stop button: `[aria-label="Stop assistant"]`
- watcher sticker: `[aria-label="Open Watchers"]`
- watcher dialog: `[data-watcher-dialog]`, `[data-watcher-row="<id>"]`
- manual run result: `[data-watcher-last-run]`
- opened assistant session: `[data-session-viewer]`, `[data-watcher-session-transcript]`
- `GET /api/health`
- `GET /api/scopes/<scope>/assistant/status`
- `GET /api/assistant/session?scopeId=<canonical root>`
- `POST /api/scopes/<scope>/turns/<turn id>/cancel`
- `GET /api/scopes/<scope>/watchers`, `GET /api/scopes/<scope>/findings`
- `POST /api/watchers`, `POST /api/scopes/<scope>/watchers/<id>/enable`

The mock's conventions:

- `SLOW_STOP` prompt → delayed final reply (tests Stop/turn cancel).
- `start watcher cycle` with `watcherContinueBudget` set → two auto-continue
  watcher turns; use the second watcher's slow delay to observe active + queued.
- `start preempt cycle` + `human takeover now` → human preemption of an active
  watcher auto-continue.

For each scenario assert **all four**:

1. DOM state (`snapshot`/`evaluate` text and selectors),
2. server API state (`assistant/status`, session messages, watcher stops/findings),
3. network behavior (turn-targeted cancel URL, no unintended legacy cancel, POST
   status codes),
4. `browser.console({ level: 'error' })` is clean for the fresh tab.

Do not treat a screenshot or a single green API call as proof.

## Finding → fix → retry loop

1. Run the associated automated checks first as a baseline:
   - targeted Rust tests for touched crates,
   - `node --test ui/scripts/test-lib.mjs`,
   - `node scripts/check-ui.mjs`.
2. Run the browser scenarios. On any failure:
   - capture exact DOM/API/network/console evidence,
   - classify the failure (code bug, stale build, mock/config problem, test bug),
   - record it in the goal ledger/report before changing approach,
   - make the smallest fix in the worktree,
   - add or extend a regression test when the bug is in product code,
   - rebuild (`bash ui/build.sh` when `ui/` changed; `cargo build -p fnscope`
     for Rust changes),
   - restart the server with a fresh DB (or reload intentionally for persistence
     checks),
   - re-run the failing browser scenario and affected tests.
3. Never weaken, skip, delete, or rewrite a test to get green.
4. Repeat until every HKC and related regression pass in the browser, then run
   the full project gates, `bash scripts/check-culture.sh`, and only then the
   surface rebuild/install flow from `docs/workflows/surface-checklist.md`.

## Cleanup

Stop only the processes you started (read their pid files and kill those PIDs),
close browser tabs you opened, remove `<tmp>` logs/DB/mock files, and confirm no
new scratch files remain in the worktree. Record the commands, results, found
bugs, fixes, and remaining user gates in the goal ledger/report in plain
English.

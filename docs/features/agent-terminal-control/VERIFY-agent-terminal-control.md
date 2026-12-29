# VERIFY — agent terminal control and live visibility

Date: 2026-12-29. Worktree: `feat/agent-terminal-control` (isolated worktree; no commit per
`AGENTS.md`).

## Automated gates

- `cargo fmt --all -- --check` -> `FMT_OK`.
- `cargo test --workspace -- --test-threads=1` -> **1,158 passed, 0 failed, 0 ignored**
  across all crates plus doctests. `cargo test -p fnscope-server --lib -- --test-threads=1`
  -> **562 passed, 0 failed** (includes 7 terminal tool tests, OpenCode permission config
  tests, guidance and Code Mode budget tests).
- `cargo test -p fnscope-agent --lib controller::labels -- --test-threads=1` -> **1 passed**
  (`terminal_send_preview_reads_the_catalog_input_field`).
- `node --test ui/scripts/test-lib.mjs` (Windows lane) -> **249 passed, 0 failed**
  (includes `live shell matcher binds a shell row to the newest live agent session`).
- `node ui/scripts/check-ui.mjs --source` -> `UI_CHECK_OK (272 source files, source only)`.
- `bash ui/build.sh` (Windows Git Bash lane; WSL `node_modules` are win32 builds) -> bundle
  built and stamped.
- `bash scripts/check-modularity.sh` -> `MODULARITY_OK: scanned 707 files, 59 debt entries
  (hard cap 450 lines)`; `ui/src/terminal/Terminal.tsx` ceiling tightened 1337 -> 1252.
- `bash scripts/check-culture.sh` -> `CULTURE_OK` (final re-run after docs/ledger edits).

## Browser lane (fresh DB + mock LLM, builtin/MCP)

Server binary built from this worktree, DB under WSL `/tmp` (native filesystem; drvfs/WAL
was unreliable for a fresh DB), mock OpenAI endpoint on 4399, browser server on 4315.

1. **Foreground live tail.** Prompt `TERMINAL_FOREGROUND` (mock: `tools.discover` then
   `terminal.run` `for i in 1..8; echo live-$i; sleep 1`). While working, DOM showed
   `[data-shell-live-output]` with `live-1..live-4`, `[data-shell-live-block]` =
   `term-3-...`, and `[data-shell-live-open]` "Open in terminal". Screenshot captured the
   working row with live lines, Running timer and open scope. After 8.2 s the row switched
   to `done` with `Open in terminal`; session exited 0.
2. **Background + read + Ctrl+C.** Prompt `TERMINAL_BACKGROUND` (mock: discover then
   `terminal.run { background: true }` with a 12-step loop, then `terminal.read { lines: 10 }`,
   then `terminal.send { input: "\u0003" }`, then final reply). Turn finished in 1.75 s:
   shell row showed `Running` pill + `Open in terminal`; `Read` row `0.1s · 1 line`;
   `Shell send` row `0.5s`; agent session exited with code 1 after interrupt.
3. **Dock live merge + selected tab stays.** With the terminal dock already open on the
   user's `bash` tab, a new prompt (`TERMINAL_STAY`, background 20-step loop + read, no
   stop) showed the new agent tab appear in the tab strip while the dock stayed open, with
   the user's bash tab still selected (no focus steal). Clicking the new agent tab showed
   live xterm output (`stay-8..stay-16`) and assistant row `Running` pill. Screenshot
   captured both states. Session deleted via `DELETE /api/terminal/sessions/{id}`.
4. **Console/network.** Fresh-tab console errors: `[]`. `/ui-ack` requests: 200 in 48-73 ms;
   `/output` fetches 4-68 ms. Earlier round with hidden PTY SSE streams open caused `/output`
   to stall 13.2 s and UI-ack to 404 after the 6 s tool timeout; gating hidden-tab streams
   in `PtyTerminal.tsx` fixed the connection-pool starvation, re-verified in rounds 2-4.

## Surface checklist

Browser bundle in the worktree was rebuilt and proven. WSL CLI / Windows CLI / installed
Tauri desktop app were **not** reinstalled: `AGENTS.md` forbids agent commits/merges and
requires human/orchestrator gates for commits, PRs, release artifacts and installs. They
remain a human gate; the installed surfaces are stale until rebuilt and installed.

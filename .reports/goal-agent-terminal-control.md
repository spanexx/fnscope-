# Goal: assistant has real, visible control of the shared terminal

Date: 2026-12-29. Model: current session model; all work in worktree
`../fnscope-worktrees/agent-terminal-control` (branch `feat/agent-terminal-control`).
Project rules (`AGENTS.md`) win: no commit, push, PR, merge, or desktop/CLI reinstall by
this agent; human gates stay with the user.

## Contract

- **Outcome** — The assistant's shell always runs in fnscope's shared PTY registry across
  interactive runtimes, can keep servers/long jobs alive without blocking the turn, can
  reuse a session's cwd/env, and the user can watch progress inline and in the dock without
  the assistant stealing selection or focus.
- **Acceptance evidence**
  - Rust unit tests for `terminal.run` success/failure/spill, session targeting, background
    fast return + live session, unknown/exited targets, prompt heuristic.
  - Rust config/guidance tests: OpenCode MCP/Both/Code deny native bash, CLI ask; CLI
    guidance budget <= 6,800 chars; Code Mode description <= 6,000 chars; label preview test.
  - UI tests for `findLiveShellSession`; `node --test ui/scripts/test-lib.mjs`, `UI_CHECK_OK`,
    `bash ui/build.sh`.
  - Browser lane with fresh DB + mock LLM: foreground live tail while working
    (`data-shell-live-output`), background returns fast with `Running` pill and stays live,
    terminal dock adds the new agent tab while open, xterm shows live output when selected,
    `terminal.read` returns the tail, `terminal.send` Ctrl+C stops it, clean console, fast
    acks/outputs, screenshots captured.
  - Full gates: `cargo fmt --all -- --check`, `cargo test --workspace -- --test-threads=1`,
    `scripts/check-culture.sh`, `scripts/check-modularity.sh`, surface checklist recorded.
- **Authority** — Delegated for reversible design/code/test decisions inside this contract.
- **Budget** — Iterate on browser failures with real evidence; no weakening tests.
- **Stop conditions** — Human gate, locked contract change, rules conflict, repeated
  unidentifiable failure.

## Iterations

### 1 — diagnosis and recommendation (no code edits)

- Read the reported turn and traced the failure surface: server `terminal.run` tool omitted
  `sessionId` and always blocked; OpenCode native bash ran outside the PTY registry
  (`shellId: ""`); the dock listed sessions only on first open; assistant rows had no live
  tail; `labels.rs` read `text` for `terminal.send` preview.
- Proposed subtle design: one shared PTY broker as the assistant's only shell surface;
  foreground/background/session-targeting verbs; live inline tail + dock live merge without
  auto-focus; explicit Open in terminal; keep guidance within prompt budgets.

### 2 — implementation + local gates

- Implemented server tool, catalog, guidance, OpenCode permission routing, UI live tail,
  terminal dock live session merge hook, tests, docs/contract §62, drift D-106..D-108,
  decision 0011, STATUS entry.
- Targeted Rust terminal tests: 7 passed. Full server lib tests first run: 560 passed,
  2 budget failures (CLI guidance 7319 chars, Code Mode 6005 chars); fixed by moving shell
  rules to MCP/Both/Code, tightening CLI wording and CALL_RULES; re-ran the two budget tests
  green.
- UI test-lib: 249 passed (after adding live-shell matcher test); `UI_CHECK_OK (272 source
  files, source only)`; `bash ui/build.sh` succeeded via Git Bash (WSL node_modules are
  win32, so Windows is the UI build/test lane).

### 3 — browser lane rounds (repeated probe → fix → rebuild → retest)

- Round 1: foreground live tail missing because ShellRow only rendered output inside its
  collapsible branch; moved `ShellOutputBlock` into the working branch and kept
  `AssistantStream.tsx` at its 1299-line debt ceiling. Rebuilt, live-1..live-4 appeared.
- Round 2: background run succeeded, but OpenCode-like test flow showed `UiCommand` acks
  404 after 6 s; root causes found through repeated evidence: shared cargo target binary
  was overwritten by another main-tree build, the `/mnt/c` SQLite WAL path did not persist
  a fresh DB reliably, and a parallel reset race deleted the live DB. Pivoted to an isolated
  binary copy under `/tmp/fnscope-agent-terminal-bin` (rebuilt from this worktree, copied
  immediately) and a native `/tmp` DB, sequential reset only.
- Round 3: healthy server showed `terminal.read` (0.1 s) and `terminal.send` (0.5 s)
  succeeding via UI bridge; mock session-id parsing fixed to read `shellId`; added
  `ShellRunningPill` (`data-shell-running`) so background/timed-out rows read `Running`.
- Round 4: with three dock tabs open, `/output` fetches stalled 13.2 s and UI-command acks
  timed out because hidden `PtyTerminal` xterm tabs all held SSE EventSource streams,
  exhausting Chromium's six HTTP/1.1 connections per origin. Fixed `PtyTerminal.tsx` so only
  the active tab holds SSE; hidden tabs close it and reseed on activation when output moved.
- Round 5 (final): fresh DB, foreground live tail verified; background turn completed in
  1.75 s with Read 0.1 s / Send 0.5 s, background session exited code 1 after Ctrl+C;
  `TERMINAL_STAY` showed the new agent tab appearing in an already-open dock while the
  user's bash tab stayed selected, and clicking the agent tab showed live `stay-*` xterm
  output; console errors `[]`; `/ui-ack` 200 in 48-73 ms; `/output` 4-68 ms. Screenshots
  captured at each working/dock state.

### 4 — final gates

- `cargo fmt --all -- --check` -> `FMT_OK`.
- `cargo test --workspace -- --test-threads=1` -> 1,158 passed, 0 failed, 0 ignored across
  all crates plus doctests (server lib 562; agent lib 1 filtered labels check; parser 185;
  core 107; store 113; others 82/54/34/12/7/1).
- `cargo test -p fnscope-server --lib -- --test-threads=1` -> 562 passed, 0 failed.
- `cargo test -p fnscope-agent --lib controller::labels -- --test-threads=1` -> 1 passed.
- `node --test ui/scripts/test-lib.mjs` -> 249 passed, 0 failed; `UI_CHECK_OK (272 source
  files, source only)`; `bash ui/build.sh` ok.
- `bash scripts/check-modularity.sh` -> `MODULARITY_OK: scanned 707 files, 59 debt entries
  (hard cap 450 lines)`.
- `bash scripts/check-culture.sh` -> `CULTURE_OK`.
- `bash scripts/check-surfaces.sh` -> browser bundle PASS (c2739ccfe8d0f647); WSL CLI FAIL
  (installed 896de02f26b949ac, stale), Windows CLI SKIP (not installed here), Tauri desktop
  SKIP (no installed app found here): reinstall/rebuild is the human/orchestrator gate per
  `AGENTS.md` (no commit, push, PR, merge, or install by this agent).
- Workspace test passed: 1,158 passed, 0 failed.

# PRD-TRD — agent terminal control and live visibility

## Goal

Make the assistant's shell actually use fnscope's shared terminal for every runtime, keep
long-running commands alive in a visible session, and let the user watch progress without
the assistant stealing focus or opening panels by itself.

## Behaviour

- `terminal.run` server tool accepts `{ command, sessionId?, timeoutMs?, background?, cwd? }`.
  - Without `sessionId`: starts a new agent PTY command session in `cwd` (relative paths
    resolve under the project root; default root).
  - With `background: true`: waits at most 350 ms for early output/exit, then returns
    `{ shellId, sessionId, command, status, background: true, output, tail, exitCode }`.
    A still-running session stays in the registry and is visible in the dock.
  - With `sessionId`: writes `command + "\r"` into that existing session so cwd/env persist,
    waits a 400 ms quiet window and returns the status/tail; unknown or exited sessions fail
    with an honest message.
  - Foreground timeout returns `status: awaiting_input|running`, `timedOut: true` and keeps
    the session alive; success/failure carry `status: "done"`, `exitCode`, `digest`, `tail`.
  - Output fields still spill oversized cleaned output; raw PTY bytes never enter the model
    context.
- OpenCode runtime: generated config denies native `bash` in `mcp`, `both` and `code` tool
  modes so shell calls go through fnscope's `terminal.run/send/read`; `cli` mode keeps
  native bash because MCP is deliberately disabled there. Prompt and shared guidance name
  `fnscope_terminal_run` and `background: true` for long jobs.
- Guidance adds shell rules: use the shared terminal, keep `sessionId` for cwd/env, inspect
  with `terminal.read`, answer/interrupt with `terminal.send` (`\x03`), never use hidden
  detached processes, and match the host shell syntax (PowerShell on Windows, POSIX sh
  elsewhere). CLI guidance keeps a compact one-line reminder within its 6,800-character
  budget; the Code Mode signature index stays within its 6,000-character budget.
- UI: working shell rows render a live tail read from `/api/terminal/sessions` + `/output`
  (poll 400 ms, best effort) inside the reply, plus an `Open in terminal` button; the final
  observation still renders the authoritative output. The terminal dock polls the shared
  session list every 1.5 s while open and merges new agent tabs without changing the
  selected tab or xterm focus. Only the visible PTY tab holds an SSE stream; hidden tabs
  close it and reseed on activation when output moved, so many dock tabs cannot exhaust the
  browser's per-origin connection pool and starve UI-command acknowledgements.
- `terminal.send` approval preview reads the catalog `input` field (not `text`).
- Lifecycle follow-up (issue #182, see `docs/features/terminal-lifecycle/`): one-off exited
  agent command sessions auto-retire after a short 1.2 s grace, the 32-session cap evicts the
  oldest exited session, and `terminal.close { sessionId }` explicitly kills/removes a session
  (catalogued, permission-gated, guided and present in the Code Mode manifest).

## Non-goals

- No auto-open, auto-select or auto-focus of the terminal/dock; the user clicks Open in
  terminal.
- No raw PTY bytes in chat/model context, no remote terminal, no new HTTP routes, no change
  to the desktop Cards runner.
- No new tool names; existing catalog verbs and JSON fields are unchanged, with additive
  optional fields only.

## Acceptance

1. Rust unit tests: `terminal.run` success/failure/spill still pass; session-targeted run
   writes into an existing interactive session; background run returns in under 2 s and
   leaves a live session; unknown/exited targets fail; prompt heuristic labels tails.
2. Rust config/guidance tests: OpenCode MCP/Both/Code deny native bash, CLI keeps ask;
   catalog descriptions/tests stay green; CLI guidance and Code Mode budgets stay green.
3. UI tests: `findLiveShellSession` picks the newest live agent session, matches truncated
   commands, ignores user shells and respects an explicit session id; existing 249+ tests
   stay green, `UI_CHECK_OK`, `bash ui/build.sh`.
4. Browser lane (fresh DB + mock LLM, builtin/MCP): a foreground shell shows live output
   (`data-shell-live-output`) while working and finishes; a background shell returns fast
   with a `Running` pill, the dock shows its new agent tab while already open, its xterm
   shows live output when selected, `terminal.read` returns its tail in <1 s,
   `terminal.send` Ctrl+C stops it, repeated runs with several dock tabs keep output and
   `/ui-ack` requests fast; console clean; screenshots recorded.
5. Gates: `cargo fmt --all -- --check`, full server tests, `scripts/check-culture.sh`,
   `scripts/check-modularity.sh`, and the repo surface checklist recorded.

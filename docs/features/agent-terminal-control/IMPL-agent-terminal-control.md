# IMPL — agent terminal control and live visibility

## Changes

- `crates/fnscope-server/src/agent/tools/terminal.rs` (+ `terminal_tests.rs`)
  - `TerminalRunTool::spec` matches the catalog: `command`, `sessionId?`, `timeoutMs?`,
    `background?`, `cwd?`.
  - `run_in_session` writes into an existing non-exited PTY and returns status/tail/digest;
    `start_background` settles 350 ms and returns a live session; foreground timeout keeps
    `status: running|awaiting_input`, `timedOut: true`; payloads include both `shellId` and
    `sessionId`, `tail`, `digest`, `output`/spill fields.
  - Tests moved to sibling `terminal_tests.rs` to keep both files under the modularity cap.
- `crates/fnscope-server/src/agent/catalog.rs`: `terminal.run` schema gains optional
  `background` and `cwd`; line ceiling unchanged.
- `crates/fnscope-server/src/agent/opencode.rs`: native `bash` permission is `deny` in
  non-CLI modes; MCP prompt points at `fnscope_terminal_run` + `background: true`; tests
  updated for MCP/Both/Code deny and CLI ask.
- `crates/fnscope-server/src/agent/guidance.rs`: shared `SHELL_RULES` for MCP/Both/Code,
  one-line `CLI_SHELL_RULE` for CLI; `runtime_rules` appends them; CLI interface wording
  tightened to stay under the 6,800-character budget.
- `crates/fnscope-server/src/agent/code_manifest.rs`: `CALL_RULES` wording tightened to keep
  the Code Mode description under 6,000 characters.
- `crates/fnscope-agent/src/controller/labels.rs`: `terminal.send` preview uses `input`.
- `ui/src/assistant/liveShell.ts`: pure `findLiveShellSession` matcher (agent owner, exact or
  truncated-prefix command, live session preferred, explicit id).
- `ui/src/assistant/ShellLiveTail.tsx`: `ShellOutputBlock` + `LiveShellTail` best-effort live
  tail poller and Open in terminal button (`data-shell-live-*` selectors).
- `ui/src/assistant/AssistantStream.tsx`: ShellRow renders `ShellOutputBlock` for both the
  collapsible final output and the working live tail; line count stays at its debt ceiling.
- `ui/src/terminal/useTerminalSessions.ts`: extracts first-open listing, missing-id lookup
  and adds a 1.5 s live session merge poll while the dock is open; selection/focus untouched.
- `ui/src/terminal/Terminal.tsx`: uses the hook; shrunk from 1,337 to 1,252 lines and debt
  manifest tightened.
- `ui/src/terminal/PtyTerminal.tsx`: only the active tab holds an SSE stream; hidden tabs
  close it and reseed on activation when output changed. Browser round 4 showed hidden dock
  tabs exhausting Chromium's six HTTP/1.1 connections per origin, delaying `/output` fetches
  and making `terminal.read`/`terminal.send` UI acknowledgements time out after 6 s; gating
  the stream fixed the starvation (acks 48-73 ms, output fetches 4-68 ms).
- `ui/src/assistant/ShellLiveTail.tsx`: `ShellRunningPill` adds a `Running` pill
  (`data-shell-running`) for background/timed-out shell rows whose process is still live.
- `ui/scripts/test-lib.mjs`: bundles `liveShell.ts` and tests the matcher.
- Issue #182 additive lifecycle follow-up: `terminal.close`, auto-retire/eviction and process-tree
  cleanup live in `docs/features/terminal-lifecycle/` (contract §76).

## Decisions

- Keep the PTY registry as the single shell broker; no new routes or tool names.
- Background is explicit (`background: true`) rather than guessing from command text.
- The live tail is best-effort UI polling; the persisted Observation remains the source of
  truth and nothing raw reaches the model.
- OpenCode native bash is denied only where fnscope MCP tools are available; CLI mode still
  uses native bash as its transport and keeps a compact shell reminder.
- No auto-open/focus: the user sees the live tail inline, the dock tab appears when open,
  and `Open in terminal` is an explicit click.

## Gate

`cargo fmt --all -- --check`, `cargo test -p fnscope-server --lib -- --test-threads=1`,
`node --test ui/scripts/test-lib.mjs`, `node ui/scripts/check-ui.mjs`,
`bash ui/build.sh`, browser lane with fresh DB + mock LLM, `scripts/check-culture.sh`,
`scripts/check-modularity.sh`. Human gates (commit, push, PR, merge, desktop/CLI
reinstall) remain with the user per `AGENTS.md`.

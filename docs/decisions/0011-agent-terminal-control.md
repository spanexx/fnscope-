# 0011 - Shared terminal as the assistant's only shell surface

Status: accepted 2026-12-29.

## Context

The assistant could run commands through fnscope's shared PTY registry, but the server
`terminal.run` tool only accepted `command` and `timeoutMs`, always spawned a one-off
session, and blocked until exit or timeout. In OpenCode MCP modes the model also had
native `bash`, which ran outside the registry, gave every shell row an empty `shellId`
and left no terminal tab for the user. A reported turn failed to keep a test server alive
with detached PowerShell processes and ended with the model blaming non-interactive mode.

## Decisions

- **One shell broker.** Every runtime with fnscope tools uses the shared PTY registry.
  `terminal.run` now honours `sessionId`, accepts `background` and `cwd`, returns the
  section 27 status/tail/digest shape, and keeps timed-out/background sessions visible.
- **Background is explicit and visible.** `background: true` returns after a short settle
  (<= 350 ms) with a live session id; servers stay in the dock and can be read or stopped
  with `terminal.read` / `terminal.send`. Hidden OS processes stay forbidden in guidance.
- **OpenCode native bash is denied where MCP exists.** In `mcp`, `both` and `code` modes
  the generated OpenCode config sets `permission.bash = "deny"` and the prompt/guidance
  routes shell work through `fnscope_terminal_run`. CLI mode keeps `ask` because MCP is
  disabled there and native bash is the CLI transport.
- **Subtle visualization.** While a shell row is working, the UI polls the shared PTY
  session list and output (400 ms) and renders a live tail inline plus `Open in terminal`.
  An open terminal dock refreshes its session list every 1.5 s and merges new agent tabs,
  showing a `Running` pill for live background rows. Selection, tab and xterm focus are
  never changed by the assistant.
- **Connection-pool budget.** Only the visible PTY tab keeps an SSE stream open; hidden tabs
  close it and reseed on activation when output moved. Hidden EventSource streams otherwise
  consume Chromium's six HTTP/1.1 connections per origin and starve UI-command fetches and
  acknowledgements when several agent tabs exist.
- **Budget-safe guidance.** Shared shell rules live in MCP/Both/Code guidance; CLI gets a
  one-line reminder and wording was tightened so the existing 6,800/6,000 character gates
  stay green.

## Why

A command the user cannot see is a command they cannot trust or stop. Reusing the PTY
registry keeps the approval gate, the dock, the live SSE stream and the session-aware
tools consistent, while additive optional fields preserve every existing catalog verb and
JSON shape.

## Consequences

- Existing `terminal.run` callers without `sessionId`/`background` behave as before except
  timeout payloads now carry `status` and `timedOut` and success carries `tail`/`digest`.
- OpenCode MCP sessions no longer execute native bash; models use `fnscope_terminal_run`
  (and `terminal.read`/`terminal.send`). CLI-mode OpenCode sessions keep native bash.
- No new HTTP routes or tool names; drift D-106/D-107/D-108 are closed.

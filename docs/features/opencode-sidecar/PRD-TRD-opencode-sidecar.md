# PRD-TRD — OpenCode sidecar integration

## Goal

Run the fnscope assistant through a local OpenCode sidecar, with fnscope's native tools
served over MCP, one OpenCode session per fnscope conversation, and the runtime selected
and visible from the normal fnscope UI on all surfaces (browser server, WSL CLI, Windows CLI
and the in-process Tauri desktop app).

## Runtime selection

- Saved AI setting `agentRuntime` is `auto` (default), `opencode` or `builtin`.
- `FNSCOPE_AGENT_RUNTIME=opencode|sidecar` forces OpenCode; `builtin|rust|legacy|off`
  forces the Rust controller; unset defers to the saved preference.
- `auto` uses OpenCode when an OpenCode binary is discovered, otherwise built-in.
- Binary discovery order: explicit `FNSCOPE_OPENCODE_BIN`; on Unix
  `~/.opencode/bin/opencode` then PATH; on Windows `%APPDATA%/npm/opencode.exe` or
  `opencode.cmd` then PATH. On Unix the Windows npm shim is skipped deliberately.
- Optional prompt overrides: `FNSCOPE_OPENCODE_MODEL=provider/model` and
  `FNSCOPE_OPENCODE_AGENT` (default `build`).

## MCP tool bridge

- `GET /api/scopes/{id}/agent/tools` lists backend-executable native tools.
- `POST /api/scopes/{id}/agent/tools/call` dispatches one native tool through the same
  `ToolRegistry` / `ToolDispatcher` as the built-in loop, with the scope's spill folder.
- `POST /api/scopes/{id}/agent/mcp` is a stateless MCP Streamable HTTP endpoint for one
  project scope. It supports JSON-RPC `initialize`, `ping`, `tools/list`, `tools/call`
  and notifications (`202 Accepted`); GET/DELETE return `405`, which MCP clients treat
  as no server-initiated stream.
- `fnscope mcp --scope <id>` remains for external stdio MCP clients and now also forwards
  the native catalog/calls to the active server; it is no longer needed for OpenCode.

## Sidecar and session lifecycle

- One sidecar process is spawned lazily per project scope and reused while healthy. Its
  working directory is the project root and its generated `OPENCODE_CONFIG` registers a
  remote MCP server named `fnscope` pointing at the live fnscope server's scope MCP URL.
- The durable `opencode_sessions` table maps `assistant_session_id` to `opencode_session_id`
  and directory with cascade delete from `assistant_sessions` (schema version 15).
- Each OpenCode assistant turn opens the scope, sends project context + request, polls
  `/session/{id}/message`, `/session/{id}/todo` and `/session/status`, and translates
  snapshots into existing `AgentEvent` rows (steps, thoughts, tools, observations,
  interim prose, tasks, final reply, seal).
- Cancel checks the shared `CancelToken`, aborts the OpenCode session and seals as
  `cancelled`. Timeout/transport failures seal as `error` with a message.
- Image attachments are rejected in the OpenCode path for this integration. OpenCode
  uses its own configured model/provider unless `FNSCOPE_OPENCODE_MODEL` is set.

## UI integration

- `/api/health` returns `assistant.configured` true when either a built-in backend or the
  OpenCode runtime can answer, plus `assistant.agentRuntime` and `assistant.opencodeAvailable`.
- `/api/ai/settings` returns `agentRuntime` (effective), `agentRuntimePreference`,
  `opencodeAvailable`, `opencodeBinary` and `opencodeReason`; PUT/DELETE save/reset the
  preference and reload the manager live without restarting the server.
- AI Settings dialog includes an Assistant runtime selector (Auto / OpenCode / Built-in)
  and an availability/active-runtime line; its Save sends the preference.
- The assistant panel header shows an `OpenCode` or `Built-in` pill from health.

## Verification

- Store mapping round-trip and overwrite tests; schema version assertions updated to 15.
- Translator tests cover step/thought/tool/reply deduplication and todo mapping.
- MCP bridge tests cover HTTP routes helpers, JSON-RPC initialize/list/call/notification
  and backend-only tool listing.
- AI settings tests cover runtime preference defaults, save, preserve-when-omitted and
  normalization; existing server assistant tests stay deterministic with builtin preference.
- UI build, UI check and UI test suite pass.
- Live smoke: auto-selected OpenCode on a CLI-started server, remote MCP wrote a real
  file via `fnscope_workspace_write_file`, and events/session mapping were persisted.
- Surface rebuilds deliver the same change to browser, WSL CLI, Windows CLI and the
  installed Tauri desktop window.

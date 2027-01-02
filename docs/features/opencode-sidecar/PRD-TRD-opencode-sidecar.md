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
- `auto` uses OpenCode when the single system OpenCode binary is discovered, otherwise
  built-in.
- Binary discovery order: explicit `FNSCOPE_OPENCODE_BIN`; system `opencode` (or
  `opencode.exe`/`opencode.cmd` on Windows) on PATH; then standard system locations
  (`~/.opencode/bin`, `~/.local/bin`, `/usr/local/bin`, `/usr/bin` on Unix;
  `%APPDATA%/npm` and `%LOCALAPPDATA%/Programs/opencode/bin` on Windows). fnscope never
  downloads or prefers a managed pinned copy; legacy manager-owned
  `<engines_dir>/opencode` directories are removed at startup. There is no one-click
  install route or UI install action.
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

- One sidecar process is spawned lazily per project scope (and per watcher key
  `watcher_scope_key(project_scope_id, watcher_id)` = `{project}#watcher:{watcher}`) and
  reused while healthy and its config/turn-env snapshot matches. Its working directory is
  the project root and its generated v2 `OPENCODE_CONFIG` registers the remote MCP server
  under `mcp.servers.fnscope` pointing at the live fnscope server's scope MCP URL; CLI
  mode omits `mcp` entirely.
- Spawn uses OpenCode's supported embedding mode: `opencode serve --stdio` with a random
  per-sidecar `OPENCODE_PASSWORD`, stdin kept open for lifetime, and stdout parsed for
  `{"url":"http://127.0.0.1:<port>"}`. All v2 requests use HTTP Basic auth (username
  `opencode`). Closing/releasing the sidecar closes stdin for a clean exit, then bounds the
  wait and kills the process tree (Windows `.cmd` shim descendants included). Every spawn
  attempt owns its per-scope temp directory through a `DirCleanupGuard` that is disarmed only
  after health succeeds, and writes a `.owner` pid marker so any failed spawn removes the
  whole directory (config, log, trace) and startup sweeps dead-owner directories promptly
  instead of waiting for the 24-hour age fallback.
- API detection probes `GET /api/info` with Basic auth: a 200 JSON `ServerInfo` selects v2
  and records its actual `version`; otherwise legacy v1 is accepted via
  `GET /global/health` `{"healthy":true}`. Unsupported/misconfigured servers (including
  401/HTML-only responses) fail fast with an actionable compatibility message naming
  `FNSCOPE_OPENCODE_BIN`, with `lastProbe` used when stderr is empty.
- Generated config v2 schema sets `automations: false`, a `permissions` ruleset array
  (`*: allow`, `question: deny`, canonical `shell`/`edit`/`webfetch`/`subagent` rules and one
  `ask` per mutating fnscope catalog tool; watchers are deny-by-default), `mcp.servers`, and
  `providers.fnscope` (`package: aisdk:@ai-sdk/openai-compatible`,
  `settings.{baseURL,apiKey}` with env substitution, model map). v2 sessions configure
  agent/model via `/api/session/{id}/agent|model`; prompts use `/api/session/{id}/prompt`
  (`{text}` with fnscope shared guidance prepended because v2 has no `system` field).
- v2 adapter endpoints: `/api/session` create/get/prompt/message/active/interrupt,
  `/api/event` SSE, `/api/model` + `/api/provider` catalogs, and
  `/api/session/{id}/permission/{requestID}/reply` (`{decision,message?}`). v2 messages
  (structured `content` arrays and tool states) and `{type,data}` events are normalized into
  the existing `TurnState` translator; legacy v1 `/session/...`, `/event`,
  `/global/health` and `/permission/{id}/reply` paths remain as fallback.
- Idle shutdown: every OpenCode turn holds an RAII lease on its sidecar for the whole turn.
  When the last lease is released, the sidecar is shut down after
  `FNSCOPE_OPENCODE_IDLE_SHUTDOWN_SECS` (default `120` seconds; `0` disables idle shutdown;
  positive integer seconds above `86400` clamp to `86400`; unset, blank, negative,
  non-numeric or overflowing values fall back to `120`; read once at manager creation).
  Idle shutdown terminates the process tree (including the Windows `.cmd` wrapper and its
  Node/Bun descendants) and removes the per-key temp directory with its config, log and
  trace files. An active lease always blocks shutdown; sidecar generation and idle-epoch
  fences make stale timers no-ops for re-acquired or respawned sidecars; config/provider
  changes still replace old sidecars immediately. The next use lazily respawns a sidecar
  and reuses the durable engine-session mapping. Watcher sidecars are included and pending
  watcher runs/countdowns simply spawn a fresh sidecar on their next turn.
- `cleanup_project` removes the main scope sidecar and all `{project}#watcher:*` sidecars
  with their timers, processes and temp directories. `shutdown_all` drains every sidecar
  and timer, joins timer threads and removes the temp root; dropping the manager/pool does
  the same cleanly. `prune_stale` keeps its age-based stale temp-directory sweep as the
  legacy fallback; workspace startup also runs the dead-owner marker sweep from
  `agent::temp_dirs`.
- The durable `opencode_sessions` table maps `assistant_session_id` to `opencode_session_id`
  and directory with cascade delete from `assistant_sessions` (schema version 16, which also
  adds the `agent_traces` table).
- Each OpenCode assistant turn opens the scope, sends project context + request, polls
  messages/active state (v2 `/api/session/{id}/message`, `/api/session/active`; legacy
  `/session/{id}/message|todo|status`) and translates snapshots/events into existing
  `AgentEvent` rows (steps, thoughts, tools, observations, interim prose, tasks, final
  reply, seal).
- Cancel checks the shared `CancelToken`, aborts the OpenCode session and seals as
  `cancelled`. Timeout/transport failures seal as `error` with a message.
- Image attachments are rejected in the OpenCode path for this integration. OpenCode
  uses its own configured model/provider unless `FNSCOPE_OPENCODE_MODEL` is set.

## Diagnostics and session export

- Every OpenCode turn records append-only diagnostic rows in `agent_traces` (served by
  `GET /api/scopes/{id}/assistant/scopes/{scope_id}/trace`) and mirrors them as plain lines
  to `<temp>/fnscope-opencode/<project-scope>/fnscope-trace.log`, which rotates to `.1`
  before a line would push the active file past `TRACE_LOG_CAP_BYTES` (1 MiB).
- Traced stages: `turn.start`, `sidecar.spawn|healthy|reuse|dead|spawn_failed`,
  `session.create|reuse|recreate|create_failed`, `turn.baseline`, `prompt.send|accepted|failed`,
  `poll.change` (change-only snapshot fingerprints), `mcp.request|mcp.call`, `turn.cancel`,
  `turn.timeout`, `turn.polls`, `messages.failed`, `turn.finalize`, `event`,
  `turn.finish`, `turn.error`, `turn.seal`.
- JSON session exports include top-level `runtime` and per-message `trace`; Markdown
  exports add `### Trace` sections.
- Translator fidelity: no fabricated `Thinking` rows without reasoning, real reasoning
  durations, canonical tool names/labels, unwrapped observation summaries/output/errors,
  mutating-only `WorkspaceInvalidated` with paths, and `TasksUpdated` from `todo_write`.

## UI integration

- `/api/health` returns `assistant.configured` true when either a built-in backend or the
  OpenCode runtime can answer, plus `assistant.agentRuntime`, `assistant.opencodeAvailable`
  and `assistant.opencodeVersion`.
- `/api/ai/settings` returns `agentRuntime` (effective), `agentRuntimePreference`,
  `opencodeAvailable`, `opencodeBinary` and `opencodeReason`; PUT/DELETE save/reset the
  preference and reload the manager live without restarting the server. Engine descriptors
  expose the detected system binary path and actual version (`EngineDescriptor.version`).
- AI Settings dialog includes an Assistant runtime selector (Auto / OpenCode / Built-in)
  and an availability/active-runtime line showing the detected system binary path and actual
  OpenCode version; there is no pinned-engine install action. Its Save sends the preference.
- The assistant panel header shows an `OpenCode` or `Built-in` pill from health and the
  engine version label.

## Verification

- Store mapping round-trip and overwrite tests; trace monotonic/cascade test; schema
  version assertions updated to 16.
- Idle-shutdown policy tests cover default 120s, env override, `0` disable, invalid
  fallback and clamping, due/not-due decisions, active-lease blocking and generation/epoch
  fencing. Runtime tests with injected clock/timer scheduler and stub sidecars cover idle
  reap after timeout, active-lease protection, stale-timer fencing on re-acquire, clean
  respawn, watcher keys, replacement with an active lease, `cleanup_project`/`shutdown_all`
  clearing timers/processes/temp dirs, pool drop cleanup, cancellation/join of production
  timer threads and the real `Sidecar` adapter's process/temp-directory cleanup.
- Translator tests cover step/thought/tool/reply deduplication, todo mapping, canonical
  tool labels, observation unwrapping, mutating-tool classification, no fake thoughts,
  snapshot fingerprints and trace persistence/log mirroring.
- MCP bridge tests cover HTTP routes helpers, JSON-RPC initialize/list/call/notification,
  backend-only tool listing and traced MCP request/call rows.
- AI settings tests cover runtime preference defaults, save, preserve-when-omitted and
  normalization; existing server assistant tests stay deterministic with builtin preference.
- UI build, UI check and UI test suite pass.
- Live smoke: auto-selected OpenCode on a CLI-started server, remote MCP wrote a real
  file via `fnscope_workspace_write_file`, and events/session mapping were persisted.
- Surface rebuilds deliver the same change to browser, WSL CLI, Windows CLI and the
  installed Tauri desktop window.

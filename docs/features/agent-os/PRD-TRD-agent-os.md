# PRD-TRD — Agent OS (detachable runtime kernel)

Status: Locked for build (features under autonomous goal-stack-delivery)
Date: 2026-12-16
Pack: `docs/features/agent-os/`

## Why this exists

fnscope previously owned its own agent loop and then bolted OpenCode on as a sidecar. The user
wants OpenCode — or *any* code agent (Codex, Claude Code, a custom agent) — to be the
**operating system** of fnscope: the active agent engine is the executive that plans, reasons
and calls tools, while fnscope supplies the workspace, project graph, Blueprint, terminal, UI,
store, policy and event log. The engine must be **detachable**: removing or replacing OpenCode
must leave fnscope fully usable, and multiple engines must be installable with one selected.

## Context — what exists today

- `crates/fnscope-server/src/agent/opencode.rs`: lazily spawns per-project `opencode serve`
  sidecar, maps one OpenCode session per assistant session in `opencode_sessions`, polls
  messages/todos (~300ms), translates snapshots to `AgentEvent`s, configures `permission: allow`.
- `crates/fnscope-server/src/agent/mcp_bridge.rs`: stateless JSON-RPC `/api/scopes/{id}/agent/mcp`
  exposing only backend tools (`ToolOrigin::Backend`), with an unavailable UI bridge.
- `crates/fnscope-server/src/lib.rs`: chooses OpenCode when `state.opencode.enabled()`, else
  built-in `agent::run::run_turn_with_ui`; owns `AgentRuns`, UI bridge, assistant route.
- `crates/fnscope-server/src/agent/permission.rs`: `ServerPermission` policy gate with global
  pending map keyed by `(scope_id, call_id)`; reply route posts to it.
- `crates/fnscope-store/src/lib.rs`: schema v16 (`opencode_sessions`, `agent_events`,
  `agent_traces`).
- `ui/src/assistant/AssistantPanel.tsx`, `ui/src/ai/AiSettingsDialog.tsx`: runtime pill, runtime
  selector restricted to Auto/OpenCode/Built-in, export with trace and runtime.

## What it does (behavioral spec)

1. **Engine kernel / registry (detachable OS).** fnscope exposes an engine registry with
   descriptors (id, name, source: builtin|opencode|external, version, availability, active,
   binary/reason, capabilities: streaming, thoughts, permissions, uiTools, images, resume).
   `GET /api/agent/engines` lists them and the active id; `GET /api/ai/settings` and
   `/api/health` report the active engine id as `agentRuntime`. The saved preference
   (`ai.json.agentRuntime`) accepts `auto`, `builtin`, `opencode`, or an external engine id;
   `FNSCOPE_AGENT_RUNTIME` still forces `opencode`/`builtin`.
2. **Built-in and OpenCode are drivers.** Both execute through the same kernel dispatcher;
   Built-in stays the safe fallback. An **External engine** can be declared by a JSON manifest
   in `<data dir>/engines/*.json` (`id`, `name`, `command`, `args`, `cwd?`, `capabilities`),
   speaking NDJSON `fnscope-agent-v1`: request line `{type:"turn", ...}` and response lines
   `{type:"session", id}`, `{type:"event", event:{kind, callId?, payload}}`, `{type:"final",
   content}` / `{type:"error", message}`. Adapters wrap Codex/Claude Code/custom agents. Every
   driver receives the scope MCP URL and produces the canonical `AgentEvent` stream.
3. **One settings screen.** AI Settings keeps provider/model/key in `ai.json` and adds an
   engine selector fed by the registry; selecting an external id saves the preference and
   reloads live. OpenCode's generated config consumes the same provider settings (base URL,
   key via env substitution, model) instead of its own separate provider setup. The engine
   selector is fed by system-binary detection; no bundled/managed OpenCode copy is provisioned.
4. **Consistent safety rules.** OpenCode is generated with `permission` asking for mutating/risky
   tools (not `allow` all). Every permission request maps to fnscope policy (`full`/`limited`/
   `plan`) and, when approval is required, to the existing `PermissionAsked`/`PermissionReplied`
   events and per-scope reply route; the engine reply is `once`/`always`/`reject`. Built-in keeps
   `ServerPermission`.
5. **Screen UI tools.** `/agent/mcp` exposes all registered tools (backend + `ui.*`/`app.*`)
   and dispatches through the same registry with the live UI bridge (Tauri IPC or SSE) and the
   active execution scope id, so the active engine can drive fnscope's screen.
6. **Instant live streaming.** The OpenCode driver subscribes to the sidecar SSE `/event`
   stream: reasoning deltas emit `ThoughtDelta` in real time, thought completion, tool proposal
   /start/observation and todo updates are emitted as parts change; polling becomes a throttled
   reconciliation fallback. Canonical events are persisted/broadcast as before.
7. **Automatic cleanup.** Deleting a project scope cancels its live turn, kills the sidecar
   process tree, removes its temp directory (config, log, trace) and clears active turn state.
   Server shutdown / desktop exit kills all sidecars and removes temp directories; startup
   prunes stale `fnscope-opencode` directories.
8. **Visible session logs.** Session state exposes the active engine id + external session id
   (+ directory) for the conversation; the assistant UI shows the engine and a **middle-truncated
   copyable external session id** plus a log/trace drawer; the session export carries engine
   metadata and trace; Markdown export includes it.

## Simulation contract

- Pre-impl sim (`simulate-pre.sh`): prints the foreign-key-free "boot/swap/unplug" story:
  registry list, choose engine, turn through MCP/UI tools, permission ask, SSE thought deltas,
  cleanup, session log display (shortened id). It mirrors the design with stub data.
- Post-impl sim (`simulate.sh`): runs against real server/store/CLI where possible: health and
  engines list, external NDJSON engine turn using MCP + permission bridge, store migration rows,
  trace + shortened session display, cleanup assertions (process gone, temp dir removed).
- Drift check compares this contract, IMPL phases, and the post-impl sim output.

## Technical design

### Store (`fnscope-store`)
- Schema v17 added `engine_sessions`; schema v18 (isolation follow-up) rekeys `agent_scopes`,
  `agent_events` and `agent_traces` by `(session_id, scope_id)` with composite cascades.
- Schema v17: add `engine_sessions(engine_id TEXT NOT NULL, assistant_session_id TEXT NOT NULL
  REFERENCES assistant_sessions(id) ON DELETE CASCADE, external_session_id TEXT NOT NULL,
  directory TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
  PRIMARY KEY(engine_id, assistant_session_id))`.
- Migration backfills existing `opencode_sessions` rows with `engine_id = 'opencode'`; old table
  kept readable for compatibility.
- Methods: `engine_session_id(engine_id, assistant_session_id)`,
  `set_engine_session(engine_id, assistant_session_id, external_session_id, directory)`,
  `list_engine_sessions(assistant_session_id)`. `opencode_session_id`/`set_opencode_session`
  delegate with `engine_id = "opencode"`.
- `forget()` deletes engine_sessions through assistant_sessions cascade.

### Engine kernel (`crates/fnscope-server/src/agent/engine.rs`)
- `EngineCapabilities`, `EngineDescriptor`, `EngineManifest` (external), `EngineStatus`.
- `AgentEngine` abstraction at the dispatch level:
  - `EngineRegistry { opencode: Arc<OpencodeManager>, external: RwLock<Vec<ExternalEngine>>,
    preference: RwLock<String> }`. Builtin and OpenCode are always registered; external
    manifests are loaded from `<ai.json dir>/engines/*.json` at startup / refresh.
  - `EngineRegistry::descriptors()`, `status()`, `active_id()`, `effective_runtime()`,
    `apply_preference(pref)`, `active_opencode()`, `external(id)`.
  - `run_external_turn(engine, request)`: spawns the manifest command in project root with
    `FNSCOPE_PROJECT_ROOT`, `FNSCOPE_MCP_URL`, `FNSCOPE_ENGINE_ID`, session/mode/access env;
    sends one JSON line turn request; reads stdout lines with timeout/cancel; maps typed lines
    to `AgentEvent` (using a bounded `Emitter`-like writer to store/stream + trace); persists
    engine session id; seals scope. stderr captured to the scope trace log. Unknown/malformed
    lines are traced and ignored.
  - Kernel dispatch helper in lib.rs selects engine: external id -> external driver; `opencode`
    -> opencode driver; otherwise builtin branch. Missing/unavailable selected engine falls back
    according to `auto` rules and reports reason in descriptor/trace.
- Trace/log path helper shared (`fnscope-opencode` legacy dir name kept for OpenCode compat;
  external engines use `<temp>/fnscope-engines/<engine-id>/<project-scope>/`).

### OpenCode driver upgrades (`agent/opencode.rs`, `agent/mcp_bridge.rs`)
- Settings: `OpencodeTurnInput` gains provider `{ base_url, model, api_key }` from saved
  `ai.json`; generated config defines a custom OpenAI-compatible provider `fnscope` (npm
  `@ai-sdk/openai-compatible`, baseURL from settings, apiKey via env reference or per-turn env
  var, model entry) and uses `fnscope/<model>` in prompts when not overridden by
  `FNSCOPE_OPENCODE_MODEL`. Key is passed via `FNSCOPE_OPENCODE_API_KEY` env to the child and
  config uses `{env:FNSCOPE_OPENCODE_API_KEY}`; no key written to temp config.
- Permissions: generated `permission` object asks for mutating/risky tools (`bash`, `edit`,
  `write`, `patch`, and `fnscope_*` mutating tools) while read-only tools are allowed. The SSE
  reader handles `permission.asked` (and legacy `permission.updated`): evaluates fnscope
  policy using `ServerPermission` semantics (`full` auto-allows standard mutations, `limited`
  asks on mutations, `plan` rejects mutations). Approval-required requests call
  `permission::wait(execution_scope, request_id)`, emit `PermissionAsked`, wait for the UI
  reply route, then POST `/permission/{requestID}/reply` (`once`/`always`/`reject` + message).
  Always replies persist an `agent_permission_rules` rule for the session.
- UI tools: `McpContext` gains `tool_scope_id` (active execution scope when a turn is live) and
  `ui: Arc<dyn UiBridgeTransport>`; `mcp_context()` resolves active turn state from the engine
  registry (runtime UI bridge if installed, else `SseUiBridge::new(store, execution_scope)`).
  `list_tools` stops filtering by `ToolOrigin::Backend`; frontend tools are included and
  dispatch through the same `build_registry` + dispatcher. `ToolOrigin` visibility: UI tools
  appear with canonical names so OpenCode calls them as `fnscope_ui_*` / `fnscope_app_*`.
- SSE streaming: sidecar SSE read via `ureq` blocking reader in a worker thread into an
  `mpsc` channel; main turn loop selects on channel/timer/cancel. Part events feed a new
  `TurnState::observe_event` that:
  - starts/updates steps, emits `ThoughtStarted` on first reasoning text,
  - emits `ThoughtDelta` for `message.part.delta` field `text`/`reasoning`,
  - completes thoughts on part time/step-finish, emits tools and observations from
    `message.part.updated` tool state transitions (reuses existing canonicalization),
  - emits `TasksUpdated` on `todo.updated`.
  Polling stays as throttled reconciliation (`POLL_INTERVAL` 1500ms) and baseline/terminal
  reconcile; duplicate suppression stays in `TurnState`. On stream disconnect, fall back to
  existing 300ms polling and trace `sse.fallback`.
- Cleanup: `Sidecar` tracks last_used; process kill kills the full tree (`taskkill /PID /T /F`
  on Windows; child kill + process group on Unix), removes temp directory. `OpencodeManager::
  cleanup_project(project_scope_id)` removes sidecar + directory + active turn state;
  `shutdown_all()` for server shutdown; `prune_stale(temp_root, age)` called at startup.
  `remove_scope` route calls engine cleanup; `WorkspaceServer::shutdown` calls registry
  shutdown; Tauri already calls `server.shutdown()` on exit.
- System OpenCode only (2027-01-02, D-163): discovery prefers `FNSCOPE_OPENCODE_BIN`, then
  system `opencode` on PATH, then standard system locations. The pinned one-click installer
  (`install_opencode*`), `/api/agent/engines/opencode/install` route and AI Settings install
  action were removed; legacy manager-owned `<engines_dir>/opencode` directories are cleaned
  up by `cleanup_manager_owned_engines`. The catalog marks OpenCode `installKind: "system"`;
  engine descriptors and health expose the detected system path and actual version. The
  embedded sidecar uses `opencode serve --stdio` with Basic auth and the v2 API adapter
  (see opencode-sidecar docs).

### UI (`ui/src/...`)
- Types: `AgentEngineDescriptor`, `AgentEnginesResponse`, `EngineSessionInfo`; extend
  `AgentRuntime` to string (engine id) while keeping existing values.
- `api.ts`: `fetchAgentEngines`, `fetchEngineSession` (install action removed).
- `AiSettingsDialog.tsx`: engine selector populated from `/api/agent/engines` (falls back to
  Auto/OpenCode/Built-in); status line shows active engine + availability + detected system
  binary path/actual version; no one-click install button.
- `AssistantProvider.tsx`: fetch engine session info after turns/session load; expose
  `engineSession`.
- `AssistantPanel.tsx`: header pill shows active engine name; add a compact session-log
  affordance that renders shortened external id (`first6…last4`, monospace, title=full) with
  copy button and opens a drawer showing engine, full session id (copyable), trace entries
  (stage/message/time) and log tail if exposed. Export receives engine info.
- `exportSession.ts`: `SessionExport.runtime` includes `{ agent, engineSessionId, engineName }`;
  per-message trace as already implemented; Markdown lists runtime/session.
- `/api/scopes/{id}/assistant/engine` (GET): returns `{ engine: descriptor, session:
  { assistantSessionId, externalSessionId, directory } | null }` for the project's assistant
  session; trace endpoint remains.

## Non-goals

- No host-OS replacement, no sandboxing of arbitrary external executables beyond capability
  disclosure, no multi-engine driving of one turn, no image attachments in OpenCode/external.
- No automatic merge or release; PR stack stops at the human review gate.

## Follow-up stack (2026-12-17)

### Trust layer (`feature/agent-os-trust`)
- Windows child processes owned by the agent runtime suppress consoles (`CREATE_NO_WINDOW`);
  the blank terminal on first message is the npm `.cmd` shim, not an OpenCode TUI.
- Live events render immediately: `ThoughtStarted`/`ThoughtDelta` count as scope work, a tool is
  queued from `ActionProposed` until `ActionStarted`, completed interim prose flushes before tool
  rows, the UI EventSource is keyed by project + scope, and busy polling/reconnect discovers a new
  assistant scope and replays durable events.
- Cancellation returns the loop's real reason, seals `cancelled` without `FinalReply`, and the UI
  rehydrates the durable session after Stop/error so local placeholders disappear.
- `blueprint.upsertDraft` schema requires `kind`; `workspace.invokeFn` stateful method sequences
  run for Python targets as well as TS/JS; OpenCode approval cards use canonical policy names and
  meaningful previews; permission rows merge with the later tool call id; 404 replies are benign.
- Snap-to-bottom uses a `ResizeObserver` on the inner thread and follows the live thought scroller.

### Native guidance, catalog, settings and A/B runner (`feature/agent-os-native-guidance` + `feature/agent-os-catalog-settings`)
- Shared native fnscope guidance is one Rust source used by built-in and external engines;
  OpenCode receives it via the prompt's `system` field (not a 3-line hint). Guidance covers tools,
  draft schemas, codegen/invoke rules, permissions, UI tools and milestone-style updates.
- Automatic MCP-vs-CLI A/B runner executes the same fixture prompt on both paths and records a
  structured comparison (tool validity, retries, steps, elapsed ms, estimated cost).
- Curated agent catalog lists OpenCode, Codex, Claude Code and Kimi with availability, install
  source and one-click install where supported; custom external manifests remain a secondary path.
- Unified Engine/Model/Thinking selector reads model catalogs from the configured provider and
  OpenCode `/provider` variants; unsupported thinking levels are hidden, not invented.
- Context ceiling is labelled as the fnscope prompt budget and hidden/annotated when an external
  engine owns context; external engine metadata in exports follows.

### Project isolation (`feature/agent-os-catalog-settings` follow-up)
- Execution scope ids (`s2`, `s4`) repeat in every project conversation, so every scope, event
  and trace row is keyed by `(session_id, scope_id)` (store schema v18, migrating existing rows
  with their owning session). Reusing an id in one project never deletes another project's rows;
  `forget()` still removes only the forgotten project's archive.
- Broadcast `StreamEvent` frames carry `sessionId`; `GET /api/scopes/{id}/assistant/stream`
  resolves the route scope's assistant session and drops frames from any other session, plus the
  optional `scopeId` filter. The UI reconnect effect depends on project + scope and clears live
  scope maps when the project changes.
- Pending permission keys include the assistant session, and the permission reply route resolves
  the route project's session before replying; a same-named scope in another project cannot
  answer or observe it.
- No doc vs code gap remains for cross-project trace/thought/approval leakage (drift D-48).

## Trust-layer verification (Layer 4)
- Rust: new unit tests for cancellation outcome, pending→running tool lifecycle, interim prose
  flush, permission preview/404 handling, Python stateful class sequence, dataclass return
  serialization and Python `workspace.invokeFn` live sequence.
- UI: `hasScopeWork` streaming thoughts, queued-vs-working tool row, permission/tool row merge.
- Gates: `cargo fmt --all -- --check`, `cargo test --workspace`, `npm --prefix ui test`,
  `UI_CHECK_OK`, `CULTURE_OK`; surfaces rebuilt/reinstalled and `SURFACES_OK` after the stack.

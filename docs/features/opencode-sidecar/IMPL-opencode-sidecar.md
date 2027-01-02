# IMPL — OpenCode sidecar integration

## Files

- `crates/fnscope-store/src/lib.rs`
  - Adds `opencode_sessions` table; bumps `STORE_SCHEMA_VERSION` to 16 (also `agent_traces`
    table + `append_agent_trace`/`list_agent_traces`).
  - Adds `opencode_session_id` and `set_opencode_session`.
- `crates/fnscope-server/src/agent/mcp_bridge.rs`
  - Builds the normal per-scope `ToolRegistry` and exposes backend tools over HTTP.
  - Adds `list_tools`, `call_tool`, and `handle_json_rpc` (MCP Streamable HTTP stateless
    JSON-RPC: initialize/ping/tools/list/tools/call/notifications).
- `crates/fnscope-server/src/agent/opencode_lifecycle.rs`
  - Black-box lifecycle facade: pure `IdleShutdownPolicy`/`IdleObservation`/
    `IdleDecision`/`idle_reap_decision` logic, the small `IdleSidecar` process adapter
    trait, clock/timer traits, and re-exports of `SidecarPool`/`SidecarLease`.
  - `opencode_lifecycle/pool.rs`: keyed sidecar pool with RAII leases, generation and
    idle-epoch fences, one cancellable idle timer per last-lease release, watcher-key
    `remove_project`, and `shutdown`/drop cleanup.
  - `opencode_lifecycle/timer.rs`: monotonic system clock and one-shot condvar timer
    threads with non-blocking cancel and joinable wait, so no permanent polling thread
    exists and shutdown/drop leaves no timer thread behind.
- `crates/fnscope-server/src/agent/opencode_lifecycle_*_tests.rs`,
  `opencode_sidecar_lifecycle_tests.rs`
  - Deterministic policy and pool tests with injected clock/scheduler and fake sidecars,
    plus real `Sidecar` adapter process/temp-directory tests.
- `crates/fnscope-server/src/agent/opencode.rs`
  - `OpencodeSettings`/`OpencodeManager`: env + saved preference resolution, auto binary
    discovery, health-checked per-scope sidecar spawn/reuse, generated remote-MCP config.
  - `OpencodeManager` now holds `SidecarPool<Sidecar>`; `ensure_sidecar` returns a
    `SidecarLease<Sidecar>` held for the whole `run_sidecar_turn`; `cleanup_project`
    removes main+watcher sidecars and timers; `shutdown_all` drains all sidecars/timers;
    `Sidecar` implements `IdleSidecar` with idempotent process-tree termination and
    one-shot temp-directory cleanup (plus temp-ownership release when replaced while
    leased). `kill_process_tree` skips already-reaped children on repeat calls.
  - `TurnState`: OpenCode message snapshot translator to `AgentEvent` rows.
  - `run_turn(&manager, OpencodeTurnInput)`: opens/seals the scope, creates/reuses the
    mapped OpenCode session, sends the prompt, polls until idle/cancel/timeout, updates
    the assistant message and persists/broadcasts events.
  - Diagnostic traces record runtime/binary/model, sidecar spawn/health/reuse, OpenCode
    session create/reuse, prompt send/accept/fail, change-only poll fingerprints, cancel/
    timeout/finish, emitted events, seal outcome, and MCP bridge calls; mirrored to
    `<temp>/fnscope-opencode/<project-scope>/fnscope-trace.log`.
- `crates/fnscope-server/src/agent/trace.rs`
  - `Tracer` writes append-only trace rows to SQLite and a plain log file;
    `load_scope_trace` serves `GET /api/scopes/{id}/assistant/scopes/{scope_id}/trace`.
- `crates/fnscope-server/src/agent/mcp_bridge.rs`
  - `handle_traced_json_rpc` records `mcp.request`/`mcp.call` traces (method, tool goal, ok,
    duration, failure detail) while an OpenCode turn is active.
- `crates/fnscope-server/src/agent/run/mod.rs`
  - Makes `build_registry` `pub(crate)` for the MCP bridge.
- `crates/fnscope-server/src/agent/mod.rs`
  - Declares `mcp_bridge`, `opencode` and the private `opencode_lifecycle` module.
- `crates/fnscope-server/src/ai_settings.rs`
  - Adds `agentRuntime` preference (`auto`/`opencode`/`builtin`) to saved/effective/view/update
    settings with normalization and preservation on omitted updates.
- `crates/fnscope-server/src/lib.rs`
  - Adds `/api/scopes/{id}/agent/mcp` Streamable HTTP route alongside tools/call.
  - Adds `/api/scopes/{id}/assistant/scopes/{scope_id}/trace` for persisted diagnostics.
  - AppState owns `OpencodeManager`, applies saved preference at startup and on settings
    reload; health and AI settings expose runtime status; assistant route passes the live
    server loopback URL to the sidecar config.
- `crates/fnscope-cli/src/cli.rs`, `main.rs`, `mcp.rs`
  - Adds `fnscope mcp --scope <id>` native tool proxy for external MCP clients (kept).
- `ui/src/lib/types.ts`, `ui/src/ai/status.ts`, `ui/src/ai/AiSettingsDialog.tsx`
  - Runtime types, status pill, Auto/OpenCode/Built-in selector and active/availability line.
- `ui/src/assistant/AssistantProvider.tsx`, `ui/src/assistant/AssistantPanel.tsx`
  - Health runtime state and `OpenCode`/`Built-in` header pill.
  - Session export fetches per-scope traces via `fetchScopeTrace` and includes them in
    the JSON export (`messages[].trace`, top-level `runtime`) and Markdown (`### Trace`).
- `ui/dist/*`: rebuilt embedded UI bundle.
- `docs/features/opencode-sidecar/*`: this pack.

## Usage

No CLI flag is required when OpenCode is installed; the assistant uses it automatically.
To force a runtime, choose it in AI Settings or set `FNSCOPE_AGENT_RUNTIME=opencode|builtin`.
External stdio MCP access remains:

```bash
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"tools/list"}' \
  | fnscope mcp --db <store.db> --scope <scope-id>
```

## Translation fidelity

Reviewed against the `hospitality` assistant export and its backing OpenCode session
(`ses_d7f6bd820ffe02XCuXISg5qwh3`):

- Thought rows are emitted only from real OpenCode reasoning parts; steps without
  reasoning no longer get a fabricated `Thinking` row. Durations come from the
  reasoning part's `time.start`/`time.end`, falling back to local observation time.
- Tool names are mapped from OpenCode's MCP prefix (`fnscope_*`) back to canonical
  catalog names; action labels use the controller's human-readable phrasing
  (including collapsed `Shell  <command>` labels for bash).
- Observation summaries and output unwrap the inner fnscope tool observation, so raw
  MCP envelopes no longer leak into the timeline; the UI receives the tool's `data`
  for file-diff and shell rows. Failure text unwraps `error.message`.
- `WorkspaceInvalidated` fires only for mutating tools (dry-run codegen excluded)
  and carries the touched paths.
- `todo_write` observations update the scope task list through `TasksUpdated`.

## Idle-shutdown lifecycle (2027-01-01, D-147)

- **Module card** — `agent/opencode_lifecycle` owns one responsibility: deciding when an
  unused sidecar may be shut down and coordinating leases/fences/timers; process spawn and
  configuration stay in `opencode.rs` behind the `IdleSidecar` adapter.
- **Setting** — `FNSCOPE_OPENCODE_IDLE_SHUTDOWN_SECS` is read once at manager creation.
  Default `120`; `0` disables idle shutdown; parseable values above `86400` clamp to
  `86400`; unset/blank/invalid/overflowing values fall back to `120`.
- **Leases** — `ensure` returns `SidecarLease<Sidecar>` (derefs to the sidecar) held by
  `run_sidecar_turn`; config/provider replacement evicts the old entry, calls
  `before_replace(&old)` while the old sidecar/log are still live so diagnostics keep the
  real reason and `logTail`, shuts the old sidecar down when unleased (or releases its
  temp-path ownership when leased), drops the entry before spawning the replacement, and
  gives the replacement a new generation. A released temp path means the old sidecar's
  later drop cannot delete the replacement's shared directory.
- **Fencing** — each entry stores a monotonic `generation`, an `idle_epoch`, lease count,
  `last_used_ms` and one optional timer token. Acquire/release/evict bump the epoch;
  acquire cancels the old token; release arms one timer only when the last lease drops.
  The callback re-locks the pool, checks the pure `idle_reap_decision` (enabled, zero
  leases, matching generation+epoch, idle >= timeout) and only then removes and shuts down
  the sidecar while the lock blocks a replacement from reusing its temp directory. Stale
  callbacks are no-ops.
- **Threads/timers** — production timers are one short-lived thread per armed timer
  blocked on a condvar until deadline/cancel; cancellation signals without blocking under
  the pool lock, and retired tokens are joined after releasing it. `shutdown_all` and pool
  drop cancel and join all timer threads; there is no global polling thread.
- **Adapter** — `Sidecar::shutdown_idle` terminates the process tree (Windows
  `taskkill /PID /T /F` covers the `.cmd` wrapper) and removes its temp directory at most
  once; `Drop` calls the same idempotent path. `kill_process_tree` returns early when
  `try_wait` already reports exit.
- **Watcher keys** — `project#watcher:<id>` keys share the same pool/lease/timer rules;
  `remove_project(project)` matches the exact key plus that project's watcher prefix.
- **Docs/drift** — PRD-TRD lifecycle clause and verification bullets updated; this IMPL
  section added; `VERIFY-opencode-sidecar.md` created with PENDING orchestrator gates;
  drift row D-147 records the change with verification pending orchestrator; contract
  section 64 documents the env key and lifecycle guarantees.

## System OpenCode v2 adapter (2027-01-02, D-163)

- `agent/opencode_v2.rs` — pure v2 normalization: version/auth/url helpers, random sidecar
  password, `normalize_v2_messages` (`content`/tool-state/tokens/finish to v1 `{info,parts}`),
  `normalize_v2_provider_catalog` (`/api/provider` + `/api/model` -> provider model variants).
- `agent/opencode_v2_events.rs` + `agent/opencode_v2_tool_events.rs` — stateful
  `V2EventNormalizer` mapping v2 `{type,data}` frames (session step/text/reasoning/tool,
  execution status/idle/error, permissions, filesystem changes) into legacy events consumed
  by `TurnState`/`handle_sse_event`.
- `agent/opencode_config.rs` — v2 config builder: `automations:false`, `permissions` rules,
  `mcp.servers.fnscope`, `providers.fnscope` with `aisdk:@ai-sdk/openai-compatible`, and the
  v2 `{text}` prompt body. `agent/opencode_permissions.rs` emits v2 permission rule arrays.
- `agent/opencode_health.rs` — `serve --stdio` command builder, `/api/info` v2 classifier
  with Basic-auth probe and legacy `/global/health` fallback, bounded `binary_version`.
- `agent/opencode.rs` — system-only discovery (`FNSCOPE_OPENCODE_BIN` -> PATH -> standard
  locations), `cleanup_manager_owned_engines`, stdio spawn with piped stdin/stdout and
  URL/channel parsing, whole-temp-dir cleanup on failed spawn, Basic-auth v2 `OpenCodeClient`
  (session/prompt/message/active/interrupt/permission reply/catalog/events), `OpencodeStatus.version`,
  and removal of pinned installer/download/managed binary code.
- `agent_engine_routes.rs`, `routing.rs`, `curated_parts/core.rs` — removed one-click install
  route/action; OpenCode catalog install kind is `system`.
- `agent/engine_parts/helpers.rs`, `assets.rs` — engine descriptor and health expose the
  actual system version/path.
- `ui/src/ai/AgentsTab.tsx`, `AiSettingsDialog.tsx`, `ui/src/types/runtime.ts`, `ui/src/api.ts`
  — no install button/API; runtime status line shows system binary path and actual version.
- Tests: `opencode_v2_tests.rs` (v2 normalization/events/config/catalog/permission reply and
  failed-spawn cleanup), `opencode_permission_tests.rs`, updated config/health/permission
  tests and modularity debt ceilings.
## Spill/temp cleanup (2027-01-02, D-165)

- **Failed-spawn cleanup** - `spawn_sidecar` wraps its per-scope temp directory in
  `agent::temp_dirs::DirCleanupGuard`, writes a `.owner` pid marker and disarms the guard only
  after health succeeds; all spawn/exit/incompatible/timeout error paths drop the entire
  directory. `prune_stale`/`prune_stale_in` moved to `agent/temp_dirs` behind unchanged
  wrappers in `opencode.rs`.
- **Dead-owner sweep** - `fnscope_agent::temp_owner::sweep_dead_at` removes `.owner` dirs whose
  pid is no longer alive; workspace startup sweeps `fnscope-opencode` and `fnscope-engines`
  (plus spill) before the legacy age prune.
- **Trace rotation** - `agent/trace.rs` rotates plain `fnscope-trace.log` mirrors to `.1`
  before crossing `TRACE_LOG_CAP_BYTES` (1 MiB), covering both OpenCode and external engines.
- **Docs/drift** - contract section 77, drift row D-165 and origin pack
  `docs/features/workspace-spill-cleanup/` record the change; verification remains pending
  orchestrator gates.

## Known limits

- Native MCP calls use `permissions` rules in the generated OpenCode v2 config and do not
  consult fnscope's `full`/`limited` access gate yet.
- Browser/UI frontend tools are not exposed through the stateless MCP endpoint.
- Image attachments are rejected in the OpenCode path.
- OpenCode uses its own provider/model configuration; optional `FNSCOPE_OPENCODE_MODEL`
  overrides it per process.
- Polling adds ~300ms latency; reasoning/text arrive from v2 events with local timing
  fallbacks when v2 omits part clocks.

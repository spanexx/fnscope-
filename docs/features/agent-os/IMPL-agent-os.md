# IMPL — Agent OS (detachable runtime kernel)

Stack layers (each its own worktree/branch/PR on top of the previous):

| Layer | Branch | Scope |
|---|---|---|
| 0 (existing) | `feat/opencode-sidecar` | OpenCode sidecar, remote MCP, traces, initial settings/UI |
| 1 | `feature/agent-os-kernel` | Store engine_sessions + engine registry/kernel + Built-in/OpenCode/External drivers + AI settings/health/engines API + tests |
| 2 | `feature/opencode-driver-native` | Unified provider settings config, SSE streaming, permission bridge, UI tools in MCP bridge + tests |
| 3 | `feature/agent-os-lifecycle` | One-click install/discovery, cleanup lifecycle, visible session log API/UI/export + tests + surfaces |
| 4 | `feature/agent-os-trust` | Trust-layer fixes from the live limited-access exports (consoles, live UI, cancel/hydration, draft schema, Python invokeFn, permission rows) |
| 5 | `feature/agent-os-native-guidance` | Shared native fnscope guidance for every engine + automatic MCP-vs-CLI A/B runner |
| 6 | `feature/agent-os-catalog-settings` | Curated one-click agent catalog, unified Engine/Model/Thinking selector, context-ceiling relabel/hide |

## Phase 0 — docs + pre-sim
- [x] GRILL-agent-os.txt locked
- [x] simulate-pre.sh (design simulation)
- [x] PRD-TRD-agent-os.md
- [x] IMPL-agent-os.md (this file)

## Phase 1 — Kernel / detachable engine registry
- [x] `fnscope-store`: schema 17 `engine_sessions`, migration backfill from `opencode_sessions`,
      engine-session methods, tests (monotonic/overwrite/cascade/legacy delegate).
- [x] `agent/engine.rs`: capabilities/descriptor/manifest/status; external manifest loading
      from ai config dir `engines/*.json`; registry with builtin + opencode + external entries;
      preference normalization (auto/builtin/opencode/<engine-id>) and selection; tests for
      normalization, registration, manifest validation, external NDJSON scripted engine.
- [x] External NDJSON driver: spawn, send turn, map `session`/`event`/`final`/`error`,
      persist engine session, trace, seal, cancel/timeout; tests with a scripted adapter.
- [x] Trace/log path helper for engine turns; trace includes engine id on `turn.start`.
- [x] lib.rs wiring: AppState owns registry; assistant dispatch selects active engine
      (external/opencode/builtin); health + AI settings use registry; new `GET /api/agent/engines`;
      reload applies preference to registry; builtin tests remain deterministic.
- [x] ai_settings: preference accepts `auto|builtin|opencode` + safe external engine ids;
      normalization/preserve tests; existing tests updated.
- [x] Update `opencode.rs` session methods to engine id `opencode`; existing tests pass.

## Phase 2 — OpenCode driver: settings, SSE, permissions, UI tools
- [x] Provider config generation from saved AI settings: custom provider `fnscope`, env key
      substitution, model; tests inspect generated JSON and no key in config; verify with local
      `/config` response where practical.
- [x] SSE event client: blocking reader thread/channel, event parsing, cancel/timeout; unit
      tests for parser and `TurnState::observe_event` (thought deltas, tool transitions, todos,
      step-finish, duplicate suppression).
- [x] Turn loop: SSE-first with throttled poll reconciliation/fallback; cancel seals cancelled;
      trace `sse.*` stages.
- [x] Permission bridge: emit `PermissionAsked`/`PermissionReplied`, consult fnscope policy
      (full/limited/plan) + `permission::wait`, POST OpenCode reply, persist always rules;
      config `permission` asks for mutating/risky tools; unit tests for mapping and reply.
- [x] MCP/UI tools: `McpContext` gets active turn scope id + live UI bridge; `list_tools`
      includes frontend tools; registry built with real bridge; test lists `ui.*` and
      dispatches a UI tool through a MockBridge while an OpenCode turn is active.

## Phase 3 — Lifecycle, provisioning, visible logs
- [x] Discovery order adds sibling binary + per-user engines dir; pinned version constant;
      install endpoint + downloader/unpack (or verified download) with tests using local file
      fixtures; descriptor reports installed path.
- [x] Cleanup: process-tree kill, temp dir removal, active turn cleanup, `cleanup_project`,
      `shutdown_all`, `prune_stale` at startup; wire scope delete + server shutdown; tests for
      cleanup and stale prune; live verify no `opencode serve` left.
- [x] `GET /api/scopes/{id}/assistant/engine`: engine descriptor + mapped external session.
- [x] UI: engine selector from registry, one-click install button/progress, engine pill +
      shortened copyable session id + session log/trace drawer, export runtime/session; tests
      (pure formatting, api types, export builder, AI selector behavior where unit-testable).
- [x] Docs update (`PRD-TRD`/`IMPL` delivery notes), drift entries if locked prior docs changed,
      goal ledger appended, `simulate.sh` post-impl, drift review report (subagent), reconcile.

## Phase 4 — Gates + stack
- [x] `cargo fmt --all -- --check`, `cargo test --workspace`, `bash ui/build.sh`,
      `npm --prefix ui test` (166 passed), `npm --prefix ui run check` (`UI_CHECK_OK`),
      `bash scripts/check-culture.sh` (`CULTURE_OK`).
- [x] Commit each layer green, push, open PR, register native `gh stack` chain; never merge.
- [x] Rebuild/install surfaces where feasible and run `bash scripts/check-surfaces.sh`; verify
      desktop window + live smoke.

## Phase 5 — Trust layer (layer 4, `feature/agent-os-trust`)
- [x] Windows agent-runtime spawns hide consoles (`CREATE_NO_WINDOW` in `agent/process.rs` used by
      OpenCode sidecar, taskkill, external adapters and npx typecheck).
- [x] Live UI: `ThoughtStarted`/`ThoughtDelta` count as scope work; tool proposals stay queued
      until `ActionStarted`; interim prose flushes before tool work; EventSource keyed by scope
      id; reconnect/busy poll discovers new assistant scopes; `ResizeObserver` snap-to-bottom and
      thought auto-follow.
- [x] Cancellation: `run_sidecar_turn` returns `cancelled` without `FinalReply`; UI rehydrates
      the durable archive after Stop/error.
- [x] Schema/capability/approval: draft `kind` required in typed schema; Python stateful class
      sequences in `workspace.invokeFn` (harness + tests); canonical permission previews/actions;
      permission/tool row merge and benign 404 replies.
- [ ] Full gates, commit Layer 4 green, push, stack registration.

## Phase 6 — Native guidance + A/B runner (layer 5, `feature/agent-os-native-guidance`)
- [x] Shared native fnscope guidance source (`agent/guidance.rs`) used by OpenCode (system field
      on the prompt request), external engine turn requests (`system` + `FNSCOPE_TOOL_TRANSPORT`)
      with mode rules; tests for presence/content and no keys in temp files.
- [x] Automatic MCP-vs-CLI A/B runner (`agent/ab.rs`, `POST /api/agent/ab`) runs isolated fixture
      copies through both transports and reports validity, failures, tool volume, thoughts,
      latency and trace volume with a deterministic winner; unit tests with a scripted adapter
      prove both arms execute with shared guidance.
- [ ] Full gates, commit Layer 5 green, push, stack registration.

## Phase 7 — Catalog + unified settings (layer 6, `feature/agent-os-catalog-settings`)
- [x] Curated agent catalog metadata/API (`GET /api/agent/catalog`) with OpenCode, Codex, Claude
      Code, Kimi and custom external adapter entries; honest install kinds/hints (OpenCode pinned
      one-click installer; external CLIs require a fnscope-agent-v1 adapter).
- [x] Unified Engine/Model/Thinking selector backed by provider `/models` and cached OpenCode
      `/provider` variants; `thinking` persists in `ai.json` and reaches OpenCode as `variant`;
      context-budget controls relabel (`fnscope prompt budget`) and hide/replace for non-Built-in
      engines; UI/unit tests.
- [ ] Full gates, commit Layer 6 green, push, surfaces rebuild/verify.

## Phase 8 — Project-scoped execution isolation (D-48 follow-up)
- [x] Store schema v18: `agent_scopes` PK `(session_id, id)`, `agent_events`/`agent_traces`
      carry `session_id`, composite foreign keys/cascades, migration from v17 preserving rows,
      session-scoped open/append/list/seal/trace/forget methods and tests.
- [x] Stream isolation: `StreamEvent.sessionId`, route filters by the route scope's assistant
      session + optional `scopeId`; UI EventSource keyed by project + scope and clears live maps
      on project switch; route test proves foreign-session `s2` frames are dropped.
- [x] Permission isolation: pending key includes assistant session; reply route resolves the
      project's session; unit test proves another session cannot answer a pending ask.
- [x] Gates: `cargo test -p fnscope-store --lib` (60 passed), `cargo test -p fnscope-server
      --lib` (312 passed), `cargo fmt --all -- --check`, UI 171 tests + `UI_CHECK_OK`,
      `CULTURE_OK`; surfaces rebuilt/installed and `SURFACES_OK`; live Test3/new-project smoke.

## Verification commands
- Store: `cargo test -p fnscope-store engine_session`
- Kernel/server: `cargo test -p fnscope-server agent::engine`
- OpenCode driver: `cargo test -p fnscope-server agent::opencode`
- UI: `npm --prefix ui test`, `npm --prefix ui run check`
- Full: `cargo fmt --all -- --check && cargo test --workspace && bash scripts/check-culture.sh`

# fnscope — System-Wide Orchestrator: Grounded Master Specification

Status: grounded source of truth for the Era A and Era B waves.
Baseline: `main` at `cd9751c` (fnscope v0.40.0), 2027-01-01, SQLite schema `38`; Wave 1 implementation adds schema `39` (`STORE_SCHEMA_VERSION`).

This pass was grounded first, then Wave 1 was implemented against the verified tree. Every path, type, table, route, capability and behavior below was checked against the live tree; items that do not exist are marked explicitly as `NOT PRESENT`.

Canonical naming lock:
- **Global Orchestrator** is the system-wide coordinator (Era A target; not present yet).
- **Project Conductor** (also called Main Assistant where prose needs it) is the per-project main assistant session/mode (`owner_key = "main"`, `agent_sessions.session_kind = "main"`). Existing identifiers such as `orchestrator_tools.rs` and `OrchestratorCards.tsx` are legacy internal names and do not rename the Global Orchestrator.

The source prompt's Era B accessibility line is completed as: **per-app allow/deny lists**. The DOM capture in `ui/src/vision/capture.ts` is explicitly **DOM/UI-only**, not OS screen capture.

## How to read this document

- Status tokens: `BUILT` (usable in the current tree), `PARTIAL` (a working subset exists with named gaps), `NOT PRESENT` (no implementation exists), `CONFLICT` (code or docs contradict a requirement or each other).
- The locked API contract remains `docs/contract/rust-api.md`. Existing behavior is described against its current sections, especially sections 52, 53, 58, 64, 66 and 67.
- "Orchestrator" in the target vision means the **system-wide global coordinator**. The per-project main conversation is **Project Conductor**; legacy internal identifiers keep their names, while prompts/comments/docs use Project Conductor.

## Canonical vocabulary (target term vs current repo reality)

| Target term | Current repo reality | Status |
| --- | --- | --- |
| Global Orchestrator (system-wide) | No global coordinator process, session, API or HUD state machine. The per-project main conversation and the durable turn/question/wait/sub-agent tool kernel are Project Conductor features; legacy internal names such as `orchestrator_tools.rs` and `OrchestratorCards.tsx` are retained only as identifiers. | `NOT PRESENT` |
| Project Conductor (Main Assistant) | `assistant_sessions` row per `(scope_id, owner_key = 'main')`; `scope_id` is `session_scope_key(scope)` = canonical project root (or scope id for non-store scopes). Messages live in `assistant_messages`; transcript compaction lives in `assistant_compactions`; pending input lives in `session_inbox`. Main `agent_sessions` label is `Project Conductor`. | `BUILT` per project |
| Worker | Built-in durable `agent_sessions` rows with `session_kind = 'subagent'` and `subagent_messages` queue, created by `agent.spawn`; OpenCode `task` children are per-turn `subagent` rows. There is no worker registry, named specialist profile, scorecard or concurrency lease. | `PARTIAL` |
| Sub-agent | Child scope ids such as `s<n>.<k>`; built-in sub-agents are created by `agent.spawn` (`explore`, `plan`, `build`); OpenCode children come from the native `task` tool. Read-only UI viewer and server-side read-only enforcement exist. | `PARTIAL` |
| Watcher | `watcher_profiles` (global profiles), `watcher_scope_state` (per-project enablement/streak), `agent_sessions` rows with `session_kind = 'watcher'` and `owner_key = 'watcher:<id>'`, plus the durable `watcher_claims` board. | `BUILT` with persistence/daemon gaps |
| Engine | `EngineRegistry` in `crates/fnscope-server/src/agent/engine*.rs`: `builtin`, `opencode`, and external NDJSON adapters manifesting protocol `fnscope-agent-v1`. Active engine is a global runtime preference plus `FNSCOPE_AGENT_RUNTIME` override. | `BUILT`, parity incomplete |
| Skills / strategy | Project-local `.agents/skills/<slug>/SKILL.md`, `.agents/strategy.yaml`, code-bundled built-in skills, legacy `.agents/strategies/*.json`, plus archived custom skills. | `BUILT` for project scope |
| HUD | `LiveOperatorHud` rendered inside the React app; defaults to off; renders only when a project scope is active. | `PARTIAL` |
| Detached window | Tauri secondary webview windows managed by the same desktop process (`fnscope-panel-*`), with shared status bar/route tabs and global shortcuts. | `PARTIAL` |

## 1. The whole vision

### Era A — Build first: non-mouse orchestration

| Capability | Status | Current form |
| --- | --- | --- |
| Managed background OS service housing the global Orchestrator | `NOT PRESENT` | The server lives in the CLI process (`fnscope open`) or inside the Tauri process (`WorkspaceServer::start` in `apps/desktop/src-tauri/src/main.rs`). There is no `crates/fnscope-daemon`, no `fnscope service` CLI group and no autostart installer. `docs/features/persistent-service/PRD-TRD-persistent-service.md` is explicitly `Status: Planned`. |
| Temporal clock and receipts ledger | `NOT PRESENT` | Only scattered row timestamps (`turns`, `assistant_messages`, `watcher_claims`, `watcher_scope_state`, `durability_journal`, etc.) and a UTC date string in the prompt footer exist. There is no clock/receipts service, no `last_edit`/`last_test_pass`/`last_watcher_nudge`/`last_user_input`/`last_worker_run` API, and no cadence/budget ledger. |
| Global vs workspace skill resolution | `BUILT` (Wave 3, schema 40) | Project `.agents/skills` plus user-global `<store-dir>/skills`, `global_skills`/`skill_promotions` tables, propose/approve/reject promotion gate, project > global > builtin precedence with conflict provenance and Plan UI panel (contract §70, decision 0014). Per-worker skill mix remains Wave 4. |
| Project-scoped read-only Watchers | `BUILT` with gaps | Real watcher profiles, per-project enablement, deterministic checks, read-only engine turns, verdict parsing, countdown/auto-continue, durable claims, coordination and UI panels exist. They require a stored project scope and the running workspace server; countdown presence is in memory. |
| Multi-instance specialist Workers with their own sub-agents | `PARTIAL` / `BUILT` registry (Wave 4, schema 41; Wave 7 runtime) | Built-in `agent.spawn/send/inspect/wait/compact/close` plus Wave 4 worker profiles (`worker_profiles`), assignments/scorecards (`worker_assignments`), concurrency leases (`worker_leases`), per-worker skill mix via Wave 3 precedence, pause/resume, profile allowed tools, nested worker spawning and `/api/worker-profiles` + `/api/scopes/{id}/workers`. Wave 7 adds durable worker-owned transcript history, `AssistantBackend::worker_backend` model/thinking retargeting (isolated `OpenAiAssistant` copy, fallback shared backend) and bounded `agent.wait`. Still missing: git worktree/branch locking and durable cross-turn worker waits. |
| Lightweight closed-circle HUD + detached window | `PARTIAL` | In-app Live Operator HUD exists and can pop the Assistant panel into a Tauri secondary window. It requires a project scope, defaults off, is not an OS-level always-on-top/tray surface, and cannot exist when the fnscope desktop/CLI process is not running. |
| Move into project / break out to global home | `NOT PRESENT` | `ScopeRegistry` lists stored projects and the UI keeps a `scopeId`; there is no global home state, no active/recent-project orchestrator registry, no cross-project worker/project overview, and the HUD is hidden when `scope` is null. |

### Era B — Build last: desktop / mouse control

`NOT PRESENT` as host capability. The only visual machinery today operates on fnscope's own web UI:

- `ui/src/vision/capture.ts` captures `#fnscope-canvas` or `#fnscope-drawer` as a JPEG using `html-to-image`; it does not capture the OS desktop or other windows.
- `ui/src/assistant/screenSnapshot.ts` builds a structural snapshot (view, scope, selection, panels, terminal, invoke mode, error, highlight); it is not pixels or an OS window list.
- `app.*` and `ui.*` tools drive fnscope's own React UI over the `UiBridgeTransport` (SSE in browser, Tauri IPC in desktop) and return `ScreenSnapshot` acknowledgements. They do not inject OS mouse/keyboard events.
- There is no OS screen feed, active-window metadata, OCR, redaction hotkey, always-visible recording indicator, input injection, accessibility/UI automation (target boundary: per-app allow/deny lists), `user-input-always-wins` host preemption, or global kill switch.
- `ui/src/vision/capture.ts` is DOM/UI-only capture and must not be described as OS screen capture.

## 2. Core principles and non-negotiables

### 2.1 Detachable kernel ("Agent is the OS")

Status: `BUILT` as an engine seam, `PARTIAL` as uniform capability parity.

- `crates/fnscope-server/src/agent/engine.rs` and `engine_parts/` own `EngineRegistry`, `EngineDescriptor`, `EngineManifest`, `EngineCapabilities` and the external NDJSON driver for protocol `fnscope-agent-v1`.
- Built-in, OpenCode and external engines all plug into the assistant turn route (`answer_in_scope_with_turn` in `crates/fnscope-server/src/lib.rs` branches on the active engine).
- fnscope owns the SQLite store, event/SSE stream, tool registry, permission gate, turn controller, UI and session tree.
- Parity gaps that constrain the principle:
  - Main-route image attachments are accepted only by the built-in engine; OpenCode and external engines return explicit 400 "image attachments are not supported ... yet".
  - Durable built-in sub-agents (`agent.spawn/...`) exist only in the built-in registry. `McpContext::registry` in `agent/mcp_bridge_registry.rs` creates `OrchestratorTools` with `subagent: None`, so external engines do not get durable sub-agent spawn tools. OpenCode uses its native `task` tool and registers read-only child rows.
  - Wave 1 aligns built-in `EngineCapabilities.subagents = true` in `engine_parts/helpers.rs` and `engine_parts/details.rs` with its registered `agent.spawn/...` tools. Built-in prompt assembly now includes shared runtime rules and Project Conductor rules from `agent/guidance.rs` through `prompt_assembler`; OpenCode and external adapters use `native_guidance_for_engine` with `SubagentMode::Native` only when they actually expose native delegation.
  - Watchers do support all three engine classes (built-in backend, isolated OpenCode sidecar, external adapter declaring `readOnly: true`).

### 2.2 Always-on service != always-on LLM loop

Status: `NOT PRESENT` for the always-on service; no idle LLM busy-polling loop exists today.

- The workspace server stops when the CLI process or Tauri app exits. In desktop, `RunEvent::Exit` calls `server.shutdown()`; in CLI, `launch::serve_with_browser` owns the listener in-process.
- Durable watcher claims and queued/in-flight turns survive in SQLite, but scheduling is process-local:
  - `WatcherPresence` countdowns are in-memory (`watchers/presence.rs`).
  - Wait engines are Tokio tasks started on router build (`agent/waits.rs::spawn_engine`).
  - `TurnController` active/queue maps are in-process (`agent/turns_parts/core.rs`).
  - OpenCode sidecars are process-owned with idle shutdown (`agent/opencode_lifecycle*`).
- LLM calls are triggered by turns, watcher wakes, step-limit classifiers, compaction, etc.; there is no polling LLM loop. However, every clean final seal can wake every enabled watcher for the project and each enabled watcher can run a bounded model turn when its profile allows it. Cadence/token budgets are not tracked globally (only per-session token ceilings, compaction, usage metadata and step caps).

### 2.3 One endless main session (no context bloat)

Status: `PARTIAL`.

- One durable main assistant session exists **per project scope** (`assistant_sessions UNIQUE(scope_id, owner_key)`; `scope_id = session_scope_key(scope)`), with persistent messages, deterministic/LLM compaction, an inbox for queued/steer inputs and reply metadata (`usage_json`, `duration_ms`).
- Sub-agent, watcher and OpenCode child sessions use `agent_sessions` rows and scoped event namespaces; they are not merged into the main transcript.
- Missing: a single global Orchestrator session spanning projects, and any global home state where project graphs/skills are unloaded. Project switching is a `ScopeRegistry` selection in the UI; the store itself is one SQLite database for all projects.

### 2.4 Structured APIs before pixels

Status: `BUILT` for the existing product; Era B host pixels `NOT PRESENT`.

- Primary control surfaces are HTTP JSON/SSE routes, the CLI (`crates/fnscope-cli`), MCP (`fnscope mcp` stdio and the server's `/api/scopes/{id}/agent/mcp` bridge), and typed tools over `fnscope-agent`.
- `app.*`/`ui.*` tools are intentionally limited to fnscope's own UI and return a refreshed `ScreenSnapshot`; they are not a general host-input API.
- There is no host mouse/keyboard or OS accessibility API.

### 2.5 User control and honesty

Status: `PARTIAL` for existing flows; host-capability consent/kill switch `NOT PRESENT`.

- Existing controls: plan vs build mode, full vs limited access (approval prompts, remember-per-session rules, explicit deny rules), per-turn cancellation (`POST /api/scopes/{id}/turns/{turn_id}/cancel` and legacy cancel), human priority over watcher auto-continue, read-only watcher tool allowlists, server-side rejection of writes to non-interactive sessions, and visible recovery cards.
- Watcher/turn stop reasons and watcher findings are surfaced in the UI; failed engines/blocked wakes fail closed with visible findings.
- Missing for the target: explicit per-capability OS consent tiers, host-input preemption and a global kill switch (because Era B is not built), and a truly always-on status surface that the user can inspect/stop (no daemon/service exists).
- Wave 1 resolved the old recovery conflict: `spawn_auto_resume` was removed from router startup. Suspended turns stay parked with their checkpoint until explicit Resume/Discard; only bounded in-process sidecar retry remains for a live turn. See Conflicts and risks and contract section 68.

## 3. Architecture and entity model

### A. System-wide Orchestrator (global service)

Status: `NOT PRESENT`.

What exists:
- One per-OS-user SQLite store (`fnscope_store::default_path()`, overridable with `FNSCOPE_DB`) holding all projects, sessions, watchers, skills, strategies and claims. Schema version `38`, 57 tables in `crates/fnscope-store/src/store/schema.sql`.
- A loopback Axum server (`WorkspaceServer` / `workspace_router`) with scoped routes `/api/scopes/{id}/...`.
- A CLI that starts/serves a workspace, plus `active_server.rs`/`server.json` discovery so CLI writes can forward to a healthy active server (not a service).
- Tauri desktop shell with one `main` window plus detachable panel windows (`fnscope-panel-assistant`, `fnscope-panel-inspector`, `fnscope-panel-terminal`, `fnscope-panel-api-workbench`).
- A Main-window + detached-window route/tab system and global shortcut host.

What is missing:
- `crates/fnscope-daemon` / `DaemonRuntime` / `fnscope-daemon` binary.
- Singleton lock, discovery file with version/token, authenticated loopback API, graceful service lifecycle, health/status/daemon routes.
- Platform autostart adapters (Windows Task Scheduler, Linux/Wayland user unit fallback, macOS LaunchAgent) and `fnscope service install|uninstall|start|stop|restart|status|logs|doctor`.
- A global home/active-project/recent-project orchestrator state; cross-project HUD; ability to open a detached assistant window without the main fnscope app process.
- Tray, always-on-top or closed-circle OS HUD behavior. There is no tray/always-on-top code; the only `tray-icon` occurrence is in the desktop lockfile.

### B. The Clock (temporal context and receipts ledger)

Status: Wave 1 adds a durable store ledger, read-only prompt section and `clock.get` tool (`PARTIAL` service; daemon uptime/global budget enforcement remain later waves).

Verified existing facts:
- `prompt_assembler::environment_block` still appends cwd, OS, UTC date (`chrono::Utc::now().format("%Y-%m-%d")`), workspace root and bounded `git status --short --branch` (up to 12 lines). The new `assistant_context` `clock` section adds local/UTC time, timezone offset, latest receipt ages/summaries and counters; server uptime still depends on Wave 2's daemon.
- Durable timestamps exist on `turns` (`queued_at`, `started_at`, `finished_at`, `updated_at`), `assistant_messages` (`created_at`), `assistant_compactions` (`created_at`, `completed_at`), `durability_journal` (`created_at`), `watcher_claims` (`heartbeat_at`, `expires_at`, timestamps), `watcher_scope_state`, `open_findings`, `agent_sessions`, `subagent_messages`, `session_waits`, `ask_user_questions`, `agent_events`, `agent_traces`.
- Schema 39 adds append-only `work_receipts` (`last_edit`, `last_test_pass`, `last_watcher_nudge`, `last_user_input`, `last_worker_run`) and `cadence_counters` (per-scope + global). Store API: `append_work_receipt`, `list_work_receipts`, `increment_cadence_counter`, `get_cadence_counter`, `list_cadence_counters`, `clock_snapshot_at`, `clock_snapshot`. Hooks write receipts for human input, workspace edits, watcher nudges, worker runs and passing test-like shell commands.
- Usage/budget pieces exist: per-session `token_ceiling` and `compaction_mode`; per-message `usage_json`/`duration_ms`; step-limit auto cap (`3` chunks) and hard cap (`192` steps); `assistant_compactions` token counters; recent-tokens budget setting; generic cadence counters for Wave 5 budget enforcement.

Still missing: a daemon-owned temporal service/uptime clock, automatic provider token/cost accounting into global counters, a global budget enforcement loop, and receipt query routes/UI beyond prompt/tool output.

### C. Skills: repo-scoped vs global

Workspace skills and strategy: `BUILT`.

- Project files: `.agents/skills/<slug>/SKILL.md` and `.agents/strategy.yaml` (`crates/fnscope-store/src/store/skill_helpers.rs`, `skill_adoption.rs`, `skills.rs`, `strategy_manifest_store.rs`).
- Bundled built-in skills live under `crates/fnscope-model/src/skills/` and resolve in memory on `list_skills`/`get_skill` without writing `.agents/skills/`. Built-ins are read-only, code-owned and never archived; explicit `materialize_skill` writes only the selected skill and cleanup removes only fnscope-owned builtin files.
- Legacy strategies: `.agents/strategies/*.json` remain selectable with `source: "legacy"`.
- Strategy precedence:
  - Absent manifest -> built-in default manifest routes (`feature-pipeline` / `surgical-change`), active strategy defaults to `feature-pipeline`.
  - Valid manifest -> auto-activates unless an explicit user selection exists; an explicit selection of another known strategy wins.
  - Invalid manifest -> visible validation error; known stored/default strategy applies; invalid manifest is not selectable.
  - Detach -> removes `.agents/strategy.yaml`, falls back to the default strategy.
- Archive lifecycle: replacing/detaching a manifest archives displaced custom skills by writing the hidden `.fnscope-archived` marker inside their folder and setting `skills.archived = 1`; files and SQLite rows are preserved, excluded from active lists/routing/validation, inspectable and explicitly deletable; removing the marker unarchives on reconcile; built-ins never archive. Contract section 66; routes include `GET/PUT/DELETE /api/scopes/{id}/strategy`, `POST .../strategy/validate`, `GET .../skills/archived`, `/api/strategies`.
- Plan routing validates that a plan skill resolves to an active route or `supporting_skills`; legacy routeless strategies keep older allowance.

Global skills: `BUILT` (Wave 3, schema 40).

- User-global skills live beside the per-user store at `<store-dir>/skills/<slug>/SKILL.md` with `global_skills` rows; reconcile adopts disk edits and prunes deleted folders; global CRUD routes are separate from project skill routes (contract §70).
- Promotion gate: `POST /api/scopes/{id}/skills/{skill_id}/promote` snapshots an active project skill into a `proposed` `skill_promotions` row; explicit `POST /api/skill-promotions/{id}/approve|reject` decides it. Approval writes/updates the global skill with `sourceProjectRoot`/`sourceSkillId` provenance and refuses a different-source same-name/slug conflict; no agent tool can approve.
- Precedence: project > global > builtin by folder slug; `GET /api/scopes/{id}/effective-skills` returns winning entries with `source`, `shadows` and conflict rows (`winnerSource/winnerId/shadowedSource/shadowedId`); `list_skills`, `get_skill`, active skill resolution, strategy bindings, `skill.list` and goal context include global skills.
- UI: `GlobalSkillsPanel` in the Plan tab lists effective sources, conflicts, Promote actions and pending promotion Approve/Reject controls.
- Still missing (Wave 4): per-worker assignment of a global+workspace skill mix (`agent.spawn` only takes description/prompt/subagentType/model/thinking, and the worker inherits the parent's runtime context/system rather than resolving a skill set).

### D. Workers (Orchestrator-managed specialists)

Status: `PARTIAL` — generic durable built-in sub-agents exist; the target Worker registry/model is `NOT PRESENT`.

Verified existing facts:
- Tables: `agent_sessions` (fields: `id`, `project_scope_id`, `session_kind`, `parent_session_id`, `parent_action_id`, `owner_key`, `engine_id`, `external_session_id`, `event_scope_id`, `label`, `interaction_mode`, `model`, `thinking`, `status`, timestamps) and `subagent_messages`.
- Built-in tools: `agent.spawn`, `agent.send`, `agent.inspect`, `agent.compact`, `agent.close` in `crates/fnscope-server/src/agent/subagents/mod.rs`; worker loop in `worker.rs`.
- `agent.spawn` args: `description`, `prompt`, `subagentType` (`explore | plan | build`), optional `model`, `thinking`. `explore`/`plan` get `interaction_mode = read_only`; `build` gets `supervised`. Built-in spawn records `engine_id = "builtin"`, `owner_key = "subagent:<pid>-<counter>"`, `parent_session_id = parent`, `parent_action_id = tool call id`, and enqueues the first message.
- Multiple workers can exist concurrently (process-global active set; one worker thread per session draining `subagent_messages` in FIFO order). No concurrency cap exists.
- Lifecycle primitives present: `spawn`, `send`, `inspect` (session row + messages + active flag), `compact` (appends a `subagent_compact` durability journal entry and marks idle; does not trim/rewrite the message queue), `close` (cancels the worker token and marks `cancelled`).
- On server start, `agent::subagents::suspend_all` marks dangling running sub-agent rows `suspended`; they are not auto-resumed.
- OpenCode children: native `task` tool parts with a child session id register `agent_sessions` rows with `session_kind = "subagent"`, `engine_id = "opencode"`, `interaction_mode = "read_only"`, `owner_key = "subagent:<child_id>"`, and `event_scope_id = s<parent>.<k>`. They are per-parent-turn children; parent cancel aborts them.

Gaps against the target:
- No `WorkerRegistry`, named specialist profiles (e.g. reusable `review`/`impl`/`research` profiles), user-editable strengths/weaknesses/allowed-tools/isolation policy, `maxConcurrent`, or durable runtime scorecard metrics (retries, pass rate, escalations, cost).
- Wave 4 adds worker profiles, assignments, leases and skill mix; Wave 7 applies stored `model`/`thinking` through `AssistantBackend::worker_backend` when the backend supports retargeting (isolated `OpenAiAssistant` copy) and otherwise falls back to the shared parent `AssistantBackend`. System prompt, project context and cancel token are still borrowed from the parent runtime.
- Worker turns are not independent sessions in practice: `worker.rs` calls `execute_scope_with_ui` with `session_id = parent_session_id`, `history = []`, and the parent's `context` + worker label; the child has its own `agent_sessions` row/event scope but no independent transcript history or durable per-worker assistant session.
- The built-in main turn registers durable sub-agent tools regardless of `EngineCapabilities.subagents = false`; descriptors/guidance are inconsistent.
- Nested sub-agents are blocked: `orchestrator.subagent` is only `Some` when `!scope_id.contains('.')`, and worker scopes are `s<parent>.<seq>`; so a worker cannot spawn its own sub-agents.
- Wave 4 adds `agent.pause`/`agent.resume` and worker leases; Wave 7 adds bounded in-turn `agent.wait` for a child's completion. Still missing: scope/worktree/branch locking, durable cross-turn parent waits and `wait.for` worker-targeted wake routing.
- External engines get no durable `agent.spawn/...` tools because the MCP registry passes `subagent: None`.

### E. Sub-agents (inside each worker)

Status: `PARTIAL` for built-in/OpenCode visibility and read-only enforcement; "inside each Worker" `NOT PRESENT`.

- Built-in top-level main turns can spawn sub-agents (`agent_sessions.session_kind = 'subagent'`); existing workers cannot spawn nested children (scope-id dot rule).
- OpenCode can spawn children through its native `task` tool; registered as read-only subagent rows, events are forwarded into `s<parent>.<k>`, and parent cancellation cascades. Its registration sets `parent_session_id: None`, using `parent_action_id` and `event_scope_id` as the link.
- Read-only enforcement is server-side: `POST /api/scopes/{id}/assistant` with `targetSessionId` rejects any session whose `interaction_mode != "interactive"` (403); `assistant_entry`/`lib.rs` also documents the watcher path as read-only. Built-in worker `execute_scope_with_ui` sets `read_only = (interaction_mode == "read_only")` and `mode = plan|build`.
- UI: `ui/src/assistant/ActiveSubagents.tsx` + `subagentRail.ts` show a capped, read-only active-subagent rail; `sessionViewer.ts` and `AssistantPanel` show a session breadcrumb/sibling/read-only banner. There is no spawn/steer/close/navigate control in the rail (by design in the current pack).
- Sub-agent inheritance today is partial: system prompt, context, cancel token, project root and access level are borrowed from the parent; Wave 4 adds per-worker skills/allowed tools and Wave 7 adds durable worker-owned history plus `worker_backend` model/thinking retargeting for built-in workers. Per-child independent worktree isolation and durable parent wake remain absent.

### F. Watchers (project-scoped read-only supervisors)

Status: `BUILT` with process/persistence and naming gaps.

Verified existing implementation:
- Store tables: `watcher_profiles` (global profile rows; fields include `id`, `name`, `enabled`, `engine_id`, `model`, `thinking`, `instructions`, `allowed_tools_json`, `mode`, `countdown_seconds`, `presence_aware`, `max_consecutive_turns`, `session_policy`), `watcher_scope_state` (per-project enablement, last session, consecutive turns, last finding), `open_findings`, `watcher_claims`. Two code-owned built-in profiles are seeded: `PLANNING_WATCHER_ID` and `FLOW_WATCHER_ID`.
- Routes: `GET/POST /api/watchers`, `PUT/DELETE /api/watchers/{id}`, `GET /api/scopes/{id}/watchers`, `GET /api/scopes/{id}/watcher-board`, `POST /api/scopes/{id}/watchers/{watcher_id}/enable|run|reset|countdown|chat`, `GET .../session`.
- Modes: profile `mode` is `nudge | auto_continue | audit_only`. Countdown clamped to 5..3600 seconds; max consecutive turns clamped to 1..50; `session_policy` is stored as `persistent`.
- Actual verdict strings are `continue | nudge | halt | complete` (not `auto_continue`; the spec's `auto_continue` is the existing profile mode plus `continue` verdict). Malformed verdict fails closed to `halt`.
- Engines: watcher wake resolves built-in backend, isolated OpenCode sidecar, or external NDJSON adapter only if its manifest declares `capabilities.readOnly`; missing binary/backend fails closed with a visible finding. Built-in watcher turns run `mode = plan`, `access = limited`, `read_only = true`, with the profile's read-only tool allowlist (default 20 read-only tools). A write reported by the engine (`result.wrote`) is refused as `read_only_violation`.
- Triggering: watchers run after a clean non-watcher-origin final seal (project-scoped, serialized per project), manual "Run check now", and direct human chat in the watcher's own session. Deterministic zero-token checks run first (schemas, relations, draft edges, unreviewed graph changes, annotations, planning/flow checks). Loop breakers exist: watcher-origin final seals do not wake watchers; repeated identical `nextPrompt` halts; unchanged unresolved finding sets halt (`watcher-no-progress`); info-only findings complete with no staged prompt; max consecutive turns blocks; human turns preempt/stop countdowns and claims.
- Coordination: pure `WatcherIntent`/`WatcherStateView` in `crates/fnscope-model/src/watcher_intents.rs`; durable `watcher_claims` board in `crates/fnscope-store/src/store/watcher_claims.rs` with one active claim per `(project_scope_id, intent_key)`, one `dispatching|running` claim per project execution lease, monotonic generation fencing, heartbeat/TTL/expiry, idempotent propose, revalidation of freshness at schedule and dispatch, dedupe/supersede/stale/satisfied states and restart expiry. `WatcherCoordinator` logic lives in `crates/fnscope-server/src/watchers/{coordination,presence,verdict,persistence}.rs` and watcher routes.
- Session model: watcher rows are `agent_sessions.session_kind = 'watcher'`, `owner_key = watcher:<id>`, stored `interaction_mode = "supervised"` (effective server-side read-only); `AssistantRequest.targetSessionId` rejects them. Watcher output is compact in the assistant side/watcher strip, not injected into the main transcript.
- Scope boundary: watchers require `scope.project_root` (stored project scope); a manifest-only compatibility scope cannot run them. Profiles are global; enablement is per project; multiple watchers can be enabled on one project (the current implementation wakes all enabled watchers for a final seal, collects all verdicts, and a `halt` vetoes every auto-continue for that seal).

Gaps against the target:
- Countdowns/presence are in-memory and claims expire on restart; nothing runs if the server process is not alive (no daemon). Timer/wake scheduling is not a durable service loop.
- Watchers are not "always available low-cost passive triggers" with configurable event predicates beyond final seal/manual/chat. No event-predicate trigger language or zero-token scheduling across offline periods.
- No global watchers or goal-scoped watcher independent of a stored project; no clock/receipt fields such as `last_watcher_nudge` beyond message/claim timestamps and stop views.
- No direct tool-level proof that a watcher can never spawn workers beyond the read-only flag, allowlist and `SubagentRuntime` gating; the defense is real but spread across `ServerPermission`, `ToolRegistry`, `read_only`, `WatcherProfile` allowlist and `result.wrote` checks.

### G. Core runtime foundation (server-owned)

#### 1. Turn Coordinator

Status: `BUILT` core; `PARTIAL` for worker/wake semantics.

- `turns` table fields: `id` (`trn_<hex>`), `project_scope_id`, `owner_key`, `origin`, `owner_kind`, `status` (`queued | running | waiting | suspended | completed | interrupted | failed | cancelled`), `queued_at`, `started_at`, `finished_at`, `assistant_session_id`, `user_seq`, `assistant_seq`, `scope_id`, `error`, `updated_at`.
- `crates/fnscope-server/src/agent/turns_parts/` owns `TurnController`: per-`(project_scope_id, owner_key)` one active turn, FIFO queue, human priority over watchers; `OwnerKind` is `Human | Watcher | Subagent | System`; `TurnInfo` serializes `queuePolicy`/`interruptPolicy`:
  - human: `preempt_watchers` / `human_priority`
  - watcher: `queue` / `preemptible`
  - subagent: `queue` / `parent_cancel`
  - system: `queue` / `cancelled_on_restart`
- `TurnLease` owns cancel token, bound archive scope, outcome; release wakes next queued turn. Active/queued maps are process-local; rows are durable.
- Routes include status and turn-targeted cancel: `/api/scopes/{id}/assistant/status`, `/api/scopes/{id}/turns/{turn_id}/cancel`, legacy `/assistant/cancel`.
- Conversation keys in practice: `main` (human + watcher auto-continue injection) and `watcher:<id>` (each watcher's own lease). Built-in sub-agent workers execute under the parent turn/lease and do not create their own top-level `turns` row; OpenCode children inherit parent turn binding. `OwnerKind::Subagent` is defined in policy/tests but not used as a runtime top-level worker lease.
- Human turns preempt active/queued watcher turns with visible human stop notices; overlapping human turns return 409 before archiving/model call; watcher auto-continue revalidates profile/scope/mode/cap/prompt after waking.
- Gaps/risks: process-local queue/lease; auto-resume conflict below; wait/question follow-up turns go through `answer_via_task` as normal human-priority main turns with `origin = wait:<id>` or no origin; no distinct owner kind for those wakes; wait.for does not force the active turn to end/release its lease (the tool only returns an instruction to finish the turn).

#### 2. Unified Session Tree

Status: `BUILT` for per-project tree and viewer; `PARTIAL` across engines.

- `agent_sessions` is the fnscope-owned tree with `session_kind` (`main | subagent | watcher` convention), `parent_session_id`, `parent_action_id`, `owner_key`, `engine_id`, `external_session_id`, `event_scope_id`, `label`, `interaction_mode` (`interactive | read_only | supervised`), `model`, `thinking`, `status`, timestamps. Current unique index is `(project_scope_id, owner_key, engine_id) WHERE owner_key IS NOT NULL` (schema 38 migration from owner-only).
- Every main ask upserts the main row; subagents/watchers/OpenCode children get rows. Events live in `agent_events` keyed by `(session_id, scope_id)` with related `agent_scopes`/`agent_traces`; assistant transcripts live in `assistant_sessions` + `assistant_messages`.
- Routes: `GET /api/scopes/{id}/sessions`, `GET /api/scopes/{id}/sessions/{session_id}/events` (supports `?scopeId=s<N>` and `?after=<seq>`), plus scope event/trace routes.
- UI: `ui/src/assistant/sessionViewer.ts`, `ActiveSubagents.tsx`, `subagentRail.ts`, and `AssistantPanel.tsx` session viewer.
- Gaps: tree is project-scoped only; there is no global cross-project session tree. OpenCode child rows set `parent_session_id = None` (linked by `parent_action_id`/`event_scope_id`), unlike built-in subagents which set `parent_session_id`; cross-engine tree parentage is therefore inconsistent. `session_kind` is convention, not a DB check constraint.

#### 3. Durability Journal

Status: `BUILT` partial.

- `durability_journal(id, project_scope_id, assistant_session_id, turn_id, kind, status, checkpoint_json, created_at)`; `TurnLease::checkpoint` appends rows; `recovery::checkpoint_request` saves the full request JSON after the archive rows exist.
- Startup: `TurnController::new` calls `Store::suspend_dangling_turns()`; `routing::build_router` calls `subagents::suspend_all`, waits engine, session inbox resume. `suspend_dangling_subagent_sessions` marks dangling running subagent rows `suspended`. `Store::discard_turn` is explicit; recovery routes `GET .../turns/suspended`, `POST .../turns/{turn_id}/resume`, `POST .../turns/{turn_id}/discard` exist and UI recovery cards render Resume/Discard.
- Wait durability: `session_waits` rows survive; on wake-engine start, timer/file/event waits are re-armed and `command` waits are failed closed with "server restarted; re-register this command wait". Watcher claims are expired at `AppState::new` with visible notices; stale prompts do not replay.
- Wave 1 resolved the old auto-resume conflict: `routing::build_router` no longer calls `spawn_auto_resume`; `plan_resumes`/`spawn_auto_resume` were removed. Startup leaves turns `suspended` with checkpoints; only explicit Resume/Discard runs them. Bounded in-process OpenCode sidecar retry remains `MAX_SIDECAR_RETRY_ATTEMPTS = 3` while the process stays alive. `turn_recovery_summary` falls back to request checkpoint question/origin when no stored summary exists.

#### 4. Wait / Wake Engine

Status: `PARTIAL`.

- `session_waits` table: `id`, `project_scope_id`, `assistant_session_id`, `owner_key` (Wave 1 schema 39, derived from the target assistant session, default `main`), `turn_id`, `wait_kind`, `predicate_json`, `status`, `wake_payload_json`, `due_at`, timestamps.
- Tools `wait.for`, `wait.list`, `wait.cancel` (`agent/orchestrator_tools.rs`) support kinds `timer` (seconds/milliseconds/at), `file` (path), `command` (command + optional cwd), `event` (name); persisted by `create_session_wait`; `POST /api/waits/event` publishes events; `GET /api/scopes/{id}/assistant/waits` lists active waits for the main session; `POST .../waits/{wait_id}/cancel` cancels.
- `agent/waits.rs::spawn_engine` runs Tokio tasks; `finish_session_wait` atomically marks fired/cancelled so duplicate firing is prevented; timer capped at 7 days. File wait watches the project root directory; command wait shells out via `cmd /C` or `sh -lc`; event waits use a process-local broadcast channel. Wake calls `answer_via_task` on the scope with a follow-up prompt.
- Gaps: wait engine is in-process; wake targets the scope's main session rather than an arbitrary worker/watcher session; wait.for only returns an instruction to end the turn (it does not terminate/release the turn automatically); command waits are shell execution predicates and must be covered by the future consent/sandbox policy; `wait.list` HTTP route filters to the main assistant session only.

#### 5. Structured Ask-User Tool

Status: `BUILT` for main session workflow.

- `question.ask` tool (`agent/question_tool.rs`) persists `ask_user_questions` rows and emits question events; table fields include `assistant_session_id`, `owner_key` (Wave 1 schema 39), `question_json`, `status`, `answer_text`, `answer_choice`, `answers_json`, `answered_at`. Tool payloads and list routes expose `sessionId` and `ownerKey`.
- Routes: `GET /api/scopes/{id}/assistant/questions`, `POST .../questions/{id}/answer`, `POST .../questions/{id}/reject`; answers are single-use; answer/reject publishes resolution; answer resumes via `answer_via_task` with formatted answer prompt; duplicate/invalid state returns 409/400/422. UI: `QuestionDock.tsx`, `OrchestratorCards.tsx`, `questionModel.ts`.
- Gaps: list/answer routes resolve the main assistant session only; no per-worker or per-watcher question inbox; answer resumes the scope's main session, not a specific target session.

#### 6. Cache-Friendly Prompt Assembler

Status: `BUILT` with limited volatile context.

- `agent/prompt_assembler.rs` exposes `static_header(base, mode, code_mode)` (stable identity/mode/code-mode rules) and `dynamic_footer(context, workspace_root, capabilities, advertised, code_mode)` (context, environment, project instructions, capability directory/callable tools). Wave 1 adds shared runtime rules (`guidance::shared_rules`) to non-code static headers and Project Conductor rules (`guidance::conductor_rules`) to non-code dynamic footers selected from advertised `agent.spawn`. `FenceModel::static_instructions` in `agent/model.rs` calls both; OpenCode/external engine paths use `agent/guidance.rs::native_guidance*`/`native_guidance_for_engine` with `ToolMode`.
- Project instruction files read: `AGENTS.md`, `.agents/goals/GOAL.md`, `GOAL.md`, clipped to `MAX_INSTRUCTION_CHARS = 6_000` each.
- Wave 1 also injects a low-priority `assistant_context` `clock` section with local/UTC time, timezone offset, receipt ages/summaries and counters; model tool `clock.get` returns the full `ClockSnapshot`.
- Gaps: daemon uptime / global cost accounting / budget enforcement are future work; no global skills or worker/Project Conductor profile dynamic layer beyond conductor rules; `dynamic_footer` includes `git status` via a spawned process and the clock section changes per turn, so cache stability for those parts still depends on the volatile tail ordering.

#### 7. State / Sandbox Isolation

Status: `PARTIAL`.

- Modes: `plan` and `build` only (`agent/mode.rs`; HTTP rejects any other mode). Wave 1 aligns store/contract comments and treats legacy archived `orchestrator` scope mode as `build`. Access: `full` and `limited`; `limited` pauses for approval on shell/write/generate/delete tools, supports remember rules and explicit deny rules; `ServerPermission` is per session/scope/mode/access with `allowed_tools` and `read_only`.
- Workspace file tools are confined to registered project roots; runner processes are bounded (time/memory/output) with optional Docker container sandbox (`FNSCOPE_SANDBOX=docker`); PTY sessions are shared through `terminal::SessionRegistry`; OpenCode sidecars have idle shutdown and process-tree cleanup.
- Server binds `127.0.0.1` by default (`--host` can override); `http_guard::security_guard` rejects foreign Host/Origin and cross-site Sec-Fetch-Site. There is no bearer-token authentication, no daemon discovery token, no token file/ACL, no authenticated SSE/mutations and no loopback auth bootstrap. Loopback access is currently unauthenticated beyond Host/Origin/site checks.
- No host OS capability permission tiers (screen/input/accessibility) exist; no global kill switch exists.

## 4. Era B (future): desktop and mouse control

Status: `NOT PRESENT`. Do not build in Era A waves; keep the seam capability-gated.

Source requirements that must remain in the design (all unbuilt):

- Screen capture / live feed: active window metadata, frames/OCR, pause/redact hotkeys, unmistakable active indicator — `NOT PRESENT`.
- Input injection (mouse / keyboard): cursor, clicks, scroll, typing, hotkeys, annotations; off by default; human input must immediately preempt (`user-input-always-wins`), plus a global kill switch (e.g. double-Esc) — `NOT PRESENT`.
- Accessibility / UI automation: element trees, focus, window control with **per-app allow/deny lists** — code, schemas and routes `NOT PRESENT`; the remaining detailed policy (matching rules, revocation, audit) must be specified before any Era B plan or contract. `ui/src/vision/capture.ts` remains DOM/UI-only capture.
- Structurally, Era A must leave room for a separately gated host-capability service behind the daemon/tool gateway without letting host control become a default or hidden capability.

## 5. Grounding matrix (what exists vs. what is missing)

| Area | Existing verified pieces | Missing / gaps |
| --- | --- | --- |
| Persistent daemon/service | Per-user SQLite store; `WorkspaceServer`; CLI `server.json` forwarding (`active_server.rs`); desktop in-process runtime | `fnscope-daemon` crate/binary, singleton lock, discovery+version+token, daemon status/shutdown routes, supervisor/orphan reaping, service installer, autostart, `fnscope service ...` |
| Global Orchestrator state | Project registry/scopes; per-project main sessions; store is one DB | Global Orchestrator session/coordinator, global home, active/recent project registry, cross-project worker overview, move-in/move-out state machine |
| HUD / detached window | `LiveOperatorHud.tsx` + `AssistantProvider`; Tauri panel windows; route tabs/status bar/shortcuts | Always-on closed-circle HUD independent of app process; no-project HUD; HUD expand-to-own-detached-window; tray/always-on-top; standalone window without main workspace |
| Clock / receipts | Wave 1 schema 39 `work_receipts` + `cadence_counters`, read-only `ClockSnapshot`, prompt clock section, `clock.get`, receipt hooks; row timestamps; UTC date in prompt footer; usage/duration fields; token ceilings/step caps | Daemon uptime/temporal service, global cost/usage accounting, budget enforcement loop, receipt UI/routes |
| Skills / strategy | Project `.agents/skills`, `.agents/strategy.yaml`, bundled builtins, legacy JSON, archive marker/DB state, validation/routing/API/UI; Wave 3 user-global skills, promotion gate, precedence/provenance/UI (schema 40) | Per-worker skill mix (Wave 4) |
| Workers | Durable built-in `agent.spawn/send/inspect/wait/compact/pause/resume/close`, `subagent_messages`, multiple concurrent workers, OpenCode task children, read-only viewer, Wave 4 profiles/leases/skill mix/nested workers, Wave 7 worker-owned history, model/thinking backend retargeting and bounded wait | Remaining: git worktree/branch locking or per-worker worktrees, durable cross-turn parent waits/wake, cost metrics, independent per-worker worktree isolation |
| Sub-agents | Child sessions, `read_only`/`supervised` modes, server-side POST rejection, ActiveSubagents rail, session viewer, OpenCode child forwarding/cancel cascade | Nested sub-agents inside built-in workers; uniform parentage across engines; per-child skills/tool policy/model/history; per-worker orchestration |
| Watchers | Profiles, per-project enablement, deterministic checks, read-only engines/allowlist, verdict parser, modes `nudge/auto_continue/audit_only`, countdown, claims/fencing/freshness/dedupe/halt veto, manual/chat, compact UI | daemon-owned durable countdown service, event-predicate triggers beyond final seal/manual/chat, global/goal watchers, clock/receipt integration, explicit worker-spawn denial invariant, persistent-service restart behavior |
| Turn coordinator | Durable `turns`, per-conversation active+FIFO queue, owner kinds/policies, human preemption, scoped cancel, status, leases, durable checkpoints; startup stays parked with explicit Resume/Discard | Process-local queue/lease; worker top-level turn lease unused; wait/question wake owner semantics; wait.for forced lease release |
| Session tree | `agent_sessions`, `assistant_sessions`, `agent_scopes/events/traces`, tree routes, read-only viewer, unique per owner+engine | Cross-project tree, OpenCode `parent_session_id` null, global Orchestrator session, deeper parent/child enforcement |
| Durability/recovery | `durability_journal`, request checkpoints, suspend/discard/resume routes, startup sweeps, command-wait fail-close, watcher claim expiry, sidecar idle cleanup; no startup auto-resume after Wave 1 | No daemon-owned recovery sweep; no cross-process recovery; bounded in-process sidecar retry remains |
| Waits / questions | Durable `session_waits`, `ask_user_questions`; timer/file/command/event waits; `question.ask`; answer/reject/cancel; UI cards; Wave 1 `owner_key` + `sessionId` metadata | Process-local wake engine; list/answer routes still main-session scoped; wake targets main; no forced turn release; per-worker/watcher target routing deferred to Wave 4 |
| Prompt assembly | Static header + dynamic footer, project instructions, capability directory, external/OpenCode guidance; Wave 1 shared + Project Conductor rules, clock section | Global skills/worker profile dynamic layer; daemon uptime/receipts beyond store snapshot; prompt cache impact of volatile clock/git footer |
| Engine kernel | `EngineRegistry` builtin/opencode/external `fnscope-agent-v1`; Wave 1 built-in `subagents:true`, capability-gated guidance (`SubagentMode`), pre-archive image capability check, external `image` request field; OpenCode sidecar pool/idle shutdown; watcher three-engine support | Durable external sub-agent rows/`agent.spawn` parity; OpenCode image support; daemon-owned sidecars; uniform feature contract beyond documented parity |
| Permissions/security | plan/build, full/limited approvals, deny rules, workspace containment, Docker sandbox option, loopback default, Host/Origin/site guard, turn cancel, watcher read-only | Per-install auth token/ACL for daemon/mutations/SSE; host capability consent tiers; host input preempt/kill switch |
| Era B host control | Only fnscope-internal DOM screenshot (`ui/src/vision/capture.ts`), `ScreenSnapshot`, `app.*`/`ui.*` bridge | OS screen feed, OCR/redaction, input injection, accessibility, active indicator, host preemption/kill switch; source input truncated |

## 6. Conflicts and risks (Wave 1 outcomes + remaining risks)

Resolved in Wave 1 (drift D-150..D-152, contract §68):

- **D-150 — Silent auto-resume contradicted no-silent-auto-execution.** Removed startup `spawn_auto_resume`/`plan_resumes`; suspended turns remain parked with checkpoints and explicit Resume/Discard; bounded in-process sidecar retry remains `MAX_SIDECAR_RETRY_ATTEMPTS = 3`. Tests: `tests/part26.rs::suspended_turn_stays_parked_after_router_start`, `suspended_routes_surface_checkpoint_and_discard_explicitly`, `agent/recovery_tests.rs::suspended_turns_are_not_planned_for_automatic_resume`.
- **D-151 — Engine capability/guidance/image mismatch.** Built-in `subagents: true`; `SubagentMode` + `conductor_rules`/`shared_rules`/`native_guidance_for_engine`; built-in prompt uses shared + conductor rules from advertised tools; OpenCode/external use Native only for native delegation; external request gains `image`; `image_engine_error` rejects unsupported images before archive; external sub-agent parity documented as guidance/capability-only in Wave 1.
- **D-152 — Naming/mode drift.** Canonical vocabulary is Global Orchestrator vs Project Conductor; `agent_sessions` main label, prompts, comments and watcher instructions say Project Conductor; modes are `plan|build` only and legacy scope `orchestrator` reads as `build`.
- **Source input truncation closed.** Era B accessibility boundary is completed as per-app allow/deny lists; `ui/src/vision/capture.ts` is labeled DOM/UI-only.

Remaining risks (not Wave 1):

1. **Durable built-in "workers" are partially independent persistent sessions.** Waves 4 and 7 add profiles, leases, skill mix, pause/resume, nested spawning, worker-owned durable history, per-worker model/thinking backend retargeting and bounded `agent.wait`. Workers still borrow the parent session id/context/system/cancel token; `agent.compact` only journals; no durable cross-turn parent wake, no git worktree/branch locks or per-worker worktrees.
2. **Wait/wake and question routes still default to the main session.** Wave 1 stores `owner_key`/`sessionId` metadata, but `wait.list`, question listing/answering and `wake_session` still resolve the scope's main session; `wait.for` only tells the model to end the turn and does not force lease release. Per-worker/watcher routing remains Wave 4.
3. **Watcher durability/cadence independence still requires the daemon.** Countdowns live in `WatcherPresence`, claims expire on restart, profiles are global with per-project enablement, and every enabled watcher can trigger a bounded model call after each clean final seal until Wave 5 enforces the budget ledger.
4. **No inbound auth for a service/daemon.** Current HTTP has Host/Origin/site checks only; no per-install bearer token/ACL/authenticated SSE/daemon discovery handshake. `server.json` is a forwarding hint. Wave 2 prerequisite.
5. **HUD/detached windows are app-bound.** `LiveOperatorHud` requires a project and defaults off; expand opens the drawer; Tauri panel windows share the desktop process; closing app/CLI stops the server. No tray/always-on-top/standalone HUD (Wave 2).
6. **Global Orchestrator service and global home remain absent.** No `fnscope-daemon`, service installer, autostart, global project/worker overview, global session or move-in/out state (Wave 2; service docs still `Status: Planned`).
7. **Worker registry/leases, per-worker skill mix and runtime independence are partially delivered (Waves 4 and 7).** Wave 4 adds specialist profiles, assignments/scorecards, concurrency leases, per-worker skill mix, pause/resume and nested workers (contract §71); Wave 7 adds worker-owned durable history, per-worker model/thinking backend retargeting and bounded `agent.wait` (contract §74). Git worktree/branch locks and durable cross-turn worker waits remain follow-up work.
8. **Store is one per-OS-user SQLite DB (schema 39, 59 tables).** New `work_receipts`/`cadence_counters` are cleaned for canonical and derived project keys on forget; global rows remain. Windows and WSL keep separate stores unless `FNSCOPE_DB` points both at one file.
9. **Recovery/leave-behind risk on process exit remains.** Desktop shuts the in-process server down on `RunEvent::Exit`; CLI owns the server in its terminal process. Only SQLite rows/claims survive; no daemon supervisor yet.
10. **Era B host execution remains NOT PRESENT (policy seam delivered in Wave 6).** Schema 42 and `/api/host/capabilities` now provide default-deny policy, per-app allow/deny matching, kill switch and audit (contract §73); actual OS screen capture, input injection, accessibility automation, desktop consent UI and kill-switch hotkey remain future work.
11. **External image/durable-subagent parity is partial.** External adapters can opt into `images: true` and receive `image`, but durable external child-session rows and fnscope `agent.spawn` via MCP are not implemented; OpenCode still rejects images.

## 7. Primary evidence map

- Crate map and architecture: `Cargo.toml`, `crates/fnscope-server/src/lib.rs`, `crates/fnscope-server/src/workspace.rs`, `crates/fnscope-server/src/app_state.rs`, `crates/fnscope-server/src/routing.rs`.
- Store/schema: `crates/fnscope-store/src/lib.rs` (`STORE_SCHEMA_VERSION = 39`), `crates/fnscope-store/src/store/schema.sql`, `migrations.rs`, `projects.rs`, `paths.rs`, `durability.rs`, `turns.rs`, `agent_sessions.rs`, `orchestrator_threads.rs`, `clock.rs`/`clock_tests.rs`, `target_session_tests.rs`, `watcher_claims.rs`, `watcher_store.rs`, `watcher_builtins.rs`, `skills.rs`, `skill_adoption.rs`, `strategy_manifest_store.rs`.
- Engine kernel: `crates/fnscope-server/src/agent/engine.rs`, `engine_parts/{core,details,extras,helpers,runtime}.rs`, `agent/opencode*.rs`, `agent/guidance.rs`/`guidance_tests.rs`, `agent/prompt_assembler.rs`, `agent/clock_tool.rs`, `agent/clock_hooks.rs`.
- Turns/recovery/waits/questions: `agent/turns_parts/*`, `agent/recovery.rs`/`recovery_tests.rs`, `agent/waits.rs`, `agent/orchestrator_tools.rs`, `agent/question_tool.rs`, `routes/orchestrator_routes.rs`, `routes/question_routes.rs`, `session/*`, `assistant_entry.rs`, `assistant_context/{clock,assemble,sections}.rs`.
- Sub-agents/workers: `agent/subagents/{mod,worker,tests}.rs`, `agent/opencode_children.rs`, `agent/run/{mod,registry}.rs`.
- Watchers: `agent/watcher.rs` (external-edit poller, not the AI watcher), `agent/watchers/*`, `routes/watcher_*`, `crates/fnscope-model/src/watcher_intents.rs`, store `watcher_*`/`findings.rs`.
- HUD/UI/detached windows: `ui/src/assistant/{LiveOperatorHud.tsx,AssistantProvider.tsx,hud.ts,ActiveSubagents.tsx,sessionViewer.ts,subagentRail.ts,OrchestratorCards.tsx}`, `ui/src/App.tsx`, `ui/src/components/{DetachedWindowStatusBar,MainWindowRouteTabs,GlobalShortcutHost}.tsx`, `ui/src/state/{detachedWindows.ts,useDetachedWindows.ts,panelRecovery.ts,uiState.ts}`, `ui/src/platform/desktop.ts`, `apps/desktop/src-tauri/src/main.rs`.
- Vision precursor (UI-only): `ui/src/vision/{capture,gate}.ts`, `ui/src/assistant/screenSnapshot.ts`, `agent/ui_bridge*`, `agent/tools/app.rs`.
- Service runtime (Wave 2 implemented): `docs/concepts/persistent-service.md`, `docs/features/persistent-service/{GRILL-persistent-service.txt,PRD-TRD-persistent-service.md,IMPL-persistent-service.md,VERIFY-persistent-service.md}`, `crates/fnscope-daemon/`, contract §69, decision 0013.
- Existing feature packs relevant to the kernel: `docs/features/assistant-orchestrator-kernel/`, `orchestrator-wave1/`, `session-tree-watchers/`, `watcher-orchestration/`, `watcher-coordination/`, `step-limit-watcher/`, `live-operator-hud/`, `detached-window-status-shortcuts/`, `detachable-implementation-strategy/`, `persistent-service/`.
- UI-only vs host vision: `ui/src/vision/capture.ts`, `ui/src/assistant/screenSnapshot.ts`, `crates/fnscope-server/src/agent/tools/app.rs`; no OS input/accessibility modules exist.

## 8. Wave 2 delivery update (2027-01-02)

Wave 2 landed the persistent service foundation from the locked `persistent-service` pack:

- `fnscope-daemon` crate: `DaemonConfig`/discovery/lock/token files, `DaemonRuntime` composing
  the existing store and workspace server, startup recovery (`interrupt_dangling_turns`),
  graceful shutdown, `DaemonSupervisor` bounded child cleanup/backoff, and `fnscope-daemon`
  binary.
- Per-install bearer token auth in the server HTTP guard with `/api/health` pid/schema/uptime
  fields, authenticated `/api/daemon/status`, and browser cookie bootstrap via `/?token=`.
- CLI `daemon run` and `service install|uninstall|start|stop|restart|status|logs|doctor`
  façade with Linux/WSL systemd-user/XDG, Windows Task Scheduler and macOS LaunchAgent
  adapters; default `fnscope open` attaches/reuses the daemon with `--foreground` embedded
  fallback; CLI forwarding sends the discovery token.
- Desktop attaches to a discoverable daemon with `?bridge=sse`; embedded mode remains behind
  `--embedded`/`FNSCOPE_EMBEDDED`.

Still open for later waves (not claimed as Wave 2): global Orchestrator home/session,
active/recent project registry and move-in/out state machine, standalone tray/always-on HUD
and detached assistant window without the main process, daemon-owned watcher coordinator ticks
beyond existing presence timers, global skill store, worker registry/leases, and failover
polling/budget enforcement from the Wave 1 clock ledger.

## 9. Wave 3 delivery update (2027-01-02)

Wave 3 resolves the global vs workspace skill gap in schema 40 (contract §70, decision 0014):

- `global_skills` + `skill_promotions` tables and `<store-dir>/skills/<slug>/SKILL.md` user-global
  files with reconciliation, CRUD and provenance;
- effective resolution builtin < global < project with `EffectiveSkills` conflict provenance;
  `list_skills`/`get_skill`/active skill/strategy bindings/`skill.list`/goal context include globals;
- explicit propose/approve/reject promotion gate (no agent approval; conflicts refused);
- additive global CRUD, promotion and effective-skills HTTP routes plus the Plan-tab
  `GlobalSkillsPanel` showing sources, conflicts and pending approvals.

Next wave: Wave 4 worker registry, independent worker sessions, leases/worktree locking and
per-worker global+workspace skill mix; Wave 5 watcher cadence/budget enforcement from the Wave 1
clock ledger.

## 10. Wave 4 delivery update (2027-01-02)

Wave 4 lands the worker registry/lease/skill-mix foundation in schema 41 (contract §71, decision
0015):

- `worker_profiles` with built-in Review/Implement/Research profiles + custom CRUD; `worker_assignments`
  snapshots profile instructions/allowed tools/skill mix and tracks turn/failure scorecards;
  `worker_leases` enforces maxConcurrent concurrency and releases on idle/exit/pause/close/startup.
- `agent.spawn` profile/skills resolution through Wave 3 effective precedence; worker context includes
  profile instructions + skill mix; profile allowed tools passed to worker execution; unknown refs fail
  before queueing.
- `agent.pause`/`agent.resume`, inspection assignment/scorecard, `/api/worker-profiles` and
  `/api/scopes/{id}/workers`, and nested sub-agent spawning for supervised workers (dot guard removed).

Remaining from Wave 4: independent per-worker AssistantBackend/transcript and model/thinking
enforcement, git worktree/branch locks, and reactive parent wait; then Wave 5 watcher cadence/budget
enforcement from the Wave 1 clock ledger.

## 11. Wave 5 delivery update (2027-01-02)

Wave 5 connects watcher wakes to the Wave 1 receipt/cadence ledger (contract §72, decision 0016):

- `WatcherBudgetPolicy` rolling-hour project (`20`), global (`60`) and per-watcher cadence (`30s`)
  defaults with bounded env overrides.
- Automatic `run_watcher_wake` enforces budget before a turn lease/model call; denial records a
  visible fail-closed `watcher-budget` finding and increments `watcher.blocked` (project + global).
- Allowed wakes increment `watcher.runs` (project + global); manual runs bypass caps but count;
  human chat untouched.

Still open: provider token/cost pricing, durable countdown storage, and new watcher event predicates.

## 12. Wave 6 delivery update (2027-01-02)

Wave 6 lands the Era B consent/policy boundary while keeping OS host execution explicitly
`NOT PRESENT` (contract §73, decision 0017):

- Schema 42 `host_capability_policy` (default consent deny, screen capture/input injection/
  accessibility off, per-app allow/deny lists, kill switch) and `host_capability_audit`.
- Pure evaluation precedence kill switch > capability enabled > deny list > allow list (non-empty
  requires match) > defaultConsent, with exact/trailing-`*` case-insensitive app matching; every
  authorization is audited and returns `hostExecution: "not_present"`.
- HTTP status/policy/authorize/audit routes under `/api/host/capabilities`; no OS capture, input
  injection or accessibility automation tools are registered.

Remaining Era B work: OS screen feed/OCR/redaction, input injection, accessibility automation,
desktop consent UI, global kill-switch hotkey and platform sandboxing/review.

## 13. Wave 7 delivery update (2027-01-02)

Wave 7 closes the Wave 4 worker runtime gaps without a schema change (contract §74, decision 0018):

- Workers rebuild each turn's history from their own prior delivered `subagent_messages` (`parent`
  -> user, `subagent` -> assistant; current/queued excluded), so follow-ups continue the worker's
  own transcript instead of an empty parent history.
- Additive `AssistantBackend::worker_backend(model, thinking)` defaults to `None`; `OpenAiAssistant`
  returns an isolated retargeted copy applying normalized model/thinking, a fresh session id and
  its own usage slot. The worker loop uses stored session model/thinking and falls back to the
  shared parent backend for providers that cannot retarget.
- `agent.wait { sessionId, timeoutSeconds? }` adds bounded in-turn reactive waiting (default 30s,
  max 300s) returning status, timeout/active flags, latest worker reply and reply count with no
  model call or queue mutation.

Remaining worker work: git worktree/branch locks or automatic worktrees, durable worker wait rows
and cross-turn parent wake routing; remaining Era A work is still the Global Orchestrator home/
session, cross-project overview/HUD, durable watcher countdowns/event predicates and token-cost
budget accounting.

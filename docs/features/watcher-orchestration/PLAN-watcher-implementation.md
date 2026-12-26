# Watcher implementation plan (detailed)

Status: Phases 0.1-0.6 and 1-5 complete on `feature/watcher-hardening` (2026-12-26);
Phase 6 (docs, surfaces) is the remaining delivery step.
Base: operator brief 2026-12-23 + read-only audit of `main` `76f0559`, v0.20.0, schema 27.
Decisions locked 2026-12-24: agents create annotation notes and move only their own
active notes between `open` and `in_progress`; default watcher surface Built-in + Code
Mode plan; persistent resettable watcher session; `GET /api/scopes/{id}/findings`.
Companion: `BRIEF-watcher-direction.md` (locked direction), `GRILL-watcher-orchestration.txt`,
`PRD-TRD-watcher-orchestration.md`, `IMPL-watcher-orchestration.md`.

## Goal

A detachable, strictly read-only LLM supervisor that wakes after a clean
orchestrator seal, judges Goal progress from bounded state, and returns
`continue | nudge | halt | complete` - while the existing filesystem/sync
watcher keeps the graph truthful and supplies presence signals.

## Cross-cutting rules

- One decision cycle per `ScopeSealed { reason: "final" }`; never mid-turn,
  never on `cancelled`/`error`/`step_limit`/`session.idle`.
- Zero-token Rust checks before any LLM wake.
- Read-only is enforced in code (`read_only: true` + `allowed_tools` before
  dispatch), never prompt-only.
- Fail closed (`permission_unavailable`) when an approval has no live SSE client.
- Human preempts: typing/editing/manual mutation or Pause/Cancel/Take over wins.
- Bounded cost: default wake path is Built-in + Code Mode in `plan` mode
  (cheapest measured surface), OpenCode only after per-session denies exist.

## Phase 0 - Read-only hardening (no migration; first slice)

0.1 **One canonical mutability classifier**
- Files: `crates/fnscope-server/src/agent/opencode.rs` (`tool_is_mutating`),
  `crates/fnscope-server/src/agent/catalog.rs`.
- Change: classify `annotation.reply`, `annotation.markInProgress`,
  `terminal.send`, `workspace.applyFix` as mutating; keep
  `workspace.generateCode` argument-aware. Reuse the one classifier in the REST
  plan pre-check (`lib.rs:2397-2410`) and Code Mode plan list.
- Tests: classifier table test; REST plan rejection for each of the four.

0.2 **ServerPermission on the MCP route**
- Files: `crates/fnscope-server/src/agent/mcp_bridge.rs:173` (replace
  `AllowAll`), `crates/fnscope-server/src/lib.rs:2284-2336` (thread mode/access
  from the session instead of hardcoded build/full).
- Change: build the same `ServerPermission` a direct call uses; reject mutating
  tools in plan mode; keep full access as the default only when no policy exists.
- Tests: MCP plan-mode call rejected; MCP read allowed; existing bridge tests.

0.3 **Per-session `allowedTools` + `readOnly`**
- Files: `crates/fnscope-server/src/agent/permission.rs` (`ServerPermission`
  fields + decision), call sites in `run/mod.rs`, `code_mode.rs`, `mcp_bridge.rs`.
- Change: optional allowlist and hard read-only flag; an empty allowlist means
  all tools, a set means only those; read-only blocks every mutating tool and
  native shell/edit. Return a typed `permission` error naming the tool.
- Tests: allowlist exclusion, read-only block, default unchanged.

0.4 **Code Mode signature filtering**
- Files: `crates/fnscope-server/src/agent/code_mode.rs`,
  `crates/fnscope-server/src/agent/code_manifest.rs`.
- Change: when an allowlist is set, the signature index and `fnscope.list()`
  show only allowed tools; the gate still enforces.

0.5 **Fail closed globally**
- Files: `crates/fnscope-server/src/agent/permission.rs` (`wait` path).
- Change: with `limited` access and no attached SSE client, return
  `permission_unavailable` immediately instead of waiting up to 600 s (reuse
  `has_live_sse_client`).
- Tests: no-UI limited approval for a non-Code turn fails fast.

0.6 **Annotation notes (contract change; needs a locked decision)** - DONE
- Problem: agents can leave a reply or mark in progress, but cannot leave a
  durable "do this later" note, and the locked rule says agents never resolve,
  dismiss or edit annotations.
- Locked: `annotation.note` creates a new open annotation authored `agent`;
  `annotation.setStatus` moves the assistant's own notes between `open` and
  `in_progress` (as does owner-scoped `annotation.markInProgress`), starting from one
  of those two states. Humans alone resolve or dismiss; agents still cannot edit
  annotations or change user-authored status.
- Implemented: store `create_annotation_note` + `set_annotation_status_by_agent`, tools
  in goal/catalog, mutating classification in permission/OpenCode, plan-mode exclusion,
  annotation-turn allowlist, UI `Agent note` badges, contract §49, drift D-76 resolved.

## Phase 1 - Multi-session binding (schema 28) - DONE

- Files: `crates/fnscope-store/src/lib.rs` (rebuild `assistant_sessions` with
  `owner_key TEXT NOT NULL DEFAULT 'main'`, unique `(scope_id, owner_key)`),
  `crates/fnscope-server/src/lib.rs` (session lookup call sites),
  `crates/fnscope-server/src/watchers.rs`.
- Change: one assistant session per `(project, owner)`; watcher row
  `owner_key="watcher:<id>"`; engine mapping stays keyed by engine + owner.
- Gate: v27 fixture migrates with all rows as `main`; a watcher and the main
  session coexist; `cargo test -p fnscope-store -p fnscope-server`.
- Implemented in `e136478`: owner-aware APIs, reset deletes watcher owner session,
  contract §28.1a/§53 updated, 94 store + 455 server tests pass at that commit
  (95 store tests after Phase 0.6).

## Phase 2 - Watcher LLM wake, Built-in engine - DONE

- Files: `crates/fnscope-server/src/watchers.rs` (run one turn through
  `agent::run` in `plan` mode with the profile engine/model/thinking and the
  allowlist), `crates/fnscope-server/src/lib.rs` (wake after a sealed final
  turn; `POST .../watchers/{id}/run`), `crates/fnscope-server/src/agent/run/mod.rs`
  (turn-complete signal), UI `AssistantPanel.tsx` + `assistant/watcher.ts`.
- Change: verdict parsing (`continue|nudge|halt|complete`), `open_findings`
  persistence, `GET /api/scopes/{id}/findings`, `session_id` populated and
  resettable, standing instructions in the ambient system slot.
- Gate: one wake per sealed final turn; `maxConsecutiveTurns` enforced; no wake
  on cancel/error; findings survive reload; a scripted-backend test plus a live
  browser check.
- Implemented: deterministic `run_checks` first then bounded Built-in wake with
  `plan`/`limited`/read-only/allowlist, persistent `watcher:<id>` assistant and
  agent sessions, findings route, wake only on clean final, non-builtin/missing
  backend fail closed, UI persisted findings and `nextPrompt`-only staging;
  contract §53 updated, drift D-74 resolved.

## Phase 3 - OpenCode isolation

- Option A (recommended first): watchers run Built-in only.
- Option B: a second sidecar per watcher session with its own generated config
  and permission map; per-session deny instead of `*: allow`.
- Gate: a watcher on OpenCode cannot edit/bash even when the main session can;
  no 600 s approval timeout.
- Implemented 2026-12-26 (Option B): each watcher sidecar is keyed by
  `watcher_scope_key(project_scope_id, watcher_id)` and gets a deny-by-default config
  (`*: deny`, native reads allowed, bash/edit/write/patch/webfetch/task denied, only
  non-mutating allowlisted `fnscope_*` tools allowed; Code Mode allows only
  `fnscope_code_run`) with its MCP URL bound to `?watcher=<id>`. CLI tool mode is
  never used for watcher sidecars. Unexpected OpenCode permission events are checked
  by a headless `ServerPermission` with the watcher's read-only + allowlist policy, so
  they reject immediately instead of waiting for approval; the MCP bridge also forces
  the same policy server-side. Unit tests assert the deny-by-default config, unchanged
  main-session ask policy, MCP allowlist denial, and fast rejection of bash/unknown
  permissions; D-75 resolved.

## Phase 4 - Presence + auto-continuation (schema 29)

- Files: `crates/fnscope-server/src/lib.rs` (`POST .../assistant/activity`,
  `origin` on `AssistantRequest`), `assistant.rs`, store (optional `origin`
  column), `watchers.rs` (countdown task, presence pause, max turns),
  `ui/src/assistant/*` (typing/focus pings, countdown bar, Pause/Cancel/Take
  over).
- Gate: countdown pauses on human activity; auto-continue dispatches with
  `origin:"watcher:<id>"`; halt vetoes; every stop wakes the human.
- Implemented: schema 29 `assistant_messages.origin` + `set_assistant_origin`;
  in-memory presence-aware countdown tasks dispatched through `answer_in_scope`
  with `origin: watcher:<id>`; halt veto records stops for other auto-continue
  watchers; activity route pauses/resets countdowns; UI polls the watcher sticker, renders
  the countdown bar with Pause/Resume/Cancel/Take over, stop notices, origin badges, and
  merges archived watcher turns into live placeholders; contract §53 updated.
- Follow-up 2026-12-26: watcher settings expose model/reasoning pickers (empty inherits
  the assistant setting; empty strings clear saved overrides); watcher actions moved to
  a sticker beside the panel outside the drawer; tasks appear only in the side tasks
  sticker; manual run notice appends error finding detail.

## Phase 5 - Multi-watcher + NDJSON parity

- Files: `watchers.rs` (sequential cycles, Auditor halt vetoes Conductor
  continue), `agent/engine.rs` (protocol `allowedTools`, `readOnly`,
  `parentSessionId`, `parentActionId`, capability flags), contract §53.
- Gate: veto ordering tested; an external adapter that ignores read-only is
  refused; watcher profile editor exposes engine/model/thinking/instructions/
  allowedTools/mode/countdown.
- Implemented 2026-12-26: `EngineCapabilities.readOnly` is declared by Built-in,
  OpenCode and opt-in external manifests; `ExternalTurnInput`/request lines carry
  `readOnly`, `allowedTools`, `parentSessionId`, `parentActionId` and watcher-bound
  `mcpUrl?watcher=`. `WatcherWakeDeps.engine` selects Built-in, compliant external or
  isolated OpenCode, registers the real engine id on `agent_sessions`, enforces
  read-only refusal on any reported write, and runs profiles sequentially in
  `created_at ASC, id ASC` order before countdown/veto decisions. Tests cover
  deterministic wake order, external protocol fields, refusal of non-readOnly adapters,
  and `?watcher=` MCP allowlist/read-only policy.

## Phase 6 - Docs, drift, surfaces

- Files: `docs/contract/rust-api.md` (§46, §48, §51-53), `docs/drift.md`
  (add: MCP route ungated, mutability classification holes, `STATUS.md` stale,
  500 ms vs 750 ms poll), `docs/STATUS.md`, watcher pack VERIFY.
- Gate: `cargo fmt --all -- --check`; `cargo test --workspace --
  --test-threads=1`; `npm --prefix ui test`; `npm --prefix ui run check`;
  `bash scripts/check-culture.sh`; rebuild the four surfaces and end with
  `bash scripts/check-surfaces.sh` -> `SURFACES_OK`.

## Verification commands per phase

```bash
cargo fmt --all -- --check
cargo test -p fnscope-store -p fnscope-server -p fnscope-agent -- --test-threads=1
npm --prefix ui test
npm --prefix ui run check
bash scripts/check-culture.sh
bash docs/features/watcher-orchestration/simulate.sh   # when the pack has one
```

## Decisions locked 2026-12-24

1. ~~Agent annotation creation and status authority (Phase 0.6).~~ Agents create
   annotations (`annotation.note`) and move only their own notes between `open` and
   `in_progress`; humans resolve/dismiss.
2. ~~Watcher default ToolMode: `code` plan mode (recommended) or filtered `mcp`.~~
   Built-in + Code Mode in `plan` mode.
3. Direct chat inside watcher sessions: no for v1 (Take over instead).
4. ~~Persistent vs stateless watcher session: persistent (needs Phase 1).~~ Persistent,
   resettable per `(project, watcher)`.
5. ~~Findings route: `GET /api/scopes/{id}/findings` (recommended).~~ Locked.
6. Wake trigger: `ScopeSealed{final}` + optional `GraphChanged` (recommended).

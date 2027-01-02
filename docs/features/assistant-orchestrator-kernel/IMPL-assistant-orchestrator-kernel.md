# IMPL — assistant orchestrator kernel

Pack: `assistant-orchestrator-kernel`
PRD-TRD: `PRD-TRD-assistant-orchestrator-kernel.md`

## Slices (stacked)

1. **Foundation** — schema 35 tables/index, durability journal + suspended-turn recovery,
   turn policy metadata, prompt assembler, recovery routes.
2. **Waits & questions** — persistent wait engine, `wait.for`/`wait.list`/`wait.cancel`,
   `question.ask`, question routes, UI cards.
3. **Sub-agents & REPL** — durable `agent.spawn/send/inspect/compact/close`, sub-agent worker
   runner, session REPL snapshots, UI sub-agent cards.
4. **Chat physics & tool observability** — position-based sticky scroll, Jump-to-latest pill,
   dedicated tool cards, watcher strip, recovery card.

## File ownership

- Store: `crates/fnscope-store/src/store/{schema.sql,migrations.rs,turns.rs,durability.rs,orchestrator_threads.rs,agent_sessions.rs,forget.rs}`, store tests.
- Server kernel: `crates/fnscope-server/src/agent/{turns.rs,turns_parts/*,prompt_assembler.rs,model.rs}`,
  `crates/fnscope-server/src/routes/orchestrator_routes.rs`, `routing.rs`.
- New engine modules: `crates/fnscope-server/src/agent/waits/*`, `questions.rs`, `subagents/*`, `repl.rs`.
- UI: `ui/src/assistant/*`, `ui/src/assistant/toolCards.tsx`, `ui/src/api.ts`, `ui/scripts/test-lib.mjs`.
- Docs: this pack, `docs/drift.md`, `.reports/goal-assistant-orchestrator-kernel.md`.

## Verification

- Store tests for journaling, suspension/discard, new table round trips and engine-keyed sessions.
- Turn controller tests for policy metadata, subagent owner kind and suspended startup.
- Prompt assembler tests for static/dynamic ordering, instruction files and tool placement.
- Wait/question/subagent tests for persistence, duplicate firing/answer protection, restart.
- Browser lane: scroll-up-during-stream lock, scroll-to-bottom re-engagement, tool cards with
  counts/previews, question/wait cards, subagent spawn/send/compact/restart/recovery.
- Full local CI replica before each commit; top branch installed to all surfaces locally
  (without merging PRs).

## Delivery notes

- 2026-12-30 (slice 1): schema 35 tables + `durability_journal` recovery; `suspend_dangling_turns`
  replaces auto-interrupt startup; engine-keyed `agent_sessions`; turn policy fields; prompt
  assembler wired into `FenceModel`; recovery/question routes scaffolded.
- 2027-01-02 (privacy follow-up, issue #185): `RecoveryCheckpoint` safe projection in
  `agent/recovery.rs`; store-boundary redaction/pruning in `store/durability_journal.rs`;
  terminal turns compact to one bounded summary row and `Store::open` prunes old/orphan rows
  (pack `durability-journal-privacy`, contract §78, D-161, decision 0022).
- 2026-12-31 (slice 2): new `agent/waits.rs` persistent wait engine (timer/event/file/command,
  startup re-arms non-command waits and fails command waits closed), `agent/orchestrator_tools.rs`
  registering `wait.for`/`wait.list`/`wait.cancel`/`question.ask` as core tools, routes
  `/assistant/waits`, `/assistant/waits/{id}/cancel` and `/api/waits/event`. Extracted the tool
  registry builder into `agent/run/registry.rs` so `run/mod.rs` dropped below the debt cap.
- 2026-12-31 (slice 3): new `agent/subagents/{mod,worker}.rs` durable `agent.spawn/send/inspect/
  compact/close` tools over `agent_sessions` + `subagent_messages`, a per-process worker queue
  inheriting the parent backend/model, startup parking of dangling sub-agent rows, and
  `agent/code_repl.rs` session-scoped QuickJS interpreter with globalThis declaration hoisting,
  persisted `repl_snapshots` and a warm worker map. `code_mode.rs` moved the persistent-context
  helper into the new module to stay under its debt ceiling; the REPL test lives in its own file.
- 2027-01-02 (surgical correction 4, `fix/issue-184-code-mode-repl-bounds`):
  `code_repl/pool.rs` bounds warm QuickJS workers (max 4, 10-minute idle TTL, LRU eviction
  preferring idle entries) with `shutdown_all`/`evict_session`/`evict_project` wired to
  server shutdown, session reset/delete, watcher reset, and project removal; REPL snapshots
  cap at 512 KiB and session reset/delete/project forget delete all engine snapshot rows.
  Pool/store/REPL/server lifecycle tests added; see `docs/decisions/0021-code-mode-repl-bounds.md`.
- 2026-12-31 (slice 4): UI scroll lock now goes through pure `scrollLockState`; the Jump pill
  shows "Jump to latest" plus a streaming dot; new `assistant/OrchestratorCards.tsx` +
  `assistant/orchestratorApi.ts` render durable questions (options + free text), active waits,
  restart-suspended turns (Resume/Discard) and collapsible wait/agent/question tool cards.
  `AssistantPanel` is wired without growing its debt ceiling; `ui/dist` rebuilt.
- 2026-12-31 (surgical correction 2, `fix/code-run-tools`): `AgentEvent::ActionProposed.args`
  is preserved as `ScopeEventStep.input`; new `assistant/CodeRunCard.tsx` shows the script,
  nested calls, result, logs and raw JSON for `code.run`; Read output opens by default through
  24 lines and dismissed Grep previews open for 1–8 matches; `workspace.read_file` accepts
  `startLine`/`endLine` (plus `offset`/`limit`) with runtime + catalog tests; the controller
  runs independent allow-listed read-only tool batches concurrently (`controller/parallel.rs`),
  retries empty final replies with a nudge then falls back to an explicit non-error summary
  (`controller/outcome.rs`); shared runner, MCP and prompt git children hide console windows;
  observers/outcome/parallel and catalog schema shapes were split to keep capped files under
  their debt ceilings and tighten the manifest; `ui/dist` rebuilt.
- 2026-12-31 (surgical corrections 3-5): restart recovery checkpoints the request on the turn
  lease, auto-resumes parked human turns, bounds sidecar retries, persists composer drafts and
  moves suspended-turn recovery cards beside the composer; OpenCode-style compaction parses
  context windows, adds schema-36 `assistant_compactions`, checkpoints prompt layers, emits
  compaction events and renders collapsed `Compacted` summaries with `/compact` queueing and
  Memory settings; reliability fixes replay prior tool calls, stop reusing empty-reply text as
  a final answer, harden the QuickJS REPL scanner/snapshot/worker isolation, surface provider/
  sidecar stop reasons in API + UI, register `question.ask`/wait tools before discovery in MCP/
  Code Mode while denying OpenCode's native question tool; composer exposes OpenCode runtime
  models and the API workspace mounts the Live Operator/assistant in both overlay and detached
  windows.

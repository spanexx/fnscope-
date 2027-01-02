# PRD-TRD — assistant orchestrator kernel

Pack: `assistant-orchestrator-kernel`
Route: feature-pipeline (new surface, delegated GRILL)
GRILL: `docs/features/assistant-orchestrator-kernel/GRILL-assistant-orchestrator-kernel.txt`
Contract: `docs/contract/rust-api.md` (additive to §58–§60)

## Outcome

The assistant becomes a durable server-owned orchestrator kernel. Turns, sessions, waits,
questions, sub-agent threads and Code Mode REPL state survive process restarts; the UI shows
scrollable, observable tool and sub-agent activity; the prompt layout keeps a cache-friendly
static prefix.

## Store (schema 35, additive)

New tables in `crates/fnscope-store/src/store/schema.sql`:

```sql
durability_journal(id, project_scope_id, assistant_session_id, turn_id, kind, status,
                   checkpoint_json, created_at)
session_waits(id, project_scope_id, assistant_session_id, turn_id, wait_kind,
              predicate_json, status, wake_payload_json, due_at, created_at, updated_at)
ask_user_questions(id, project_scope_id, assistant_session_id, turn_id, question_json,
                   status, answer_text, answer_choice, created_at, answered_at)
subagent_messages(id, project_scope_id, parent_session_id, child_session_id, turn_id,
                  sender, text, status, created_at, delivered_at)
repl_snapshots(session_id, project_scope_id, engine_id, snapshot_json, bytes, updated_at)
```

`agent_sessions` unique index becomes `(project_scope_id, owner_key, engine_id)` so an engine
swap keeps each session row/transcript. All existing rows/tables are preserved. `forget` deletes
the new tables for that project.

Public store helpers:

- `append_durability_journal`, `list_durability_journal`, `latest_turn_checkpoint`,
  `turn_recovery_summary`, `list_turns_by_status`, `suspend_dangling_turns`, `discard_turn`.
- `durability_journal` holds explicit-recovery data only: `checkpoint_json` uses the redacted
  `RecoveryCheckpoint` projection (never image/active context/terminal digest/screen snapshot/
  workbench context/quoted ranges/context refs/focus/full history), terminal turns compact to
  one bounded summary row, and `prune_durability_journal` runs at store open (see contract §78
  and `docs/features/durability-journal-privacy/`).
- `create_session_wait`, `get_session_wait`, `list_session_waits`, `finish_session_wait`.
- `create_ask_user_question`, `list_ask_user_questions`, `get_ask_user_question`,
  `answer_ask_user_question`.
- `enqueue_subagent_message`, `list_subagent_messages`, `deliver_subagent_message`.
- `put_repl_snapshot` (rejects rows over `MAX_REPL_SNAPSHOT_BYTES` = 512 KiB),
  `get_repl_snapshot`, `delete_repl_snapshot` (exact key), and
  `delete_repl_snapshots_for_session` (builtin plus engine-prefixed keys).

## Turn coordinator

- `TurnController::new` calls `suspend_dangling_turns`, never auto-runs parked turns.
- `OwnerKind` adds `Subagent`; `owner_key` may be `subagent:<id>`.
- `TurnInfo` adds `queuePolicy` (`preempt_watchers | queue`) and `interruptPolicy`
  (`human_priority | preemptible | parent_cancel | cancelled_on_restart`).
- Statuses add `waiting` and `suspended`. Turn status updates and `TurnLease::checkpoint` append
  journal rows.
- Existing turn-targeted cancellation stays the only cancel scope.

## Recovery HTTP routes (additive)

- `GET /api/scopes/{id}/turns/suspended` → `{turns: [{...turn, checkpointSummary,
  resumeMode}]}`.
- `POST /api/scopes/{id}/turns/{turn_id}/discard` → `{ok, discarded, turnId}`.
- `POST /api/scopes/{id}/turns/{turn_id}/resume` → starts a limited-access follow-up turn with
  the checkpoint summary and an explicit instruction to inspect before re-running anything.

## Prompt assembler

`agent/prompt_assembler.rs` exposes `static_header(base, mode, code_mode)` and
`dynamic_footer(context, workspace_root, capabilities, advertised, code_mode)`. Static
identity/mode/workflow rules come first; volatile context, environment (cwd, OS, date, workspace
root, bounded git status), instruction files (`AGENTS.md`, `.agents/goals/GOAL.md`, `GOAL.md`)
and capability directory/callable tool names come after. `FenceModel` attaches the workspace root
and uses this layout for legacy and native messages.

## Waits and questions

- Wait tool `wait.for` validates `kind` (`timer | file | command | event`), persists a
  `session_waits` row, returns `{waitId, status:"waiting"}`, and ends the turn so its lease is
  released. A background wake engine owns timer/command/file/event triggers and starts a
  follow-up turn for the same session when fired; duplicate firing is prevented by an atomic
  status update.
- `wait.list`/`wait.cancel` inspect or cancel waiting predicates.
- Question tool `question.ask` persists `ask_user_questions` and emits `QuestionAsked`; the UI
  renders the question. `GET /api/scopes/{id}/assistant/questions` lists them;
  `POST /api/scopes/{id}/assistant/questions/{id}/answer` records the answer once and resumes the
  same session with the answer.

## Sub-agents

- `agent.spawn` registers a `session_kind='subagent'` row, queueing a `subagent_messages` row
  with the initial prompt, and starts a durable worker turn in `owner_key = subagent:<id>`.
- `agent.send` queues follow-up text; `agent.inspect` returns session row, messages and state;
  `agent.compact` records a compaction checkpoint; `agent.close` marks the session closed and
  cancels active work.
- Default model/thinking inherit the parent model (DeepSeek V4 Flash) when omitted.
- Watchers remain read-only peer sessions with `owner_key = watcher:<id>`.

## Code Mode REPL

- `repl_snapshots` stores session REPL JSON. The Code Mode runtime keeps a process-wide
  bounded warm pool (max 4 workers, 10-minute idle TTL, LRU eviction of the oldest idle
  worker) and snapshots helper bindings across `code.run` calls; snapshots above 512 KiB
  are skipped, restore failure falls back to a fresh REPL and emits a reset notice in the
  next tool result. Session reset/delete, watcher reset, and project removal evict the
  session/project workers and delete their snapshot rows; server shutdown drains the pool.
  Zero ambient I/O remains (`__fnscope_call`, `__fnscope_log` only).

## UI

- Scroll lock is position math only (`isNearBottom` ≤ 56px); `ResizeObserver` snaps only while
  locked; scrolling up yields immediately and shows a "Jump to latest" pill with a streaming/unread
  dot; crossing back inside the threshold re-engages the lock.
- Dedicated collapsible cards for file reads, directory listings, grep/search matches with
  counts and preview lines, terminal/REPL output, questions and waits.
- Watcher chatter is compact between-turn supervisor strip; sub-agent cards use
  `parentActionId`, show live status and open a transcript drawer.
- Suspended/recovery turns render an inline Resume/Discard card.

## Non-goals

- Auto-resuming parked turns without consent.
- Replacing the existing watcher verdict engine.
- Multi-process distributed locks; SQLite + process-local controller remains the deployment model.
- Remote/webhook authentication beyond loopback scope routes.

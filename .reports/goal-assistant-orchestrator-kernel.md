# Goal — assistant orchestrator kernel (stacked, not merged)

Date: 2026-12-31
Authority: user delegated design decisions in the prompt ("use the goal skill, make all the
decisions yourself"), asked for stacked changes, local install, and **no merge**.
Feature pack: `docs/features/assistant-orchestrator-kernel/` (GRILL, PRD-TRD, IMPL, VERIFY).

## Outcome

Turn the stateless HTTP assistant loop into a durable, detachable orchestrator kernel with
server-owned turns/sessions, crash recovery, event-driven waits, structured questions,
durable steerable sub-agents, watcher-safe boundaries, cache-friendly prompts, a session-scoped
Code Mode REPL, and predictable scroll/tool observability UI.

## Stack (open PRs, bottom → top)

1. **#148** `feat/assistant-kernel` — schema 35 store tables, durability journal, suspended-turn
   recovery, engine-keyed agent sessions, turn queue/interrupt policies, layered prompt
   assembler, recovery/question routes.
2. **#149** `feat/assistant-waits` — persistent wait engine (timer/file/command/event), wait
   tools/routes, structured `question.ask`, tool registry extracted to `agent/run/registry.rs`.
3. **#150** `feat/assistant-subagents` — durable `agent.spawn/send/inspect/compact/close`, worker
   queue, startup suspension of dangling sub-agent rows, session-scoped QuickJS REPL with
   exported globalThis helpers + `repl_snapshots`.
4. **#151** `feat/assistant-chat-ui` — position-based `scrollLockState`, Jump-to-latest streaming
   pill, pending question panel (options + free text), wait strip, suspended-turn Resume/Discard
   card, collapsible wait/agent/question tool cards; rebuilt `ui/dist`.

A follow-up commit on #150 and #151 trims orchestrator guidance to stay under the 6,800-char CLI
guidance budget after the workspace test caught it.

## Decisions (why)

See GRILL in the feature pack for the full A/WHY/SOURCE list. Key calls:

- Park interrupted turns as `suspended` instead of auto-resuming stale work (OpenCode v2 keeps a
  write-ahead claim; we add explicit Resume/Discard consent to avoid re-running old destructive
  shell commands).
- Key `agent_sessions` by `(project_scope_id, owner_key, engine_id)` so engine swaps retain
  history.
- Waits return immediately, release the turn lease, and wake the same session later; command
  waits fail closed on restart.
- Questions persist until answered once, then start a follow-up turn in the same session.
- Sub-agents use real session rows + durable message queue; default model/thinking are inherited
  (`null` on row), explicit overrides allowed.
- REPL keeps a warm QuickJS interpreter per session; top-level declarations are hoisted onto
  `globalThis`; JSON-serializable globals are snapshotted per session. Function helpers persist
  for the process lifetime, not across restart (restart restores JSON data only).

## Verification

- Store: `cargo test -p fnscope-store -- --test-threads=1` → 122 passed.
- Model/prompt/turn: 15 model tests, 2 prompt assembler tests, turn policy test passed.
- Waits/questions: orchestrator_tools 2 passed; waits timer/event 2 passed.
- Sub-agents: 2 passed (durable session lifecycle; dangling rows suspended).
- Code Mode: 29 existing code_mode tests + REPL persistence test passed.
- UI: `npm --prefix ui test` → 269 passed; `UI_CHECK_OK (324 source files)`; `ui/dist` rebuilt.
- Full workspace with a clean target dir: `cargo test --workspace -- --test-threads=1` →
  18 `test result: ok` lines, 0 failures. (A shared cross-worktree target dir produced a spurious
  `free(): invalid pointer` in a CLI clap test; clean target passed.)
- Culture/modularity: `CULTURE_OK`, `MODULARITY_OK` (821 files, 58 debt entries).
- Desktop workflow run 52868026668 succeeded on `f5a2e4c` (Windows CLI + NSIS bundle).
- Installed locally: WSL CLI, Windows CLI, Tauri desktop and browser bundle all carry UI source
  stamp `1b0b062d63530716`; `bash scripts/check-surfaces.sh` → `SURFACES_OK`.
  Installed desktop 0.30.3 launched and responded (`fnscope`, PID 11652).

## Deviations / known gaps

- PRs are intentionally **not merged**; main stays at `2e0d8f6`.
- Browser screenshot lane/critic probes were not run; runtime evidence is unit/store/UI tests,
  full workspace tests, desktop workflow artifacts, and the four-surface stamp gate.
- REPL function/helper source is not serialized across process restart; JSON data is.
- Watcher chatter is not moved into a new between-turn strip in this stack; existing watcher
  sessions/dialog remain the read-only peer surface.
- No new browser E2E for the UI cards; they are source/unit-tested and included in the built
  bundle installed to all surfaces.

# Scout 2 — Between-step blocking work (read-only)

Run: built-in assistant, session `as_000000000000000018f330fd74599da10000`, scope `s2`,
hotel-5, 2026-12-21 06:30:29→06:38:58 UTC. Wall 508,504 ms (assistant row 508,559 ms).
All numbers below are measured from `agent_events.created_at` / payloads in
`~/.local/share/fnscope/fnscope.db` (WAL+NORMAL, copied and queried read-only).

**Data caveats**
- `agent_traces` has 0 rows in this DB, and `/tmp/builtin-parity/server-4310.log` no longer
  exists (`/tmp/builtin-parity` was cleaned). Rescan durations therefore come from event
  timestamps, not from `[rescan] scan_ms=... upsert_ms=...` lines.
- The brief's event counts (66 steps, 118 ActionProposed, 114 Observation, 53
  WorkspaceInvalidated, 23 TasksUpdated, 7 ActionFailed) do **not** match the persisted rows
  for this session: 24 StepStarted, 40 ActionProposed, 38 Observation, 13
  WorkspaceInvalidated, 6 TasksUpdated, 2 ActionFailed (235 events, seq 1..235, no gaps).
  The 508,559 ms duration does match `assistant_messages.duration_ms`. Counts below use the DB.

## 1. Rescans after mutating tools

Coordinator: `crates/fnscope-server/src/rescan.rs:54-257`. Every `WorkspaceInvalidated` is
preceded by `sync_workspace` → `RescanCoordinator::rescan` (`agent/opencode.rs:2443`,
`1979-1986`), which:
1. walks the whole included tree for a metadata fingerprint (`rescan.rs:148`, `263-285`),
2. on a changed fingerprint runs the full pipeline: `fnscope_core::scan` (`rescan.rs:160-162`),
   `upsert_graph_from` (`166-175`), `upsert_scanned_schemas` (`177-179`), whole-workspace
   breadcrumb relink (`182-194` → `symbols.rs:14-34`, `store.replace_symbol_breadcrumbs`
   `fnscope-store/src/lib.rs:4262`), registry rebuild (`195-197` → `workspace.rs:432-458`),
3. publishes GraphChanged (`rescan.rs:213-215`).

Mutating tool names (`agent/opencode.rs:1638-1661`): `workspace.write_file`, `patch_file`,
`scanProject`, `terminal.run`, `blueprint.upsertSchema/upsertDraft/upsertEdge/wireEdge/
deleteSchema/deleteDraft`, `goal.proposeEdit`, `plan.upsert/delete`, `bash`, `write`, `edit`,
`patch`, and `workspace.generateCode` unless `dryRun` is exactly `true`.

Count in this run: **13 coordinator invocations** (4 upsertSchema, 6 upsertDraft, 2
generateCode, 1 write_file), each a full-tree fingerprint walk; the gap
Observation→WorkspaceInvalidated was 0–4 ms each, **28 ms total**. Only 1 rescan in the whole
turn actually changed the graph (`graph_change_events`: revision 2, source `manual`, 4 functions
from `controllers/HotelController.ts`), and that one came from the write_file tool itself, not
the coordinator.

Double-rescan finding: mutating tools already rescan inside the tool
(`agent/tools/filesystem.rs:496`/`581` → `654-668`; `workspace.rs:62`/`168`) and upsert with the
hardcoded source `manual` (`fnscope-store/src/lib.rs:1390`); the SSE bridge then rescans again.
The tool-internal rescan cost ~168 ms of the 166 ms write_file observation (scan started after
the write; `upsert_graph_in` timestamp 06:37:50.3456, observation 06:37:50.3722 → ~27 ms for
the SQLite upsert+commit; the first tree-sitter parse accounts for the rest).

SQLite upsert (`fnscope-store/src/lib.rs:1421-1436`, `1439-...`): loads all old functions
(`1472-1481`), then deletes `parameters, steps, callers, errors, return_fields, functions` for
the project (`1635-1647`) and re-inserts every row function-by-function (`1649-1773`), inside
one transaction on the single `Mutex<Connection>` (`7076-7080`).

## 2. Sequential vs parallel tool execution

- fnscope native controller: strictly serial `for mut call in calls` loop
  (`crates/fnscope-agent/src/controller/mod.rs:352`), each call dispatched synchronously
  (`503`). Prompt is rebuilt per step (`195`, `207-213`).
- OpenCode v1.19.5: tool calls are forked as fibers (`packages/core/src/session/runner/llm.ts:184`,
  `252-280` `FiberSet.run`), one `Deferred` per call settled by `settleToolCall`
  (`packages/opencode/src/session/processor.ts:247`, `123-127`), and the next provider request
  waits for all of them (`llm.ts:141-142`, `305`). So OpenCode allows concurrency within a step;
  fnscope does not.
- Measured built-in run: 9 of 24 steps proposed 2+ calls (max 5) and **all ran serially**
  (propose→start→observe repeated per call). Their tool time totals 1,846 ms; the maximum saving
  from parallelising them is **~14 ms** (only step 2/7/8 have >1 non-trivial call).
- OpenCode MCP arm (`C:\Users\shuga\Downloads\toolmode-ab-evidence\hotel-task\mcp`): 20 steps,
  39 tool calls, wall 329,037 ms. 10 of 20 steps show overlapping tool windows; running them
  serially would have cost ~5.7 s more. Trace shows 4 tools proposed/started within 2 ms
  (`fnscope-trace.log` lines 20-27), while the server handled them 170–280 ms apart
  (lines 28-36) because the MCP transport serialises requests; server-side `mcp.call` total is
  3,769 ms vs 14,596 ms of tool-part time (≈10.8 s transport/queue).

## 3. Blocking call sites

- SQLite writes, one transaction per event: `Store::lock` Mutex over one connection
  (`fnscope-store/src/lib.rs:7076`), `append_agent_event` (`4405-4451`: `MAX(seq)`, INSERT,
  commit), called from `Emitter::emit` (`agent/opencode.rs:1541-1578`) and
  `StoreSink::emit` (`agent/run/sink.rs:36-59`, retry loop with `std::thread::sleep` `73-90`).
- `execute_bounded`: blocking `spawn` + `try_wait` poll + 10 ms sleeps + pipe threads
  (`runner/exec.rs:24-111`, sleep `88`). Call sites: `agent/tools/workspace.rs:491` (invokeFn,
  1,551 ms this run), `agent/diagnostics.rs:191`, `lib.rs:5897`/`6169`,
  `runner/{go,node,python,rust,sandbox}.rs`.
- Sync `std::fs` on the turn thread: fingerprint walk `rescan.rs:269-282`, scanner file reads
  (`rescan.rs:160-162`), `filesystem.rs:487-493` (create_dir_all/read/write).
- SSE broadcast: `tokio::sync::broadcast::Sender::send` (`agent/stream.rs:54-70`) is
  non-blocking (512-slot ring); no measured stall.
- Permission: pure in-memory policy in `check` (`agent/permission.rs:206-236`); `ask`
  blocks on `mpsc::recv_timeout` up to 600 s (`238-254`, `13`). MCP calls use `AllowAll`
  (`agent/mcp_bridge.rs:138`) and the run had 0 PermissionAsked events → 0 ms.
- Prompt assembly: `compose_prompt`/`sidecar_prompt_body` once per turn
  (`agent/opencode.rs:3356`, `3365-3374`, POST `3420`); native controller rebuilds
  `with_tasks` + `registry.specs()` every step (`controller/mod.rs:195`, `209`).
- Thread placement: the whole OpenCode turn runs in `spawn_blocking`
  (`lib.rs:3359-3362`) and MCP tool calls in `spawn_blocking` (`lib.rs:2444`, `2399`), so the
  heavy sync work sits on the blocking pool, not Tokio workers. The shared store Mutex is what
  couples MCP calls, event persistence and rescans.
- Sidecar polling: turn loop drains SSE with 50 ms waits (`opencode.rs:3502-3548`) and
  reconciles with synchronous HTTP every 1,000 ms (`RECONCILE_INTERVAL`, `50-52`,
  loop `3570-3637`); JSON snapshot diffing is O(history) per poll.

## 4. Time budget

Built-in run (508,559 ms):

| category | count | total ms | avg ms | file:line | confidence |
|---|---|---|---|---|---|
| Provider streaming (ThoughtStarted→ThoughtCompleted) | 24 steps | 505,995 | 21,083 | `agent/opencode.rs:2099-2130`, `2159-2174` | high |
| Tool execution (Observation durationMs) | 38 | 1,881 | 49.5 | `agent/mcp_bridge.rs:127-142` | high |
| ↳ `workspace.invokeFn` (node subprocess) | 1 | 1,551 | 1,551 | `agent/tools/workspace.rs:491` → `runner/exec.rs:24` | high |
| ↳ `workspace.write_file` (incl. internal rescan) | 1 | 166 | 166 | `agent/tools/filesystem.rs:468-514` | high |
| ↳ all other tool calls | 36 | 164 | 4.6 | `agent/mcp_bridge.rs:127` | high |
| Rescan after tool (coordinator, incl. fingerprint walk) | 13 | 28 | 2.2 | `rescan.rs:131-218`, `agent/opencode.rs:2443` | high |
| SQLite upsert inside write_file rescan | 1 | ~27 | 27 | `fnscope-store/src/lib.rs:1421-1773` | medium |
| Event persistence + bridge + UI + step transitions (residual) | 235 events | ~494 | ~2.1 | `agent/opencode.rs:1541-1578`, `lib.rs:4405-4451`, `stream.rs:63` | medium |
| Permission evaluation | 0 asks | 0 | 0 | `agent/permission.rs:206-254` | high |
| Prompt assembly (fnscope side, once) | 1 | ~6 | 6 | `agent/opencode.rs:3356-3420` | medium |

Attribution: provider 99.50 %, tools 0.37 %, rescans 0.006 %, persistence/bridge 0.10 %,
permissions 0 %. The same ~60 tokens/s generation rate holds in both runs (31.5k output+
reasoning tokens / 506 s here; 18.8k / ~306 s in the MCP arm), so the 509 s vs 329 s difference
is generated-token volume, not between-step work.

OpenCode MCP arm (329,037 ms): model/message spans 320,528 ms; tools 14,596 ms (39 calls,
374 ms avg); fnscope server-side MCP 3,769 ms; setup ~6.3 s. Provider ≈ 93-97 %, tools ≈ 4.4 %.

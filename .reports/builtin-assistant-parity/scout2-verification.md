# Scout 2 verification (S2-VERIFY) — built-in vs OpenCode vs shared

STATUS: complete; read-only code verification, no cargo, no source edits. Worktree HEAD `9878431`, tree clean apart from reports, so the W7-FIX-B built-in tracer is already in HEAD.

## Verified call-site map

| Concern | Built-in (`active_engine == "builtin"`) | OpenCode sidecar | Shared |
|---|---|---|---|
| Turn entry | `lib.rs:3490-3522` → `run::run_turn_with_ui` (`run/mod.rs:101,109`) | `lib.rs:3312-3392` → `opencode::run_turn` (`opencode.rs:2670-2817`) | `AgentTurnResult`, `assistant.rs:398-409` |
| Event persistence | `StoreSink::emit` `run/sink.rs:36-59` | `Emitter::emit` `opencode.rs:1541-1578` | `Store::append_agent_event` `fnscope-store/src/lib.rs:4404-4451` |
| WorkspaceInvalidated | controller `fnscope-agent/src/controller/mod.rs:566-590` | `opencode.rs:2436-2449` | `AgentEvent` `fnscope-agent/src/events.rs:114` |
| Rescan after tool | **none**; tools scan themselves | `sync_workspace` `opencode.rs:1979-1986` at `2443`; `file.edited` `3267-3269` | `RescanCoordinator::rescan` `rescan.rs:131-219` |
| End-of-turn rescan | `run/mod.rs:189-196`; child `run/child.rs:81-85` | `opencode.rs:2766-2769` | coordinator; external `engine.rs:638-640,757-762` |
| Tool-internal scan | `filesystem.rs:496,581` → `654-674`; `workspace.rs:62,168` | same registry via MCP (`mcp_bridge.rs:57-71`) | `upsert_graph` source `"manual"` `store/lib.rs:1390` |
| MCP post-rescan | n/a | `lib.rs:2405-2411` (`rescan_all`); JSON-RPC route none (`2441-2458`) | `rescan.rs:246-256` |
| Tool loop / classification | `controller/mod.rs:369-700`; `labels.rs:187-201`; `diagnostics.rs:38-44` | OpenCode forks tool parts (outside repo); `opencode.rs:1634-1661` | `Tool: Send+Sync` `fnscope-agent/src/tool.rs:135-141`; `lib.rs:2385`, `catalog.rs:53-55` |

## Corrections to `diag/scout-2-between-step.md`

1. **Built-in never calls `sync_workspace`** (only `opencode.rs:1979-1986`). The 13 `WorkspaceInvalidated` rows came from `controller/mod.rs:566-590` (4 upsertSchema, 6 upsertDraft, 2 generateCode, 1 write_file) with no rescan between Observation and invalidation; the 0–4 ms gap confirms it. "13 coordinator invocations / 28 ms" is not measured and is wrong for built-in.
2. Real built-in double scan: write/patch/generate → `filesystem::rescan` (`filesystem.rs:654-674`, source `manual`), then end-of-turn `rescan.rescan` (`run/mod.rs:193`, source `agent`). `invokeFn` adds a third full scan (`workspace.rs:266,460-469`).
3. `wrote` is set by any `WorkspaceInvalidated` (`run/sink.rs:37-39`, `opencode.rs:1542-1544`), so a blueprint-only or dry-run `generateCode` turn still triggers a full end-of-turn scan, contrary to `assistant.rs:398-400` ("changed files on disk"). `generateCode` is mutating for the controller regardless of `dryRun` (`labels.rs:188-201`), unlike `opencode.rs:1658`.
4. `rescan_all` after MCP calls rescans every scope (`lib.rs:2408-2410` → `rescan.rs:246-256`) although the tool already rescanned internally and only one scope changed.
5. `workspace.invokeFn`'s 1,551 ms is mostly `npx tsc --noEmit` (`workspace.rs:312-324` → `execute_bounded` at `491`), not the node invoke. `execute_bounded` is in `crates/fnscope-server/src/runner/exec.rs:24-111` (no `fnscope-runner` crate), 10 ms sleep at `:88`.

## Ordered work packages

### WP1 (item 2) — one rescan owner + batch deferral + DB-only skip
Files: `agent/workspace_sync.rs` (new), `run/mod.rs:74-77,189-196,261-272,304-310,367-420`, `run/child.rs:35-37,81-85`, `tools/filesystem.rs:443-599`, `tools/workspace.rs:19-213`, `opencode.rs:1920-1986,2436-2480,2766-2769,3267-3269`, `lib.rs:2385-2411`, `changes.rs:304`, `rescan.rs:131-219`, `fnscope-agent/src/controller/contract.rs:161-189`, `controller/mod.rs:369-373,566-591,700`, `labels.rs:187-201`.
- `WorkspaceSync { rescan: Option<Arc<RescanCoordinator>>, project_scope_id, dirty }` with `note(paths)`, `flush(source)` (one coordinator call), `flush_before_read()`.
- Tools take `Option<Arc<WorkspaceSync>>` via builder; default `None` keeps today's immediate `filesystem::rescan`, so `run/tests.rs:508-537` and the MCP path stay unchanged.
- `fnscope-agent` defines a `WorkspaceFlush` trait used by `ControllerConfig`; controller flushes once after the batch loop (`controller/mod.rs:700`), on cancel (`369-373`), and before a read that follows a dirty mutation. `run::build_registry` and the child harness share the gate.
- OpenCode: mark dirty at `2436-2449`, flush at step-finish `2460-2480`/idle, immediate on `file.edited`; the final flush replaces `2766-2769`. `lib.rs:2408-2410`: `rescan_all` → `rescan(&scope.id, "agent-tool")` (clone id before the move); `changes.rs:304` should use the coordinator when the route has state.
- `filesystem.rs:667-669` calls `upsert_graph_from(..., "tool")`; keep `store/lib.rs:1390` for CLI/manual.
- Conflicts: `run/mod.rs` and `opencode.rs` with WP4; `fnscope-store` with WP2 if `upsert_scan_result` lands there.

### WP2 (item 3) — SQLite write lock
Files: `fnscope-store/src/lib.rs:471-474,551-556,1421-1436,1635-1773,4404-4451,4476-4500,7076-7080`, `agent/run/sink.rs:8-90`, `opencode.rs:1503-1579`, `agent/trace.rs:107-135`.
- Add `append_agent_events(batch)`: one lock, one transaction, one `MAX(seq)`; keep `append_agent_event` as a one-item wrapper. Sink/Emitter flush per step boundary and publish only after commit, in order.
- Add `upsert_scan_result` (graph + scanned schemas in one transaction) called from `rescan.rs:166-179`; use `prepare_cached` for the per-row inserts at `1649-1773`.
- Stop per-event trace DB writes: `Emitter::emit` (`1556-1564`) does an `agent_trace` transaction in addition to the event transaction. Keep the file mirror.
- In-memory seq per scope: **unsafe as-is**; `fnscope scan` (`fnscope-cli/src/main.rs:304`) and `fnscope mcp` (`fnscope-cli/src/mcp.rs:831`) can write the same DB from another process. Allocate inside the batch transaction, or add an `agent_event_seq` table (`UPDATE … RETURNING`, migration plus schema-version bump); a cache must refresh from `MAX` on UNIQUE conflict.
- Verified: no store lock across scan/parse/subprocess. `rescan.rs:143-146` holds the per-scope coordinator lock across the scan by design; the store lock starts at `166`.
- Tests: `batched_events_are_contiguous_and_atomic_on_error`, `concurrent_event_and_trace_appends_do_not_deadlock`, `scan_result_graph_and_schemas_commit_together`; regressions `agent_scope_and_event_rows_are_monotonic_and_seal_once` (`lib.rs:10482`), `agent_trace_rows_are_monotonic_filtered_and_cascade_with_scope` (`10551`), `reusing_a_scope_id_in_another_session_keeps_events_isolated` (`10651`).

### WP3 (item 1) — concurrent tool execution
Files: `fnscope-agent/src/controller/mod.rs:369-700`, `labels.rs`, `tool.rs:135-141,267-273,465-475,509-535,606-635`, `controller/tests.rs`.
- Conservative `is_parallel_safe(tool)` allowlist (pure backend reads: read/search/list, graph search/get, trace, blueprint list/get). Never `flow.run`, `task`, `todo_write`, `tools.discover`, `workspace.invokeFn`, `terminal.run`, frontend origin (`tool.rs:18-36`), MCP tools, or calls whose `gate.check` is not `Effect::Allow` (`permission.rs:205-236`).
- Walk the batch as segments of consecutive parallel-safe calls; any other call is a barrier. Main thread validates/authorizes and emits Propose/Started in call order; workers only run `registry.execute`; join in call order and emit Observation/Failed in call order. Cap at `min(4, available_parallelism)`.
- Cancellation: check `CancelToken` before each launch, join launched calls, emit their rows, then return `cancelled`.
- Tests: `read_only_calls_in_one_step_overlap`, `a_mutating_call_is_a_barrier`, `observations_keep_provider_call_order`, `cancelled_batch_joins_started_calls`.
- Measured max saving is ~14 ms (diag §2); lowest priority, do after WP1/WP2.

### WP4 (item 4) — harness-agnostic extraction (no behavior change)
Files: `opencode.rs`, `run/sink.rs`, `run/mod.rs`, `engine.rs`, `agent/runtime.rs` (new), `agent/translate.rs` (new), `fnscope-agent/src/tool_effect.rs` (new).
- `agent/runtime.rs`: unify `Emitter` (`opencode.rs:1503-1579`) and `StoreSink` (`run/sink.rs:12-60`) into one persisting emitter (retry policy `sink.rs:62-90`, optional tracer).
- `agent/translate.rs`: `summarize_thought` (`1581-1601`), `tool_action_label` (`1671-1700`), `todos_to_tasks` (`1702-1728`), `tasks_from_tool_output` (`1730-1751`), `tool_summary` (`1753-1781`), `observation_output` (`1783-1812`), `tool_error_text` (`1814-1847`), `invalidated_paths` (`1849-1864`), `tokens_usage` (`1866-1888`).
- `fnscope-agent/src/tool_effect.rs`: one classification merging `opencode.rs:1634-1661`, `labels.rs:187-201`, `diagnostics.rs:38-44`; keep `canonical_tool_name` (`1603-1632`) as the static fallback of `tool_names::resolve_tool_name`. Call sites: `opencode.rs:2436`, `lib.rs:2385`, `catalog.rs:53-55`.
- `agent/turn.rs`: shared open-scope/tracer/result-meta/seal skeleton duplicated by `run/mod.rs:113-231`, `opencode.rs:2674-2729,2761-2817`, `engine.rs:672-809`.
- Keep OpenCode-specific: HTTP client `1307-1419`, engine sessions `1426-1501`, manager/sidecar `300-877`, SSE reader `2879-2974`, permission bridge `2975-3228`, prompt `3730-3790`, `TurnState` snapshot translation `1890-2667`.
- Conflicts: `opencode.rs` and `run/mod.rs` with WP1; must be last.

## Measurement caveats (item 5)

- `execute_bounded` (`runner/exec.rs:24-111`, sleep `:88`) polls every 10 ms and joins pipe threads: short commands inherit up to ~10 ms error; the 1,551 ms invokeFn figure bundles `tsc`.
- Rescan split only exists in `[rescan] scan_ms=… upsert_ms=…` stderr (`rescan.rs:199-212`); the server log was deleted, and tool-internal `filesystem::rescan` never logs timing. Observation→Invalidation gaps cannot substitute for scan time.
- `agent_traces` was empty because that binary predates built-in tracing. In this worktree `run/mod.rs:276-303,337-361` records only `turn.start`/`turn.finish`; no per-tool or per-rescan trace. W7-FIX-B is already committed here (`9878431`).
- Single run, one model, one session; 235 persisted events vs the brief's different counts. The DB is authoritative for persisted rows but never holds transient `ThoughtDelta`.
- Provider streaming dominates (505,995 of 508,559 ms per diag); between-step work is noise here.

## Risks / open questions

- Deferred rescans leave the graph stale for a read after a write in the same batch; `flush_before_read` must cover it.
- Changing `ToolResult` payloads (`rescan`, function count) can break UI pills and tests; `wrote` is an HTTP response field (`assistant.rs:398-400`), so fixing its meaning is observable.
- Parallel tool bodies share `Arc<Store>`; read-only tools still lock it, so parallelism may not help.
- In-memory seq is unsafe across processes unless allocation moves into SQLite.
- Project scope ids (`project-<hash>`, `workspace.rs:870-877`) differ from execution scope ids (`s<N>`, `run/mod.rs:114`); never pass the wrong one to `RescanCoordinator`.

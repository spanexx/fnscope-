# Scout: built-in assistant context assembly, pruning, compaction, resilience

Read-only audit. Worktree: `feature-builtin-assistant-parity`. Files read: `crates/fnscope-agent/src/spill.rs`,
`controller/` (mod, contract, guard, labels, discovery, ui_actions, tasks), `diagnostics.rs`, `flow.rs`,
`crates/fnscope-server/src/agent/{run/mod.rs,guidance.rs,catalog.rs,goal_context.rs,engine.rs,model.rs,permission.rs}`,
`assistant.rs`, `assistant_memory.rs`, relevant `lib.rs` route sections, `tool.rs`, `runner/exec.rs`, `run/child.rs`, `run/sink.rs`.

No P0 found. Ranked findings:

| # | Sev | Tag | Finding | Evidence (file:line) | Proof | OpenCode-style fix |
|---|-----|-----|---------|----------------------|-------|--------------------|
| 1 | P1 | shared-API | No retry/backoff for provider 429/timeout/5xx | `assistant.rs:1306-1315`, `1521-1533`, `1644-1651`; `controller/mod.rs:216-251` | One non-2xx or transport error becomes `provider returned HTTP ...`; the controller seals `SealingReason::Error` after at most one "empty answer" retry. No `Retry-After`, no attempt cap, no jitter. | Retry wrapper: exponential backoff + jitter on 408/409/429/5xx/transport, honor `Retry-After`, max ~5 attempts, typed retryable error, stream resumable. |
| 2 | P1 | architectural-gap | `token_ceiling` does not bound the real request | `assistant_memory.rs:151-168`, `222-310`; `model.rs:10-17`, `161-219` | Ceiling counts only system+history+tail. `FenceModel` then adds 40k context, the 61-tool directory and a 240k transcript, so a 16k-ceiling session can send tens of thousands of tokens. | Enforce the budget on the final provider payload (tools + messages), in one place; shrink directory/observations when over. |
| 3 | P1 | built-in-only | Shared native guidance never reaches the built-in engine | `guidance.rs:1-6`, `163-192`; `engine.rs:898`; `opencode.rs:3741-3745`; `assistant_memory.rs:338` | Only external and OpenCode turns call `native_guidance*`; built-in system is just `assistant::system_prompt()` + culture. Built-in misses goal/skill/plan workflow, progress style, permission and screen rules. Sizes: system literal ~2.6k chars; full MCP guidance ~7.3k chars. | Add a `ToolMode::Native` section (dotted tool names) and pass `native_guidance_for(mode, subagents, Native)` into the built-in system, before culture. |
| 4 | P1 | shared-API | Cache-hostile prompt prefix | `assistant_memory.rs:336-347`, `541-570`, `350-384`; `lib.rs:3616-3629` | Every successful turn appends turn-map rows for the new user+assistant messages, so the system message bytes change each turn; the hot window also drops from the front. Provider prefix caching needs a byte-identical prefix. | Static system prefix, append-only history, culture/hints in the tail; compact by writing one explicit summary block only when over budget. |
| 5 | P1 | built-in-only | Plan mode escaped by delegating to a build child | `fnscope-agent/src/permission.rs:93`; `run/child.rs:45-49`; `run/mod.rs:272-273`; `delegation.rs:41-45` | `task` is allowed in plan mode, and `subagent_type:"build"` gives the child `mode:"build"` and a build/full gate; the child can write while the parent promised plan-only. | Inherit the parent mode (never widen), or deny `task` in plan mode, or force child mode = parent mode. |
| 6 | P1 | built-in-only | Annotation turn still exposes goal/plan mutators via discovery | `catalog.rs:128-169`; `run/mod.rs:326-341`, `410-414`; `tools/goal.rs:47-70`; `controller/mod.rs:412-418` | The annotation catalog omits `plan.upsert`/`goal.proposeEdit`, but `goal_tools()` registers them executable and `tools.discover` resolves against `registry.specs()`, so the model can load and call them; permission is not plan-restricted. | Register an annotation-specific executable set, or dispatch-gate against the catalog allowlist, not just advertisement. |
| 7 | P2 | built-in-only | Spill paths are lost when the transcript is tail-clipped | `model.rs:275-290`; `tool.rs:136-137`; `spill.rs:66` | Old observations are dropped wholesale at the 240k cap; the `spillPath` lived inside the dropped text, so spilled content becomes unreachable although the file still exists. | Before clipping, replace old observations with a one-line stub carrying the spill path; keep a per-scope spill index. |
| 8 | P2 | architectural-gap | Recall layer is dead | `assistant_memory.rs:149`, `390-407`; `lib.rs:3257` | `build_archived_layers` always passes `recall: &[]`; the `[mN]`/`[inHotWindow]` recall slot never appears. Only Memory Hints recall old turns. | Wire an explicit recall tool or hint-triggered recall selection. |
| 9 | P2 | built-in-only | `subagents:false` despite a real task tool | `engine.rs:420-428`, `1152-1160`; `run/mod.rs:438-440`; `run/child.rs:40-100` | The descriptor tells the UI the built-in engine cannot spawn sub-agents, but `TaskTool` and child scopes exist. | Set `subagents:true` for built-in (or remove `task` if false is intended). |
| 10 | P2 | shared-API | External engines always told "no sub-agent spawning" | `engine.rs:898`; `guidance.rs:145-160`; `engine.rs:131-133` | `native_guidance` defaults `subagents=false`; a manifest declaring `capabilities.subagents:true` still gets the no-spawn paragraph. | Pass `engine.manifest.capabilities.subagents` into guidance. |
| 11 | P2 | built-in-only | Plan mode makes mutating tools discoverable | `catalog.rs:84-126`; `run/mod.rs:342-389`; `permission.rs:157-160` | Catalog hides writes, but handlers are registered anyway and discovery can advertise them; the permission gate denies, so the model burns steps proposing denied calls. | Make the executable registry match the mode catalog (or hide non-catalog specs from discovery). |
| 12 | P2 | built-in-only | Doom-loop guard is blind to varying errors; no no-progress stop | `guard.rs:32-50`; `contract.rs:178-189`; `controller/mod.rs:453-460` | Signature includes the outcome text, so a failing call whose message changes each time never trips; there is no consecutive-error cap. | Add consecutive-error and no-progress counters; inject a "stop and explain" system turn; seal as `stuck` after N. |
| 13 | P2 | built-in-only | Premature/empty Final is always accepted | `controller/mod.rs:265-288`, `311-324`; `assistant.rs:1706-1719`, `1900-1908` | A text-only reply seals even with pending tasks; non-stream `parse_chat_body` can return an empty Final, sealing an empty answer. | If tasks remain or the reply is empty, inject one continuation nudge before accepting Final. |
| 14 | P2 | shared-API | Stream failure triggers a full second request | `assistant.rs:1566-1584` | Any stream error falls back to non-streaming, even after deltas were shown: duplicated text in the UI and double cost. | Fall back only when zero deltas were emitted; otherwise return the partial with a typed error. |
| 15 | P2 | shared-API | 120 s global timeout covers streamed bodies | `assistant.rs:1306-1309`, `1644-1656` | `timeout_global` bounds the whole request including the SSE read, so a long but healthy stream is killed at 120 s. | Separate connect/read-idle timeouts; no total cap on an active stream. |
| 16 | P2 | architectural-gap | Cross-turn history keeps prose only | `assistant_memory.rs:171-200`; `run/mod.rs:64-65` | Tool calls and observations live in agent-scope events; the next turn's history only has archived user/assistant prose, so the agent forgets what it ran and saw. | Archive a compact per-turn tool digest as history, or resume the agent scope. |
| 17 | P2 | shared-API | Detached LLM compaction can overwrite newer culture | `lib.rs:3631-3650`; `assistant_memory.rs:843-864` | The compaction task is not awaited; a concurrent `update_culture` can write first and be clobbered by the older summary. | Await it, or compare-and-swap on a culture version. |
| 18 | P2 | shared-API | Token estimate is chars/4 with no tokenizer | `assistant_memory.rs:142-144` | CJK/code-heavy text is underestimated; tool schemas are not counted at all (see #2). | Use a provider tokenizer or a safety factor, and count tools. |
| 19 | P2 | built-in-only | `"@annotation"` substring flips the turn surface | `run/mod.rs:257-259` | Any question containing that text (or annotation context) silently disables task/MCP/write tools; user text controls the policy switch. | Use a structured annotation-turn flag from the route, not substring matching. |
| 20 | P2 | shared-API | Question cap drifted from the locked contract | `assistant.rs:30`; `docs/contract/rust-api.md:460` | Code accepts 50,000 chars; the contract says 2,000. | Record in `docs/drift.md` and reconcile one side. |

## Answers to the eight questions (compact)

1. **System prompt.** Built-in: `assistant::system_prompt()` (~2.6k chars, `assistant.rs:806-838`) then
   `render_culture_notes` (≤3k tokens/~12k chars, `assistant_memory.rs:17-29,336-347,461-538`). Per-step prompt
   (`model.rs:186-218`): context anchor (≤40k chars) → mode rules → capability directory (61 tools in build,
   `run/tests.rs:859-923`) → "Callable now" (29 core at step 1, `discovery.rs:8-53`) → fixed operating paragraph →
   transcript (≤240k chars). Guidance is external/OpenCode only (#3). Volatile: culture turn map every turn, sliding hot
   window, memory hints, screen snapshot, goal context, growing callable list. No timestamps; tool order is stable.
2. **Step 1.** `transcript=[user(question)]` (`controller/mod.rs:173`); `with_tasks` appends the task list only when
   non-empty (`tasks.rs:45-65`); `complete_streaming(transcript, registry.specs(), core_tools)` (`controller/mod.rs:194-211`).
   History = hot window + (dead) recall (`assistant_memory.rs:171-200`); system from `build_system`.
3. **Pruning.** Within a turn: none; the rendered transcript is clipped to the newest 240k chars with a marker
   (`model.rs:10-15,275-290`), each observation spilled at 24k (`tool.rs:98-139`). Across turns: newest messages until
   20k tokens, excluding the current question, streaming/interrupted rows and rows at/below `focus_seq`
   (`assistant_memory.rs:20-21,350-384`). Recall cap 15k is unused (#8). Stateless path: last 12 messages × 4k
   (`lib.rs:3771-3783`). Kept: newest turns verbatim; older content only as culture/hints.
4. **Compaction.** Deterministic is the default: after every successful answer `update_culture` merges entities,
   error markers, directive sentences and first-sentence turn notes (`assistant_memory.rs:541-570`; `lib.rs:3616-3629`),
   capped at 80 entries/list and 8k chars (`assistant_memory.rs:27-29,587-627`). LLM mode only when estimated culture
   >3k tokens: a detached call writes an ≤80-word `summary` (`lib.rs:3631-3650`; `assistant_memory.rs:843-864`).
   Preserved: summary + extracted markers + turn map; verbatim old turns are not preserved (hot window only).
   Trigger is after the answer, never before a call.
5. **Spill.** Threshold 24,000 chars for `data` JSON and each text part (`tool.rs:98-100,126-139,170-183`; `spill.rs:16`).
   File `<temp>/fnscope-spill/<scope>/<call-id>[-content-N].(json|txt)` (`spill.rs:69-107`). Preview
   `{truncated,fullChars,totalLines,headPreview(4k),tailPreview(1k),hint,spillPath}` (`tool.rs:103-116`; `spill.rs:17-20`).
   Retrieval: `workspace.read_file` offset/limit, `workspace.search_file`, `workspace.delete_temp_file`
   (`catalog.rs:592-626`; `filesystem.rs:102-127`; `spill.rs:66`). Runner output caps also spill partial stdout/stderr
   (`runner/exec.rs:51-67,114-120`). Cleanup: this process's dirs at shutdown, >24h dirs at startup (`spill.rs:63-64,118-178`).
6. **Guards.** `max_steps=24` (`contract.rs:181`). Repeat threshold 3: the third identical `(tool,args,outcome)` becomes a
   synthetic failure (`guard.rs:6-50`; `controller/mod.rs:453-460,641-656`). Alternating A,B,A,B threshold 4
   (`guard.rs:44-50`). One empty-answer retry (`controller/mod.rs:219-230`). One "all tasks complete" nudge
   (`controller/mod.rs:385-393`). Cancel between steps and before calls (`controller/mod.rs:185-187,327-330`).
   No consecutive-error cap; Final always wins; step limit returns `last_text` (`controller/mod.rs:660-675`).
7. **HTTP.** `ureq` agent with `timeout_global(120s)` (`assistant.rs:1306-1309`). No retry, no backoff, no `Retry-After`;
   non-2xx becomes a provider-error string (`assistant.rs:1336-1353,1529-1531`). One implicit stream→non-stream retry
   (`assistant.rs:1566-1584`) and one empty-answer retry in the controller. Only SQLite lock errors have a backoff
   (`run/sink.rs:8-9,72-90`).
8. **Native boundaries.** Guidance absent for built-in (#3); `subagents:false` with a real task tool (#9); external
   engines told no sub-agents (#10); plan-mode registry vs catalog (#11); annotation-turn mutators (#6);
   `"@annotation"` substring policy switch (#19). Child scopes deliberately get no `task`/MCP (`run/mod.rs:433-440`),
   and the `todo_write` controller special case is dead because the handler is always registered
   (`controller/mod.rs:355` vs `run/mod.rs:443-445`).

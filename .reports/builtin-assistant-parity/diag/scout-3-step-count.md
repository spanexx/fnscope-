# Scout 3 - step count and efficiency breakdown

Date: 2026-12-21 · Read-only diagnostic · Sources: `/home/spanexx/.local/share/fnscope/fnscope.db`
(session `as_000000000000000018f330fd74599da10000`, scope `s2`), sibling copy
`/tmp/diag-scout2/fnscope.db`, `~/Downloads/toolmode-ab-evidence/hotel-task/mcp/opencode-session.json`
and `ANALYSIS-hotel-task.md`.

## Evidence check first - the brief's 66-step tally is not on this machine

The named session holds **24 StepStarted**, not 66. The same 24-step stream is in the sibling
scout's DB copy (taken 07:58). Every `StepStarted` payload says `maxSteps: 24`, and the scope
sealed `step_limit` at 06:38:58 after 508.5 s. No `maxSteps` other than 10/16/24 survives even in
the DB's 5,010 free pages and there is no step-25 payload, so a 66-step run never lived in this
file. The 66 base cannot be honoured; the table below classifies all 24 real steps (share base 24).

| Kind | Brief | Actual s2 |
| --- | --- | --- |
| StepStarted | 66 | 24 |
| ActionProposed | 118 | 40 |
| Observation | 114 | 38 |
| ActionFailed | 7 | 2 |
| ScopeOpened/ScopeSealed | 5 | 1+1 |
| TasksUpdated | 23 | 6 |
| InterimMessage | 41 | 22 |
| FinalReply | 2 | 1 |
| UiCommand | 2 | 1 |
| ThoughtSummary | 1 | 0 |

## Headline

| | Built-in (hotel-5, s2) | OpenCode MCP arm |
| --- | --- | --- |
| Steps | 24 (cap 24, sealed `step_limit`) | 20 (completed) |
| Tool calls | 40 proposed, 38 executed, 2 rejected | 39, all completed |
| Wall time | 508.5 s | 320.5 s |
| Wall in provider reasoning | 506.0 s (99.5%) | n/a (reasoning text encrypted; 9,533 reasoning tokens) |
| Tool execution | 1.88 s (0.4%) | included in step time |
| Multi-tool steps | 9/24 (37.5%) | 10/20 (50%) |
| Single-tool steps | 14/24 (58.3%) | 9/20 (45%) |
| No-tool steps | 1/24 (4.2%) | 1/20 (5%) |
| Calls per step | 1.67 | 1.95 |

## Bucket table (exactly one bucket per step)

| Bucket | Steps | Wall ms | Share of 24 | Share of wall |
| --- | --- | --- | --- | --- |
| B1 empty-reply / provider-error / rate-limit retries | 1 | 72,249 | 4.2% | 14.2% |
| B2 malformed tool payload / alias / discovery misses or repeats | 6 | 77,281 | 25.0% | 15.2% |
| B3 redundant read-backs (get*, re-listing, dry-run repeats) | 5 | 142,535 | 20.8% | 28.0% |
| B4 single-tool turn the OpenCode arm batched | 1 | 30,522 | 4.2% | 6.0% |
| B5 W1 continuation nudge (system nudge / ThoughtSummary) | 0 | 0 | 0.0% | 0.0% |
| B6 upsertDraft edge-wipe repair / codegen mismatch | 1 | 36,037 | 4.2% | 7.1% |
| B7 extra reasoning / self-correction loop | 2 | 22,048 | 8.3% | 4.3% |
| B8 productive (schema/draft/codegen/invoke/UI/context) | 8 | 127,824 | 33.3% | 25.1% |
| **Total** | **24** | **508,496** | 100% | 100% |

Mixed steps are bucketed by their dominant cause; the appendix records what else happened.

## What each bucket holds

- **B1** - #19: empty provider reply, retried once (`MAX_EMPTY_REPLY_RETRIES = 3`). 72.2 s for zero
  output. No rate-limit or provider-error event was recorded anywhere in s2.
- **B2** - #03 schema rejected (`duplicate field sourceField`); #07 `upsertDraft` with empty args
  (`missing required field draft`) after three good draft saves; #09 discovery of 5 tools when 3
  were already loaded; #11 and #12 discover `listDrafts` twice with identical 246-char output;
  #13 `listDrafts` then blocked by the duplicate-call guard ("Wrong tool id on my part").
- **B3** - #04 and #10 re-list schemas; #14 five `getDraft` read-backs (74.7 s, the costliest step);
  #17 `list_dir "."` (35.8 s to learn only `.agents/` exists); #21 re-read of the controller it had
  just written. Largest wall bucket: 142.5 s / 28.0%.
- **B4** - #06: one schema upsert in its own turn, while #02 did two and the OpenCode arm did 4+2.
- **B5** - zero. The W1 nudge emits a `ThoughtSummary` (`controller/mod.rs:739`); s2 has none.
- **B6** - #20: `generateCode` wrote 5 comment-stub files ("rescanned (0 functions)"), so the model
  hand-wrote `controllers/HotelController.ts` with `write_file`.
- **B7** - #05 retried Reservation after the duplicate-field rejection; #08 re-upserted two drafts
  after the empty-args rejection.
- **B8** - #01 context load, #02 schema pair, #15 HotelController draft, #16 dry run, #18 real
  codegen, #22 `searchFunctions`, #23 live invoke, #24 navigate.

## Reading

- Wall time is reasoning latency, not tool time (99.5% vs 0.4%); the lever is steps.
- 13 of 24 steps (B2+B3+B7) = 241.9 s / 47.6% of wall went to repeats, read-backs and repairs.
  The OpenCode arm finished in 20 steps; the built-in run hit its 24-step cap with task t5 open,
  and only reached the live test by bypassing codegen.
- Batching is lower but not the main gap (1.67 vs 1.95 calls/step); the gap is repeated discovery
  and verification, plus a 72 s empty-reply retry.

## Appendix A - built-in, one line per step (hotel-5 / s2)

```
#01 18.1s B8 | 4 calls: todo_write, discover, read_file x2 | context load (goal+skill)
#02 15.2s B8 | 2 calls: upsertSchema Room, Guest
#03  7.8s B2 | 1 call: upsertSchema Reservation -> REJECTED "duplicate field sourceField"
#04  5.7s B3 | 1 call: listSchemas (2 schemas) - diagnostic re-list
#05  5.2s B7 | 1 call: upsertSchema Reservation (relation fixed) -> ok
#06 30.5s B4 | 1 call: upsertSchema Invoice - one schema per turn
#07 33.0s B2 | 5 calls: todo_write, upsertDraft x3 ok, upsertDraft -> REJECTED "missing required field draft"
#08 16.8s B7 | 2 calls: upsertDraft createReservation, transitionReservationStatus (repair)
#09  7.6s B2 | 1 call: discover (5 tools, 3 already loaded)
#10  2.9s B3 | 1 call: listSchemas (4 schemas) - re-list
#11  6.0s B2 | 1 call: discover listDrafts
#12 17.2s B2 | 1 call: discover listDrafts again (identical output)
#13  5.6s B2 | 1 call: listDrafts -> BLOCKED by duplicate-call guard ("Wrong tool id on my part")
#14 74.7s B3 | 5 calls: getDraft x5 (five drafts)
#15 27.9s B8 | 2 calls: todo_write, upsertDraft HotelController (7 edges); no interim text
#16  3.9s B8 | 1 call: generateCode dryRun -> plans 5 files
#17 35.8s B3 | 1 call: list_dir "." -> only .agents/
#18 18.4s B8 | 1 call: generateCode real -> 5 files, rescan 0 functions (comment stubs)
#19 72.2s B1 | 0 calls: empty provider reply, retried once
#20 36.0s B6 | 2 calls: todo_write, write_file controllers/HotelController.ts (stub repair)
#21 23.4s B3 | 1 call: read_file controllers/HotelController.ts (just written)
#22  7.9s B8 | 1 call: searchFunctions HotelController -> 4 functions
#23 30.4s B8 | 2 calls: todo_write, invokeFn live bookStay/checkInGuest/checkOutGuest -> pass
#24  6.0s B8 | 2 calls: todo_write, app.navigate map | final reply, sealed step_limit (t5 open)
```

## Appendix B - OpenCode MCP arm, one line per step

```
#01  7.5s | 4 tools: read_file, skill_get, listSchemas, listDrafts
#02 14.0s | 4 tools: upsertSchema x4
#03 13.1s | 2 tools: upsertSchema x2
#04 95.0s | 5 tools: upsertDraft x5
#05 11.2s | 3 tools: wireEdge x3
#06  3.1s | 2 tools: goal_get, checkBlueprint
#07 23.6s | 1 tool: plan_upsert
#08  2.5s | 1 tool: generateCode
#09  2.8s | 1 tool: generateCode
#10  6.8s | 4 tools: read_file x4
#11 37.0s | 2 tools: patch_file x2
#12  6.7s | 2 tools: patch_file x2
#13  5.9s | 1 tool: patch_file
#14  4.5s | 1 tool: patch_file
#15  3.1s | 1 tool: patch_file
#16 39.2s | 1 tool: write_file
#17  2.7s | 1 tool: searchFunctions
#18 11.6s | 1 tool: invokeFn
#19 23.7s | 2 tools: app_navigate, plan_upsert
#20  6.6s | 0 tools: final text answer
```

## Caveats

- OpenCode step wall includes MCP round-trips; built-in step wall is provider latency. OpenCode
  reasoning text is encrypted (empty in the export), so its reasoning time cannot be split out.
- The OpenCode arm completed the task; the built-in run was capped. Wall comparison is still
  "time-to-deliver" for one arm and "time-to-cap" for the other.
- The 66-step tally is the one unresolved discrepancy (not a rounding issue); if the orchestrator
  holds another DB snapshot, the per-step bucket map above applies unchanged.

# FINAL REPORT - built-in assistant parity run (2026-12-21)

Goal ledger: `.reports/goal-builtin-assistant-parity.md` · Board: `board.md` ·
Stack #72: #70 -> #71 -> #73 -> #74 -> #75 -> #76 · Baseline ref: `~/Downloads/toolmode-ab-evidence/hotel-task/ANALYSIS-hotel-task.md` (untouched).

## 1. Outcome and route

The built-in native assistant now completes the full hospitality task - 4 schemas with
relations, 5 wired drafts, generated TypeScript, an in-memory `HotelController`, a passing live
book/check-in/check-out test, and the Blueprint diagram view - and its total processed tokens are
below the OpenCode MCP arm. Step count, wall time and tool-output volume are still above it.

Route: audit-first umbrella run. `orchestrator` skill + repo profile were loaded; `goal`,
`goal-stack-delivery`, `stacked-delivery` and `recursive-improvement` are unavailable in this
environment, so the run used this goal ledger with `execute-pack` semantics and native
`gh stack` (recorded in ledger section 2, no invented gates).

## 2. Baseline audit (ranked, abbreviated)

P0 (trust/correctness): streamed turns requested no usage; UI double counted reasoning into
output and cached into input; prompt budget was a `chars/4` guess the ReAct loop ignored; a
text-only final sealed with open tasks (proven live: 4 schemas then stop).
P1: no provider retry/backoff; no shared native guidance in the built-in engine; cache-hostile
system prefix; malformed tool JSON silently became `{}`; `upsertDraft` drops wired edges;
destructive-shell denylist bypassable; plan mode allowed live invoke and a build child via
`task`; Stop not cancel-aware during approvals; orphaned thought spinners.
P2: spill paths lost on clipping; `subagents:false` despite a real `task`; unflagged truncation;
sealed scopes rendered interrupted work as done; HUD/turn mismatches; export drops usage.
Full detail: `scout-*.md` (4 independent audits) and `critic-*.md` (3 independent critics).

## 3. OpenCode reference and surpass ledger (summary)

Reference: `anomalyco/opencode` v1.19.5 (`810c0eba1a`) + latest main, cloned read-only.
- Stop/continue: OpenCode continues only on settled tool calls; todos never force continuation
  (`core/src/session/runner/llm.ts`, `opencode/src/session/prompt.ts`). fnscope keeps text-only
  finals terminal but nudges twice when tasks are open - stricter, still bounded.
- Usage: OpenCode always sends `stream_options.include_usage`
  (`packages/llm/src/protocols/openai-chat.ts:360`) and normalizes to disjoint buckets
  (`session/session.ts getUsage`). fnscope now does the same in-process and documents it (§50/54).
- Retry: OpenCode has capped backoff with `Retry-After` (`session/retry.ts`, `llm/src/route/executor.ts`).
  fnscope added a bounded deterministic equivalent in `send_chat`.
- Reasoning lifecycle: `processor.ts finishReasoning` closes each reasoning part; fnscope now
  enforces the same invariant in the reducer and on the retry path.
- Parallel tools: OpenCode starts local tool calls eagerly as fibers; fnscope is still serial
  (queued - `architectural-gap`).

## 4. Decisions and WHY (full register in the goal ledger)

A-1 audit-first route · A-2 run-local board · A-3 SubQ #max for every agent (operator
restriction; overrides the multi-model roster) · A-4 bare model id for the endpoint (the picker
saves a prefixed id the endpoint rejects; D-65 open) · A-5 bounded task nudge restoring half of
PR #41 while keeping PR #49's no-rewrite rule · A-6 single-model critics (operator restriction;
independence by fresh read-only sessions) · A-7 implicit thought settling + explicit retry
completion.

## 5. Wave table

| Wave | PR | Failure class | Steps | Calls | Uncached in | Cache read | Out | Reasoning | Total | Wall | Keep? |
|---|---|---|---|---|---|---|---|---|---|---|---|
| Baseline | - | premature final | 5 | 8 | 48,679 | 37,120 | 8,290 | 5,853 | 56,969 | 1m11s | incomplete |
| W1 nudge | #70 | stop with open tasks | 18 | 35 | 215,405 | 201,088 | 28,728 | 22,137 | 244,133 | 9m12s | keep: much further, sealed on empty reply |
| W2 thought lifecycle | #71 | orphan spinners | - | - | - | - | - | - | - | - | keep: invariant probed live |
| W3 usage frames | #73 | dishonest usage | - | - | - | - | - | - | - | - | keep: 49 assistant tests, D-64 |
| W4 provider retry | #74 | one bad response ends turn | 42 | 78 | 20,684 | 120,576 | 4,661 | 12,106 | 158,027 | 10m27s | keep: retries fired, honest error after cap |
| W5 permission hardening | #75 | shell bypass, plan escapes | - | - | - | - | - | - | - | - | keep: 9 server gate tests |
| W6 critic closure | #76 | archived turns, bucket merge | 66 | 118/114 | 27,324 | 335,104 | 7,903 | 23,591 | 393,922 | 8m29s | keep: **task completed** |

The W6 row is the stack-top live run (W5 build; W6 changes are UI/guard only and do not touch the
loop). It sealed `step_limit` after the live test passed and the diagram view opened.

## 6. Final 4-column comparison

| Metric | OpenCode MCP | OpenCode CLI | Built-in Baseline | Built-in Final |
|---|---|---|---|---|
| Completed | yes | yes | **no** | **yes** |
| Blueprint diagram view | opened | unavailable | not reached | **opened** |
| Steps | 20 | 35 | 5 | 66 |
| Tool calls | 39 | 44 | 8 | 114 executed |
| Uncached input | 78,609 | 66,354 | 48,679 | **27,324** |
| Cache read | 674,304 | 1,142,400 | 37,120 | **335,104** |
| Output | 9,291 | 10,724 | 8,290 | **7,903** |
| Reasoning | 9,533 | 15,656 | 5,853 | 23,591 |
| Total tokens | 771,737 | 1,235,134 | 56,969 (incomplete) | **393,922** |
| Wall time | **5m29s** | 7m06s | 1m11s | 8m29s |
| Tool-output chars | **40,166** | 38,073 | 11,051 | 134,696 |

Stretch target verdict: completion and the diagram view match; total tokens, uncached input,
output and cache read beat OpenCode MCP; steps, wall time and tool-output chars do not.

## 7. PR stack and merge order

`gh stack view --short` (stack #72): #70 -> #71 -> #73 -> #74 -> #75 -> #76, bottom to top,
every PR open, bases chained, nothing merged to trunk. Merge bottom-up. **Human merge gate: not
passed - awaiting the operator. No `gh stack merge` was run.**

## 8. Gates, critics, risks

Gates: `cargo fmt --check` OK; full workspace tests green on the W4 and W5 tops (17 test binaries,
0 failures; the W6 top adds only UI + guard tests: 191 UI, 50 assistant, 32 controller, 9 server
permission); `UI_CHECK_OK (180)`; `CULTURE_OK`. `bash scripts/check-surfaces.sh` will report
SURFACES_STALE on this worktree until the stack merges and the four installs are rebuilt - no
surface was reinstalled because the work is unmerged (documented gap, not claimed as done).
Critics: 3 independent SubQ #max read-only sessions; raised 1 P1 (bucket merge, fixed in #76),
2 P1 (interrupted turns spin - fixed in #76; Stop busy state - queued), 2 P1 security
(guard bypasses - hardened in #76; MCP bridge gate - queued), 7+ P2s queued.
Remaining gaps vs OpenCode: serial tool calls, no real prompt-budget enforcement, cache-unstable
prefix, guidance not shared with the built-in engine, `upsertDraft` edge loss, cancel-aware
approvals, model-picker id mismatch (D-65), and the unrun 2-clean-runs + non-hospitality smoke.

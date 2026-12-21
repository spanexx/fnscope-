# Iteration 0 baseline — built-in assistant on the hospitality task

Date: 2026-12-21 · Engine: built-in (`FNSCOPE_AGENT_RUNTIME=builtin`) · Model: `subq-savant-1.4-free`
(thinking: max) · Transport setting: `toolMode: mcp` (the built-in loop uses in-process tools).
Project: `/tmp/builtin-parity/hotel-1` · Goal: "Hospitality management system" (created in the Goal
workspace, same task text as `ANALYSIS-hotel-task.md`).

## Blocker found before the run

`ai.json` paired the OpenCode endpoint with `opencode/subq-savant-1.4-free`; the provider answered
HTTP 400 (model not in OpenCode Go). `opencode-go/...` was rejected the same way; a direct probe with
the same base URL, key and fnscope headers showed the bare `subq-savant-1.4-free` returns 200. The
model picker can save an id the endpoint rejects. Recorded as decision A-4 in the goal ledger; the
key was never printed.

## Result: INCOMPLETE

One hospitality turn (assistant message seq 10, scope `s10`):

| Metric | Value |
| --- | --- |
| Steps (`StepStarted`) | 5 |
| Tool calls | 8 (`read_file` x2, `todo_write`, `tools.discover`, `upsertSchema` x4) |
| Uncached input | 48,679 |
| Cache read | 37,120 |
| Output | 8,290 |
| Reasoning | 5,853 |
| Total tokens | 56,969 |
| Wall time | 71.1 s |
| Observation payload chars | 11,051 |
| Seal | `final` with open tasks |

The model created 4 schemas, then said "Schemas are in place. Next I'll create the five core
function drafts..." and emitted a text-only reply. The controller accepted it as `Final` and sealed
the scope. No drafts, no edges, no generated code, no `HotelController`, no live test, no Blueprint
diagram view.

## Root causes this baseline proves

1. **Premature final accepted with open tasks** (Wave 1 target). The task list still had open items;
   nothing nudged the model to continue.
2. **No native guidance in the built-in engine** (later wave). The OpenCode arms received the full
   workflow guidance; the built-in system prompt is only the assistant literal + culture notes.
3. **Usage display conventions** (later wave): the UI headline adds reasoning to output although
   reasoning is a subset of completion for OpenAI-shaped usage, and cached tokens are shown beside
   input without subtracting them.

## Evidence

- `fnscope.db` → `assistant_messages` seq 10 (`usage_json` above), `agent_scopes` `s10`,
  `agent_events` kinds: StepStarted 5, ActionProposed 8, Observation 8, InterimMessage 3,
  TasksUpdated 1, WorkspaceInvalidated 4, FinalReply 1, ScopeSealed 1.
- Capture script output: `parity-capture.py /tmp/builtin-parity/hotel-1` (run 2026-12-21).
- Screenshots: `.reports/builtin-assistant-parity/` (see the browser captures in the session log).

# Goal — API workbench Live Operator: visibility, lean context, reliability

Source: user request 2026-12-29 ("start implementing using the culture, using the
black box skills, the recursive improvement, the goal skill, making all decisions
yourself, and the stack delivery") after the operator test exposed: reply is
ephemeral unless the hidden drawer is reached, context is duplicated/bloated and
misses selection/drafts, and tool validation let bad capture paths / assertions
and duplicate scenarios through.

## Outcome (observable)

1. **Reply visibility (Phase 1)**: default HUD stays the subtle orb; after a turn
   the latest reply card stays while expanded until explicitly dismissed, a
   compact reply badge appears on the collapsed orb, and a mini thread of recent
   turns is viewable inside the HUD. The full assistant drawer opened from the
   HUD renders above the API workbench overlay instead of behind it.
2. **Lean context (Phase 2)**: a bounded compact snapshot (<= 2400 chars) is sent
   every turn: mode sentence, active tab/baseUrl/variables, endpoint and scenario
   index lines, active selection, dirty/draft flag, active scenario verdict only;
   full detail is fetched on demand via `api.listWorkbench` filters
   (`endpointId` / `scenarioId`). The server-side saved-records block is omitted
   while the live workbench context is present.
3. **Reliability (Phase 3)**: `api.upsertScenario` documents and validates capture
   `from` (`status`, `body.<path>`, `header.<Name>`), requires numeric expected
   for `status` assertions, rejects creating a duplicate scenario name without an
   `id`; `api.runStep` runs one scenario step for targeted debugging.

## Evidence

- Rust: `cargo fmt --all -- --check`, targeted `cargo test -p fnscope-server`
  (`api_workbench`, `workbench_context`), full workspace suite at the end.
- UI: `node ui/scripts/check-ui.mjs`, `node --test ui/scripts/test-lib.mjs`,
  `bash ui/build.sh`/stamp.
- Gates: `bash scripts/check-culture.sh`, `bash scripts/check-modularity.sh`,
  `bash scripts/check-surfaces.sh`.
- Browser lane: temp worktree server + mock API; DOM asserts for reply card,
  reply badge, thread, drawer z-index above workbench, compact context contents,
  validation errors, runStep; clean console; screenshots in
  `.reports/api-workbench/evidence/`.
- Critics: 2-3 read-only critic subagents on the current session model.

## Scope

In: `ui/src/assistant/LiveOperatorHud.tsx`, new HUD reply/thread module,
`ui/src/assistant/hud.ts`, `ui/src/apiworkbench/contextBridge.ts` and tab
components for selection reporting, `ui/src/apiworkbench/ApiWorkbench.tsx`,
`ui/src/input.css` workbench drawer override, `crates/fnscope-server/src/agent/
tools/api_workbench*.rs`, `crates/fnscope-server/src/assistant_context/assemble.rs`,
feature docs `docs/features/api-workbench/*`, `docs/drift.md`, tests/evidence.

Out: new model/tool UI-focus bridge (`api.focus` deferred to a later slice),
changes to locked contract types, new routes, release/merge.

## Authority

Decisions inside the contract are delegated; record each with WHY in the GRILL
addendum or ledger. Stop only at merge gate, contract contradiction, destructive
action or budget exhaustion.

## Budget

Three stacked slices, max two fix rounds per slice; red gate stops the stack and
is recorded here.

## Route

Existing feature with gaps -> feature-pipeline addendum (GRILL/PRD-TRD/IMPL/VERIFY
in docs/features/api-workbench) + surgical UI slices; black-box module slice for
the HUD reply/thread extraction; recursive-improvement critics before each commit.

## Stack (bottom -> top)

1. `feat/api-workbench-live-operator` -> `main` (already built/verified base)
2. `feat/api-workbench-hud-reply` -> `feat/api-workbench-live-operator`
3. `feat/api-workbench-lean-context` -> `feat/api-workbench-hud-reply`
4. `feat/api-workbench-operator-guards` -> `feat/api-workbench-lean-context`

## Decisions (with why)

- **Single worktree, sequential stacked branches.** The repo profile prefers a
  worktree per job, but the session is pinned to this worktree and the three
  slices share files (`hud.ts`, contextBridge, ApiWorkbench); sequential branches
  from the stack head avoid cross-worktree copies and keep one writer. Recorded
  exception.
- **Extract HUD reply/thread into a new module.** `LiveOperatorHud.tsx` sits at its
  modularity-debt ceiling (604 lines); hanging the reply card, thread and peek in
  a new black-box component keeps the HUD ratchet green without bumping debt.
- **Show drawer above workbench via html[data-api-workbench] CSS override.**
  The drawer already exists and carries markdown/tool cards; a scoped fixed
  overlay (z 130 > workbench 88) avoids forking a second transcript renderer.
- **Compact context instead of full detail.** Full scenario bodies/assertions
  scale with the workbench; an index + `listWorkbench(endpointId|scenarioId)`
  gives the model complete data on demand while keeping every turn small.
- **Validate at the tool boundary, not just document.** The live operator test
  produced `from: "body"` and `expected: {}`; the schema accepted both. Rejecting
  at `scenario_from_args` turns silent bad records into actionable errors.
- **Duplicate-name guard on create only.** Updating by id stays allowed; creating
  a second scenario with an existing name errors and names the existing id, so a
  retry cannot fork versions. Alternative rejected: auto-merge by name, which
  could overwrite user-edited scenarios.

- **Budget upkeep is part of the slice.** Adding 11 api.* tools + runStep pushed
  CLI compact list (>3k) and Code Mode index (>6k). Fixed CLI by summary cap
  12 chars (no budget change), tightened prompt copy to keep CLI guidance under
  6,800, rendered api nested payloads as `obj` in the Code Mode index, and raised
  that index budget 6,000 -> 7,000 with a comment (actual 6,774). Golden manifest
  now expects the 11 api.* tools. Alternative rejected: dropping api.* from the
  index or weakening the golden manifest without names.

## Ledger

- Wave 1 (HUD reply visibility): DONE - HUD reply card persists (no 6 s timer), collapsed Reply badge, HUD mini thread, drawer fixed z-130 above workbench; browser lane 4315 verified with mock LLM; UI tests 250 pass; check-ui 291 files; modularity/culture pending commit.
- Wave 2 (lean context): DONE - compact <=2400-char live index with mode sentence, scope, selection/dirty draft summary, endpoint/scenario one-liners and active report; full bodies/actions behind api.listWorkbench({endpointId|scenarioId}); server saved-summary suppressed when live context exists. Browser prompt capture 427 chars, no secret body, no duplicate saved block; Rust 13 tests, UI 251.
- Final full workspace suite: DONE - all crates green (fnscope-server 576, fnscope-cli 107, fnscope bins 82/54/7, parser/store/agent etc.). code_manifest_hints.rs extracted; debt ceiling 790->780; 743 files/59 debt entries.
- Wave 3 (operator guards + runStep): DONE - capture from grammar validated, status expected must be numeric, duplicate-name create rejected with existing id (update by id works), api.runStep added with stepId/stepIndex selection and clean errors. Runtime tool-bridge probe all expected results; Rust workbench tests 14 pass.

## Delivered stack (opened, merge gate is human)

| Layer | Branch | PR | Base |
|---|---|---|---|
| 1 | feat/api-workbench-live-operator | #119 | main |
| 2 | feat/api-workbench-hud-reply | #120 | #119 |
| 3 | feat/api-workbench-lean-context | #121 | #120 |
| 4 | feat/api-workbench-operator-guards | #122 | #121 |

GitHub stack: #123 (`gh stack link 119 120 121 122`). Merge order bottom -> top;
nothing merged to main by the agent. Critics: launched on current session model
(3 read-only roles); verdicts appended after completion.

## Critics (all on inherited session model)

- Behavior & Experience: FAIL -> fixed P1 duplicate bypass via unknown id, P2 mojibake placeholder,
  P2 stale PRD/IMPL claims; re-probed DOM workflow passes.
- Metrics & Efficiency: FAIL -> P0 dirty worktree resolved by final commits/gates; P1 string-slice
  context truncation fixed structurally (valid JSON test); P2 comment/headroom/net-line/culture-lane
  recorded; CLI list measured 2873/3000, context worst case 2343/2400.
- Reliability & Edge Cases: FAIL -> fixed P1 unknown-id upsert, P1 numeric HTTP status bounds; P2
  trim/duplicate/capture normalization, plan listWorkbench allow, runStep selector errors, HUD
  dismissal/typing/thread behavior, context reset/undefined/loading/truncation, HTTP CRUD shared
  validation.
- Accepted follow-ups: HUD dismissal not persisted across reload; endpoint method not enum-validated.
- CI repair: base-layer commit fixed CLI compact list, Code Mode budget, golden manifest, CLI guidance
  and permission allow; stack rebased, stale UI stamps recomputed, top branch full suite green.

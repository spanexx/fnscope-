# Orchestrator lessons

Every orchestration run ends here. The next orchestrator reads this before planning.

| ID | Date | Run | What happened | Root cause | Guardrail | Applied to |
|---|---|---|---|---|---|---|
| L-1 | 2026-11-26 | orchestrator-skill-v2 | The old skill routed to `cline-one` / `opencode-action` CLI wrappers, hid model choice, and relied on report files and exit codes. | The orchestration layer was built around external processes instead of OpenCode's built-in child sessions. | Route to explicit OpenCode agents (`impl`, `scout`, `review`, `critic`); every child has an explicit model; use background subagent reports; keep the model scorecard. | skill, agent roster, scorecard |
| L-2 | 2026-11-26 | workspace-ui discovery | Five DeepSeek `#max` scouts were launched at once; two returned empty or hit the free usage limit. | Free-tier concurrency/usage cap, not task complexity; the wave ignored the model's known quota risk. | Cap concurrent `#max` scouts at 1–2; use Hy4/MiMo for broad reads; reserve DeepSeek `#max` for synthesis, review and high-risk context; fall back within the free tier and record the degradation. | scorecard, board, scout routing |
| L-3 | 2026-11-26 | worktree setup | The Windows-created worktree checked out CRLF files; `check-culture.sh` died at `set -euo pipefail`, and WSL Git could not resolve the worktree's Windows `.git` path. | No `.gitattributes` and a Windows-generated `gitdir` file used across the WSL boundary. | Add `* text=auto eol=lf`; normalize with `tr -d '\r'`; point the worktree `.git` at the WSL gitdir for WSL Git; re-run `CULTURE_OK`. | repo, worktree setup, ledger |
| L-4 | 2026-11-26 | discovery/review | DeepSeek `#max` and MiMo both hit free usage limits; the Hy4 fallbacks completed. | The free-tier cap applies across models and concurrent sessions, not just one model. | Check availability before a wave; cap free-agent concurrency; use the fallback ladder DeepSeek `#max` → Hy4 `#high` → orchestrator; record the degradation. | scorecard, scheduler |
| L-5 | 2026-11-26 | implementation wave | The free tier was exhausted for J1/J2 implementation before the first edit; the paid orchestrator model became the only lane. | The wave budget treated free capacity as available after discovery had already consumed it. | Treat free capacity as a finite wave budget; reserve the paid fallback for the critical path; run paid jobs serially or in a small wave; record the cost/limit. | scorecard, board, goal ledger |
| L-6 | 2026-11-27 | wave 2 | J5/J6/J7 were assigned large greenfield UI work on Hy4 free; J5 and J7 produced no files, J6 stopped after 4 of 10 files. | The routing overestimated Hy4's implementation/step capacity for large from-scratch work. | Use Hy4 for read-only review/scout or small edits; use paid DeepSeek for large greenfield implementation; the two-strike rule sends a failed free implementer to the paid lane. | scorecard, scheduler, wave briefs |
| L-7 | 2026-12-07 | sequential takeover | Five tasks (invoke UI, Node receivers, Go harness, Rust harness, sandbox plan) shared `runner/mod.rs`/`runner_for` and one feature pack; a parallel wave would have conflicted. | The original plan assumed disjoint paths, but these tasks all extend the runner registry and the same harness directory. | Run shared-lock work as one serial lane; keep compile budgets separate from runtime deadlines; reuse host Go/Cargo caches so the real-toolchain tests stay bounded. | board, runner design, gate evidence |
| L-8 | 2026-12-07 | JSON preview correction | The agent treated "flashcard JSON preview" as a syntax-highlighted text block and told the user it was built; the reference was the flashcards row explorer (`JsonTree.tsx`) with expandable branches and editable cells. | The brief named the pattern but the implementation relied on a prior text component instead of reading the referenced component; visual verification happened only after the complaint. | For a named UI reference, open the live page or read the referenced component before coding; port its interaction model, not just its label; browser-check the actual interaction before reporting done. | UI briefs, review checklist, node-view/explorer work |
| L-9 | 2026-12-08 | blueprint-project | Creating a blueprint on an already-scanned folder would have replaced its graph with an empty one; the code passed its own tests because no test covered "create then scan then create". A second full test run then failed 31 server tests with `/tmp` full. | The brief said "keeps any scanned graph" but the store worker implemented "upsert empty graph"; the reviewer caught it. The test environment has a 1.9 GB `/tmp` tmpfs that the Go/Rust harness filled. | For every "preserve existing data" sentence, add a test that creates the data first, then runs the new path, then asserts the data survived. Keep `/tmp` headroom by clearing harness targets; record disk-full runs as environmental only after a clean rerun. | store tests, review checklist, gate lane |
| L-10 | 2026-12-08 | schema-model | The profile named `impl`/`scout`/`review`/`critic` agents, but this environment has only the built-in `explore` and `general` subagents; `CONTEXT.md` was also absent. Dispatching to the old IDs would have failed after context was spent. | The profile was copied forward without re-checking the live agent/model catalog. | At run start, verify every agent ID and model in the profile against the live environment; if an ID is absent, map the role onto a built-in agent with an explicit model and update the profile before dispatching. | profile, scheduler, every wave brief |
| L-11 | 2026-12-08 | schema-model | The post-impl sim printed `SCHEMA_SIM_OK` but the independent reviewer found 7 of 11 PRD scenarios only partly demonstrated (one id not all ids, happy-path-only validation, no relation removal, no cross-surface comparison). | The sim was written as a feature walkthrough, not as one assertion per Behavioral Spec scenario. | Draft the sim from the PRD's Behavioral Spec table and tick each scenario as a named step before claiming the sim covers the contract. | sim template, VERIFY checklist |
| L-12 | 2026-12-09 | schema-blocks | The minified UI built, passed 36 helper tests and `check-ui.mjs`, then threw `Cannot access 'selectedFn' before initialization` in the browser because a new effect sat above the declaration in `WorkspaceApp`. | The gate checked build output and pure helpers, not a runtime mount; minification renamed the TDZ variable, so the source order looked harmless. | Every UI pack ends with a browser mount smoke (page loads, zero console errors, one visible schema/function surface) before the commit; treat a bundle build as asset proof only. | UI gate, VERIFY evidence, browser checklist |
| L-13 | 2026-12-31 | surgical corrections PR #153 | CI Verify failed on `git diff --exit-code -- ui/dist` because the committed UI stamp was built while an untracked `ui/src` file was present; the branch was pushed after targeted checks without running the full local CI Verify job. | Push was allowed with no local full-gate stamp, and the stamp was computed from a dirty source tree. | Require `bash scripts/verify-local.sh` after committing; it demands a clean tracked tree, runs every CI Verify step locally, and writes a tree-keyed stamp. `.githooks/pre-push` blocks pushes without a matching stamp; `check-culture.sh` verifies the hook and rule exist. | AGENTS.md, pre-push hook, verify-local.sh, check-culture.sh |

## How to add a lesson

Use the next ID (`L-2`, `L-3`, …). Keep the row short; put detail below if needed.

Required fields:

- **What happened** — the observable failure or success.
- **Root cause** — the rule, brief, model or process that allowed it.
- **Guardrail** — the concrete check or routing change that prevents a repeat.
- **Applied to** — skill, agent prompt, scorecard, checklist or repo workflow.

Rules:

- A lesson that was not applied is not closed. Mark it `open` until the guardrail exists.
- A recurring lesson is an escalation, not another row. Strengthen the existing guardrail.
- If a model failed because the brief was vague, fix the brief; do not blame the model.
- If a model failed twice on the same task type, update the scorecard to route around it.
- If nothing needs changing, record an evidence-backed "no change" rather than inventing work.

## Open lessons

- **2026-12-09 — worktree cleanup destroyed a worktree.** `git worktree remove --force`
  was given a path containing a space created by a shell variable that PowerShell had
  already expanded; git resolved it to the feature worktree and deleted its contents
  before failing. Guardrail: never build a worktree path through a shell variable
  crossing the Windows→WSL boundary; write the whole command into a script file under a
  temp path and pass literal paths. Uncommitted docs were lost and rewritten; nothing
  else was affected.
- **2026-12-09 — API response wrapper missing from the brief.** The UI helper assumed
  `{"draft": ...}` while contract §19 only specified the list wrapper. Guardrail: the
  contract now states the single-record wrapper for POST/PUT, and worker briefs quote
  it.
- **2026-12-09 — UI workers assume the happy entry point.** The gap-check UI built the
  panel but did not check that the assistant dock opens without a selected function, so
  the feature was unreachable on its own data-only target. Guardrail: UI briefs must name
  the entry path and the zero-state ("open with no function selected").
- **2026-12-09 — simulation asserted a rule a previous step had just fixed.** The
  gap-check sim grepped for `money_as_float` at the MCP step after the schema patch
  cleared it. Guardrail: every sim assertion names the state at that step, not the seed.

## Retrospective prompts

At the end of every wave or pack:

1. What broke, and what did it cost?
2. Why did the process allow it?
3. Which rule, brief, model or gate should have caught it?
4. What changed now, and where is it recorded?
5. Did a previous lesson recur? If yes, escalate.
6. What is the next smallest experiment that would test the fix?

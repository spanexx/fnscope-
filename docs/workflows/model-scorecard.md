# Model scorecard

Evidence-based routing for the orchestrator. The scorecard answers: **which model, for which
task, at which variant, and why**.

Status: **one observed run (2026-12-09).** The routing table reflects the operator's
DeepSeek-Flash/SubQ restriction and the models actually present in the catalog; the
`*-free` DeepSeek IDs named below are not available in this environment.

## Rubric

Grade each dimension 1–5 after every child session:

| Dimension | 5 | 3 | 1 |
|---|---|---|---|
| Correctness | Solved it; no rework | Solved with review fixes | Failed or unsafe |
| Scope / contract | Stayed inside owned paths and contract | Minor drift caught in review | Scope drift or contract break |
| Tool use | Read, edited and tested cleanly | Needed guidance | Wrong tools or repeated mistakes |
| Test quality | Meaningful tests, gate evidence | Basic tests | No tests or self-reported only |
| Communication | Terse, exact, actionable | Acceptable | Vague or misleading |
| Efficiency / reliability | Low steps, no rate limits | Normal | Timed out, throttled or looped |

Confidence:

- **Low** — one run, or a task unlike the next one.
- **Medium** — two consistent runs on the same task type.
- **High** — repeated runs across jobs and repos.

Rules:

- Grade **task fit**, not general intelligence.
- Do not blame the model for a vague brief. Fix the brief first.
- Two failures on a task type → mark the model **avoid** for that type and route to the backup.
- One success does not make a model the default. Require repeat evidence.
- The orchestrator grades workers. The critic grades the orchestrator's decisions; the
  orchestrator does not grade itself.
- A reviewer PASS is a source audit, not compile evidence unless the reviewer ran the gate.

## Current routing

Initial defaults only. Update this table after calibration; do not append a second table.

| Task type | Primary | Backup | Avoid until proven | Evidence |
|---|---|---|---|---|
| Rust implementation | `opencode-go/deepseek-v4.1-flash#high` | `opencode-go/subq-savant-1.4-free#max` | paid Pro/Luna/Gemini (operator restriction) | run 2026-12-09 (draft backend, pending) |
| TypeScript / UI implementation | `opencode-go/deepseek-v4.1-flash#high` | `opencode-go/subq-savant-1.4-free#max` | paid Pro/Luna/Gemini (operator restriction) | run 2026-12-09 (draft helpers, 4/5) |
| Source review | `opencode-go/subq-savant-1.4-free#high` | `opencode-go/deepseek-v4.1-flash#max` | - | none |
| Critic / process audit | `opencode-go/deepseek-v4.1-flash#max` | `opencode-go/subq-savant-1.4-free#high` | - | none |

## Run log

### 2026-12-09 - draft-functions prep

| Role | Model | Grade | Note |
|---|---|---|---|
| Scout (backend map) | `opencode-go/gpt-6-luna#high` | 4/5 | Exact file:line map with signatures; done before the operator excluded Luna, so not a routing datapoint. |
| Scout (UI map) | `opencode-go/gpt-6-luna#high` | 4/5 | Useful selector and ownership map; same caveat. |
| UI helper implementation | `opencode-go/deepseek-v4.1-flash#high` | 4/5 | 8 new tests, 46 total, stayed in owned files, committed. Weakness: response-wrapper assumption; the contract now states it. |
| Draft backend implementation | `opencode-go/deepseek-v4.1-flash#high` | 4/5 | Model/store/server/CLI/MCP in one run, 18 new tests, fmt clean, correct 409 referrers. Weakness: CLI human format drifted from the contract wording. |
| Draft UI implementation | `opencode-go/deepseek-v4.1-flash#high` | 4/5 | Canvas, inspector and App wiring in one run; 15 new files, tests green. Weaknesses: import cycle with `api` and the assistant stayed function-gated (caught in review). |
| Gap-check backend (B5) | `opencode-go/deepseek-v4.1-flash#high` | 4/5 | Nine rules + route + CLI/MCP; 27 new tests; deterministic. Weakness: CLI line omitted the rule. |
| Gap-check UI (U5) | `opencode-go/deepseek-v4.1-flash#high` | 3/5 | Panel, Apply Fix and badges worked, 6 tests. Weaknesses: runtime import cycle and the audit was unreachable without a function; both fixed by the orchestrator. |
| Unified-selection UI | `opencode-go/deepseek-v4.1-flash#high` | 4/5 | Selection helpers, four schema-aware views, switcher; 64 tests, browser walk. Weakness: chose a `ViewSwitcher` filename that collided with an existing component; corrected before commit. |
| Schema-scanning backend | `opencode-go/deepseek-v4.1-flash#high` | 4/5 | Six extractors, store schema 7 merge, route/CLI/MCP, fixture; scoped tests green. Weaknesses: two test iterations on link remapping; `.prisma` only by filename (documented). |
| Schema-links UI | `opencode-go/deepseek-v4.1-flash#high` | 4/5 | Link helpers, poll wiring, READ/WRITE chips, 7 tests. Weakness: a partial node_modules copy needed an install before the build; nothing committed. |

Unlisted free models may be used as **calibration candidates**. Do not route production work to
them until they appear in this table with evidence.

## Models

### DeepSeek V4.1 Flash Free

- IDs: `opencode/deepseek-v4.1-flash-free` with `#low`, `#high`, `#max`.
- Cost: free in the current catalog.
- Prior strengths: reasoning, code reading, tool use, test writing.
- Prior weaknesses: can be verbose; free-tier rate limits unknown; `#max` is slower and
  token-heavier.
- Observed: 3/5 deep scouts succeeded; 2 hit the free usage limit when five `#max` scouts ran
  concurrently. Quality of completed briefs was high; the failure was quota/concurrency, not
  task complexity.
- Best at (prior): deep scouting/context gathering, Rust/TS implementation, code review,
  contract reading.
- Routing note: cap concurrent `#max` scouts at 1–2; use Hy4/MiMo for broad reads and DeepSeek
  `#max` for synthesis and high-risk review.
- Avoid (prior): final architecture decisions without a second model; high-stakes contract
  changes alone.
- Grades:

| Date | Job | Task type | Correctness | Scope | Tools | Tests | Comms | Efficiency | Confidence | Notes |
|---|---|---|---|---|---|---|---|---|---|---|
| — | — | — | — | — | — | — | — | — | — | pending |

### Hy4 Flash Free

- ID: `opencode/hy4-flash-free` with `#none`, `#high`.
- Cost: free.
- Prior strengths: speed, search, summarization, breadth-first exploration.
- Prior weaknesses: less proven on deep Rust and subtle contract work; may over-summarize.
- Observed: strong as a read-only reviewer/scout; three large greenfield UI jobs produced zero or
  partial code under the step cap.
- Best at (prior): light scouting, fast file maps, short briefs, read-only review, docs lookup.
- Avoid (prior): large from-scratch implementation, deep context gathering, contract changes,
  final review.
- Routing note: DeepSeek `#max` is the deep scout; Hy4 is the fast/backup scout and reviewer, not
  a default greenfield implementer.
- Grades:

| Date | Job | Task type | Correctness | Scope | Tools | Tests | Comms | Efficiency | Confidence | Notes |
|---|---|---|---|---|---|---|---|---|---|---|
| — | — | — | — | — | — | — | — | — | — | pending |

### MiMo V2.6 Flash Free

- ID: `opencode/mimo-v2.6-flash-free` (no variants).
- Cost: free.
- Prior strengths: multimodal input, fast summarization, a different model family from DeepSeek.
- Prior weaknesses: less proven on deep code correctness; may be less precise on Rust.
- Observed: one critic run hit the free usage limit before producing a review.
- Best at (prior): process critique, docs, UI copy, second-opinion reading.
- Reliability note: use Hy4 `#high` as the critic fallback when the free-tier cap is active.
- Avoid (prior): sole reviewer on high-risk code; deep Rust implementation.
- Grades:

| Date | Job | Task type | Correctness | Scope | Tools | Tests | Comms | Efficiency | Confidence | Notes |
|---|---|---|---|---|---|---|---|---|---|---|
| — | — | — | — | — | — | — | — | — | — | pending |

### Anthropic Claude Haiku (pending)

- Status: **not in the current catalog.** Connect Anthropic before routing to it.
- Cost: paid; do not assume it is cheap just because it is smaller.
- Intended use: scout and light implementation, if it grades better than the free roster.
- Do not route until it appears in `opencode models` and has calibration evidence.

### Orchestrator (user-selected)

- The user selects the orchestrator model; the skill does not override it.
- Use it for planning, final gate, conflict resolution and high-risk review.
- The critic grades the orchestrator's decisions, not the model in isolation.
- Track quota pressure. If the orchestrator is paid, keep bulk work on the free roster.

## Evidence log

Append one row per completed child. Link the job/commit/review where possible.

| Date | Job | Agent | Model | Task type | Correctness | Scope | Tools | Tests | Comms | Efficiency | Verdict | Notes |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 2026-11-26 | S1 UI architecture | scout | deepseek-v4.1-flash-free#max | deep research | — | — | — | — | — | 1 | fail | Free usage limit reached before a brief was produced; relaunched on Hy4 `#high`. |
| 2026-11-26 | S2 server/scopes | scout | deepseek-v4.1-flash-free#max | deep research | 5 | 5 | 5 | n/a | 5 | 4 | pass | Detailed, file:line, additive API, contract escalation identified. |
| 2026-11-26 | S3 wireframe acceptance | scout | deepseek-v4.1-flash-free#max | deep research | 5 | 5 | 5 | n/a | 5 | 4 | pass | Complete interaction inventory and gap list. |
| 2026-11-26 | S4 process/gates | scout | deepseek-v4.1-flash-free#max | deep research | — | — | — | — | — | 1 | fail | Empty report, then free usage limit; relaunched on Hy4 `#high`. |
| 2026-11-26 | S5 product quality | scout | deepseek-v4.1-flash-free#max | deep research | 5 | 5 | 5 | n/a | 5 | 4 | pass | Strong public-product/security extension brief; scope discipline noted. |
| 2026-11-26 | S1 UI fallback | scout | hy4-flash-free#high | deep research | 4 | 4 | 5 | n/a | 5 | 5 | pass | Useful module split; its client-side scope shortcut was rejected by the server evidence. |
| 2026-11-26 | S4 process fallback | scout | hy4-flash-free#high | deep research | 5 | 5 | 5 | n/a | 5 | 5 | pass | Exact gate/guardrail findings; used in Phase 0. |
| 2026-11-26 | pack critic | critic | mimo-v2.6-flash-free | process review | — | — | — | — | — | 1 | fail | Free usage limit; relaunched on Hy4. |
| 2026-11-26 | pack critic follow-up | critic | hy4-flash-free#high | process review | 5 | 5 | 5 | n/a | 5 | 4 | pass | Confirmed all blocker/high fixes; `NO_REMAINING_BLOCKERS`; first pass hit max steps. |
| 2026-11-26 | J1 server | impl | deepseek-v4.1-flash-free#high | server implementation | — | — | — | — | — | 1 | fail | Free usage limit reached before the first edit; relaunched on the paid fallback. |
| 2026-11-26 | J2 UI foundation | impl | deepseek-v4.1-flash-free#high | UI implementation | — | — | — | — | — | 1 | fail | Free usage limit reached before the first edit; relaunched on the paid fallback. |
| 2026-11-26 | J1/J2 paid fallback | impl | opencode-go/deepseek-v4.1-flash | implementation | — | — | — | — | — | — | running | Last-resort lane after the free tier was exhausted; budget risk recorded. |
| 2026-11-27 | J5 explorer | impl | hy4-flash-free#high | greenfield UI implementation | — | — | — | — | — | 1 | fail | Max steps after reading only; zero files/commit. Re-dispatched paid. |
| 2026-11-27 | J6 views | impl | hy4-flash-free#high | greenfield UI implementation | 3 | 4 | 4 | n/a | 4 | 1 | fail | Partial: 4 of 10 files, no commit; max steps. Paid continuation. |
| 2026-11-27 | J7 invoke | impl | hy4-flash-free#high | greenfield UI implementation | — | — | — | — | — | 1 | fail | Completed silently with no files/commit. Re-dispatched paid. |
| 2026-12-08 | S1–S4 blueprint scouts | scout | claude-haiku-5-5#high / gpt-6-luna#high | deep research | 5 | 5 | 5 | n/a | 5 | 5 | pass | Exact file:line seams; all four reports used. |
| 2026-12-08 | P2 store foundation | impl | deepseek-v4-pro#high | Rust implementation | 4 | 4 | 5 | 5 | 5 | 5 | pass with fixes | Data-loss on existing root found by review and fixed; strong schema/test work. |
| 2026-12-08 | P3 server routes | impl | deepseek-v4-pro#high | Rust implementation | 4 | 4 | 4 | 5 | 5 | 4 | pass with fixes | One borrow error and two review findings fixed by orchestrator. |
| 2026-12-08 | P4 CLI/MCP | impl | deepseek-v4-pro#high | Rust implementation | 3 | 4 | 4 | 4 | 4 | 4 | pass with fixes | ureq API misuse and path/fallback holes; fixed. |
| 2026-12-08 | P5 UI flow | impl | claude-haiku-5-5#high | UI implementation | 4 | 5 | 5 | 4 | 5 | 5 | pass with fixes | Empty-state render gap found in browser; fixed. |
| 2026-12-08 | R1 store/server review | review | claude-haiku-5-5#high | code review | 5 | 5 | 5 | n/a | 5 | 5 | pass | Found the HIGH data-loss bug and orphan-row gap. |
| 2026-12-08 | R2 CLI/UI review | review | gpt-6-luna#high | code review | 5 | 5 | 5 | n/a | 5 | 5 | pass | Found the marker/DB collision, path and MCP fallback gaps. |
| 2026-12-08 | C1 topology critic | critic | mimo-v2.6-pro | process review | 5 | 5 | 5 | n/a | 4 | 4 | pass | Caught doc-lock bypass, fallback hole and verification theatre. |
| 2026-12-08 | drift review schema-model | review | deepseek-v4.1-flash-free#max | code review | 5 | 5 | 4 | n/a | 5 | 2 | pass | Found 2 real code gaps (404 fallback, MCP scope resolution) plus 7 sim-evidence gaps; slow and needed one nudge, but precise and actionable. |
| 2026-12-09 | schema-blocks source audit | review | deepseek-v4.1-flash-free#max | code review | 5 | 5 | 5 | n/a | 5 | 2 | pass | Found compatibility gating, close-refresh, poll-write, two-click wire and click-delete gaps; slow but exact. |
| 2026-12-09 | schema-blocks fast audit | review | hy4-flash-free#high | code review | 5 | 5 | 5 | n/a | 5 | 5 | pass | Re-audited the fix batch and found the self-drag conflict, indirect close paths and missing D-18 entry; fast and precise. |

## Calibration queue

Run these before trusting the routing table:

1. **Scout** — map `crates/fnscope-server` with `deepseek-v4.1-flash-free#max`; grade the brief.
2. **Impl** — one small, isolated Rust job with `deepseek-v4.1-flash-free#high`; grade rework.
3. **Review** — audit that diff with `deepseek-v4.1-flash-free#max`; grade findings and false
   positives.
4. **Critic** — audit the same brief/report/verdict with `mimo-v2.6-flash-free`; grade the
   process findings.
5. Record confidence and update **Current routing** only after the run.

## Update protocol

After every child:

1. Add a grade row.
2. Note one strength and one weakness observed.
3. Update confidence for that task type.
4. If the result contradicts the current routing, change the table or write why not.
5. If a model fails twice on a task type, mark it avoid and route to the backup.
6. If the failure was caused by the brief, record a lesson instead of downgrading the model.

The routing table is the only routing authority. A model's reputation, price or name is not
evidence.

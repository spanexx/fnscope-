# Goal run — built-in assistant parity (2026-12-21)

Source brief: the operator's "Stack it and go" prompt (built-in native assistant parity).
Worktree: `~/.config/superpowers/worktrees/fnscope/feature-builtin-assistant-parity`
Branch: `feature/builtin-assistant-parity` (base `main` @ `7ee1e4c`)
Reference baseline: `~/Downloads/toolmode-ab-evidence/hotel-task/ANALYSIS-hotel-task.md`
(OpenCode MCP arm and OpenCode CLI arm on the same hospitality task).

## 1. Goal contract

- **Outcome:** fnscope's built-in native assistant completes the full hospitality task
  reliably (including the live Blueprint diagram view) and matches or beats OpenCode's
  harness on smoothness, recovery, step efficiency and total tokens processed, with honest
  token accounting, intact permissions and clean cancellation.
- **Evidence:** exact command outputs; raw provider HTTP `usage` captures; `usage_json`;
  DB event traces; screenshots under `.reports/builtin-assistant-parity/`; a side-by-side
  `ANALYSIS` file next to (never overwriting) the existing one; 2 consecutive clean fresh
  runs on the top branch + 1 non-hospitality smoke test; full workspace/surface gates.
- **Scope in:** `crates/fnscope-agent/`, `crates/fnscope-server/src/agent/`, built-in
  dispatch/streaming in `crates/fnscope-server/src/lib.rs`, shared tool/API bugs exposed by
  the audit (e.g. `upsertDraft` edge resets), built-in assistant UX in `ui/src/assistant/`.
- **Scope out:** removing external engines/MCP/CLI modes; incompatible `ai.json` schema
  changes; hardcoded hospitality fixtures/names; overwriting `ANALYSIS-hotel-task.md` or
  existing evidence archives; merging/publishing/moving `stable`.
- **Authority:** all reversible in-scope decisions delegated. Each decision is recorded
  below as `A-N / decision / WHY / rejected alternative`.
- **Budget:** max 5 fix waves after the Iteration 0 baseline; stop after 2 consecutive
  plateau/oscillating waves and restore the best kept branch.
- **Escalation triggers:** locked contract/API/schema change, scope expansion, destructive
  action, ethics/security/licensing conflict, or the human merge gate.

## 2. Skills loaded and routes

- `goal-stack-delivery`, `goal`, `stacked-delivery`, `recursive-improvement`: **not
  available in this environment** (declared unavailable by the harness). Closest
  documented equivalents used instead, with no invented gates:
  - `orchestrator` (loaded) for the primary/fan-out loop;
  - `execute-pack` + this goal ledger for the goal contract;
  - `feature-pipeline` for new subsystems and `surgical-change` (citing drift `D-N`) for
    concrete bugs;
  - PR stacking done manually with `gh pr create --base <stack head>` and `gh stack link`
    registration.
- Repo `AGENTS.md` (worktree copy) is the constitution. The repo has no
  `.agents/skills/goal/` directory, so the fallback is this ledger + `execute-pack`.

## 3. OpenCode reference policy

Every defect entry records: `issue -> OpenCode ref (tag/SHA + file path + symbol) ->
pattern adopted -> how fnscope's in-process native design matches or beats OpenCode`.
Upstream: `https://github.com/anomalyco/opencode`. Pinned version: recorded once the
installer/config is inspected.

## 4. Decisions register (A / WHY / SOURCE)

- **A-1 / Route: audit-first umbrella run, per-layer routes after the audit.**
  WHY: the brief demands an Iteration 0 baseline and ranked findings before edits; the
  fix waves then split into surgical-change (concrete bugs) and feature-pipeline (new
  subsystems). Rejected: opening a feature-pipeline immediately, which would lock a design
  before the baseline evidence exists.
  SOURCE: operator brief §2 and §5.
- **A-2 / Job board kept in `.reports/builtin-assistant-parity/board.md`, not
  `.orchestrator/board.md`.** WHY: `.orchestrator/board.md` is a long shared log; a run-local
  board keeps the wave record beside its evidence and avoids conflicting edits. Rejected:
  appending to the shared board mid-run.
  SOURCE: `orchestrator` skill scheduler; profile shared-locks list.
- **A-3 / Every subagent in this run uses `opencode-go/subq-savant-1.4-free#max`.**
  WHY: the operator explicitly restricted this task to SubQ Savant 1.4 Free thinking:max
  as the only agent model (2026-12-21). This intentionally overrides the profile roster's
  multi-model policy for this run; all children still get the model explicitly, never by
  inheritance. Rejected: the profile roster's DeepSeek/MiMo split (operator excluded it for
  this task).
  SOURCE: operator instruction; `orchestrator` skill roster rules; `.orchestrator/profile.md`.
- **A-4 / ai.json model is the bare `subq-savant-1.4-free`, not a provider-prefixed id.**
  WHY (recorded blocker, then fix): the built-in engine sends `ai.json`'s model verbatim to the
  configured OpenCode endpoint. With `opencode/subq-savant-1.4-free` (the saved default) the
  provider answered HTTP 400 "isn't included in OpenCode Go"; `opencode-go/...` was rejected the
  same way. A direct probe with the same base URL, key and fnscope headers showed the bare id
  returns HTTP 200 (and `deepseek-v4.1-flash` behaves identically). This is also a product
  finding: the AI settings model picker can save an id the endpoint rejects.
  Rejected: changing the base URL or the model (the operator locked SubQ; the endpoint and key
  are the user's existing working setup).
  SOURCE: live smoke turns + direct endpoint probe, 2026-12-21.
  NOTE: the key itself was never printed; all probes masked it.
- **A-5 / Wave 1 restores a bounded continuation nudge (no answer rewrite).**
  WHY: the baseline run sealed `final` after creating only 4 schemas while its task list still had
  open items. PR #41 added an unfinished-task nudge, PR #49 removed it and the contract records
  "an open task never changes a final reply". The measured cost of that rule is a wasted turn, so
  this run reintroduces the smallest reversible half - at most two nudges - and keeps PR #49's
  intent by never rewriting the model's answer. Rejected: keeping the never-block rule (baseline
  fails), unbounded nudging (loop risk), and rewriting the answer with an "unfinished" clause
  (the exact behavior #49 removed).
  SOURCE: baseline-run-1 evidence; `docs/contract/rust-api.md` §35/§37 updated in the same commit.
- **A-6 / Reviewer and critics cannot use a different model from the implementer in this run.**
  WHY: the operator restricted the whole task to SubQ Savant 1.4 Free. The orchestrator skill's
  "reviewer and critic use different models" rule is therefore recorded as an explicit,
  operator-authorized deviation; separation still comes from fresh read-only sessions with
  independent briefs and runtime probes. Rejected: silently using another model.
  SOURCE: operator instruction; `orchestrator` skill roster rules.
- **A-7 / Thought rows are settled implicitly, and the retry path closes its thought explicitly.**
  WHY (operator addendum, 2026-12-21): mid-turn screenshots show several earlier `Thought` rows
  still spinning while later steps run. Root cause is twofold: a retried empty provider reply
  continued the loop without a `ThoughtCompleted` frame, and the reducer only settles rows when
  the scope seals, so an orphan stayed active for the whole turn. Fix: the reducer closes every
  working row except the newest one after every event list, and the controller emits
  `ThoughtCompleted` before the retry. Rejected: a CSS-only hide of the spinner (leaves the
  lifecycle wrong) and closing only at `ScopeSealed` (the exact bug observed).
  SOURCE: attached screenshots; `agentEvents.ts` reducer; `controller/mod.rs` retry path.
- **A-8 / Live thought rows stay at their step: transient `ThoughtDelta` frames are not seq-sorted into the durable list, and duplicate `ThoughtStarted` frames no-op.**
  WHY: `ThoughtDelta` carries `seq: 0`; the 1.5 s refresh `mergeEventLists` sorted all events by
  seq and hoisted active deltas above step one, while a later persisted `ThoughtStarted` pushed a
  second row with the same `thought-N` key. `4aa332c` keeps transient deltas at the live edge,
  drops them once completed, and no-ops duplicate starts; settled empty thought rows are dropped.
  Rejected: CSS hiding of hoisted rows (leaves wrong ordering and duplicate React keys), and the
  earlier empty-row filter alone (does not remove the hoisted rows carrying streamed detail).
  SOURCE: hotel-7 event replay (`sim-live.mjs`) and browser check; UI tests 195 green.
- **A-9 / The latest task list is pinned above the composer, foldable to its summary line and dismissible to a tiny reopen chip.**
  WHY: operator asked for a scrollable task panel sticking above the composer so progress is
  visible without scrolling back; operator then required it to fold/close. `latestTasks(turns)`
  reads the newest task list across the conversation; `b3e6554` pins it, `7a8e649` adds
  fold/close/reopen controls.
  Rejected: keeping tasks only inside the scrolling thread (original complaint) and a permanently
  open panel (operator rejection).
  SOURCE: operator attachments/instructions, browser probe of expanded/folded/closed states.
- **A-10 / W7 follow-up trade-offs kept explicit: env override for the output ceiling, and W7 only fixes provider-wire + thought-row UX.**
  WHY: the operator's gateway accepts 32k, but critic 1 correctly found a flat 32k can exceed a
  different model's limit; `5f4bb78` exposes `FNSCOPE_MAX_OUTPUT_TOKENS` so the operator can bound
  it now without touching contract/catalog. Rejected: widening this wave into model-catalog
  output-limit discovery (contract/schema-adjacent; queued). Inherited P1s (shell wrappers,
  terminal.send rule, MCP bridge AllowAll, Stop/cancel) and W7 P2s stay open in the critic
  reports rather than being silently folded into this wave.
  SOURCE: `.reports/builtin-assistant-parity/critic-w7-{harness,accounting,runtime-ux}.md`.

- **A-11 / Native OpenAI message replay is implemented as an opt-in evaluation path (`FNSCOPE_NATIVE_MESSAGES=1`), not default on yet.**
  WHY: a fresh A/B hospitality run on the same model (default 37,090 reasoning / 11.16 s median /
  501.6 s vs native 18,289 reasoning / 7.63 s median / 417.4 s) shows a real reasoning/latency
  win, but both arms hit the 24-step cap due the separate Scout 3 comment-stub codegen repair
  loop, and native sent 464k total tokens vs 400k (more cached prompt). Flipping the default now
  would ship an unproven completion path; keep the opt-in toggle and re-run after Scout 3/2.
  Rejected: implementing native replay without a toggle (loses the verified legacy fallback), and
  not measuring it (leaves Scout 1 item 4 unresolved).
  SOURCE: `hotel-scout1-default` (session `as_000000000000000018f3843c894045230000`) and
  `hotel-scout1-native` (session `as_000000000000000018f384c304e8eef90000`), logs
  `server-4313-scout1-default.log` / `server-4314-scout1-native.log`, traces 26 rows each.

## 4b. Operator addenda

- 2026-12-21: thought-spinner lifecycle bug (A-7) folded into the streaming/UI layer.
- 2026-12-22: live thought-row stacking bug (A-8) and pinned task panel with fold/close (A-9).

## 5. Iteration 0 baseline

Baseline hospitality run (built-in engine, `subq-savant-1.4-free`, thinking max): **INCOMPLETE**.
5 steps, 8 tool calls (4 schemas only), 48,679 uncached input, 37,120 cache read, 8,290 output,
5,853 reasoning, 56,969 total, 71.1 s wall, 11,051 observation chars. Sealed `final` with open
tasks. Full evidence: `.reports/builtin-assistant-parity/baseline-run-1.md`.

Blocker found and fixed before the run (A-4): `ai.json` model id had a provider prefix the
endpoint rejects (HTTP 400); the bare id works.

Audit reports (four independent read-only scouts, SubQ #max):
`.reports/builtin-assistant-parity/scout-{token-accounting,tool-loop,context-compaction,streaming-ux}.md`.
OpenCode v1.19.5 reference mapping: `.reports/builtin-assistant-parity/ref-opencode-loop.md`.

Ranked highlights feeding the waves:
- P0: streamed turns do not ask for usage; UI double counts reasoning into output and does not
  subtract cached from input; prompt budget is a guess the ReAct loop ignores.
- P1: no provider retry/backoff; built-in engine gets no shared native guidance; cache-hostile
  system prefix; malformed tool JSON silently becomes `{}`; `upsertDraft` drops edges unless
  resent; shell denylist bypassable; plan mode allows live invoke and `task` build child;
  Stop is not cancel-aware during approvals.
- P2: spill paths lost on transcript clipping; subagents:false despite a real `task` tool;
  truncated outputs without flags; sealed scopes render interrupted work as done.

## 6. Wave table

| Wave | Branch | State | Evidence |
|---|---|---|---|
| W1 | `feature/builtin-assistant-parity` | done (commit `3af973e`, PR #70): bounded continuation nudge | live re-run: 5 -> 18 steps, 8 -> 35 calls, sealed `error` on an empty provider reply |
| W2 | `feature/builtin-parity-thought-lifecycle` | done (`3c51501`, PR #71): thought-row lifecycle (A-7) | 190 UI tests, live invariant probe; screenshot on the top verification run |
| W3 | `feature/builtin-parity-usage-stream` | done (`126ac8a`, PR #73): streamed usage frames + disjoint buckets | 49 assistant tests, 190 UI tests, D-64 resolved |
| W4 | `feature/builtin-parity-provider-retry` | done (`e3ed637`, PR #74): provider backoff + empty-reply retries | 32 controller / 50 assistant tests |
| W5 | `feature/builtin-parity-permission-hardening` | done (`7d03aa1`, PR #75): destructive-shell guard + plan-mode isolation | 4 agent / 9 server permission tests |
| W6 | `feature/builtin-parity-turn-state` | done (`baa7a81`, `76ecc32`, PR #76): critic closure (turn status, guard bypasses, bucket merge) | 191 UI / 50 assistant / 32 controller / 9 server tests; final live run completed |
| W7 | `feature/builtin-parity-provider-wire` | done (`d9ba873`, `0de8a02`, `7afea49`, `5f4bb78`, `4aa332c`, `b3e6554`, `7a8e649`, PR #77): provider wire parity + live thought-row fix + pinned foldable task panel | 53 assistant tests / 195 UI tests; hotel-10: 14 steps, 44 calls, 229,350 total, 362.3 s, 0 empty retries; hotel-7 log 24 stream lines, 0 fallbacks |

## 7. Open risks / gaps

- Single model per run (A-6) weakens reviewer/critic independence; mitigated by read-only probes.
- The live hospitality comparison is one run per arm (baseline) so magnitudes are noise-prone.
- The OpenCode reference checkout was cloned from the operator-supplied upstream URL at the latest
  main; the pinned v1.19.5 tag is checked for the loop mapping.
- W7 critics: flat 32k output ceiling can exceed a non-operator model's limit (env override
  `FNSCOPE_MAX_OUTPUT_TOKENS` added; catalog-limit clamp still open); variant-less temperature,
  unvalidated `reasoning_effort`, coarse stream fallback/no global cap, and failed-stream usage
  remain as recorded P2s. Inherited P1s (shell guard wrappers, `terminal.send` rule, MCP bridge
  `AllowAll`, Stop/cancel behavior) remain queued for W10/W11.
- W7 target misses at locked `thinking: max`: hotel-10 reasoning 24,522 (target ~9,500), median
  thought 13.38 s (target ~7.2 s), wall 362.3 s (target <= 329 s); total tokens 229,350 beat
  the <= 771,737 ceiling and empty-reply retries were 0. Lowering effort is the operator's call.

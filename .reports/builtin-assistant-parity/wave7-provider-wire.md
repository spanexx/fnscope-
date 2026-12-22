# Wave 7 - provider wire parity (Scout 1)

Branch: `feature/builtin-parity-provider-wire` (stacked on Wave 6) · Source:
`.reports/builtin-assistant-parity/diag/scout-1-transport.md`. Contract §50 updated.

## Root causes

1. `MAX_ANSWER_TOKENS = 4096`: reasoning tokens count against it, so a reasoning-heavy
   step could burn the whole budget and return an empty completion (`finish_reason: length`);
   the controller then retried it 1-4 times (72-91 s each).
2. The saved `thinking` variant was persisted but never sent to the provider; `temperature: 0.2`
   was always sent.
3. `timeout_global(120s)` bounded the whole request, including a healthy slow reasoning stream.
4. A failed stream silently re-sent the entire request as non-streaming (double cost/latency).
5. `Callable now` sat before the fixed instruction block, so `tools.discover` churned the prompt
   suffix that prefix caching depends on.

## Changes (`crates/fnscope-server/src/assistant.rs`, `agent/model.rs`, `lib.rs`)

- Output ceiling is 32k tokens.
- `with_thinking`: the saved variant becomes `reasoning_effort`; `temperature` is omitted when
  an effort is set. OpenCode reference: `provider/transform.ts` `temperature()` returns
  `undefined` for these models and variants map to `reasoningEffort` (max -> "max").
- ureq agent: connect 10 s, resolve 10 s, per-read 300 s; no global cap.
- Stream fallback only when zero fragments were emitted and the failure is not an empty
  answer; it is logged.
- An empty stream reports `finish_reason` plus completion/reasoning tokens, and every stream
  logs one `assistant stream: finish_reason=... completion_tokens=... reasoning_tokens=...`
  line to the retained server log.
- `Callable now` moved after the fixed instruction paragraph.
- Native `system`/`assistant`/`tool` message replay: evaluated but not adopted this wave; it
  changes the `AgentModel` seam (`prompt()` returns one flattened string), so it is queued as
  its own layer with the scout's 983 vs 477 reasoning-tokens/step evidence.

## Verification - one fresh hospitality run (`hotel-6`), logs retained

Result: **completed** (live book/check-in/check-out test passed, Blueprint diagram view opened),
sealed `final`.

| Metric | This run | Previous stack-top | Target |
| --- | ---: | ---: | ---: |
| Steps | 23 | 24 | - |
| Tool calls | 55 | 38 | - |
| Uncached input | 51,394 | 27,324 | - |
| Cache read | 398,720 | 335,104 | - |
| Output | 11,451 | 7,903 | - |
| Reasoning | 27,153 | 23,591 | ~9,500 |
| Total tokens | 488,718 | 393,922 | <= 771,737 |
| Wall time | 473.3 s | 508.6 s | <= 329 s |
| Median thought | 19.11 s | 16.0 s | ~7.2 s |
| Empty-reply retries | **0** | 1 | 0 |
| W4 provider retries / stream fallbacks | 0 / 0 observed | 0 observed | 0 |

Honest reading: the truncation fix eliminated empty replies, and the turn sealed `final` in
473 s. Reasoning did not fall: `reasoning_effort: max` is now actually delivered, and at max
effort the model reasons more (27.2k). The 9.5k / 7.2 s targets need a lower thinking effort,
which the operator locked to max - recorded as a trade-off, not a regression.

## Follow-up fixes after the operator and critic pass

- `5f4bb78` adds `FNSCOPE_MAX_OUTPUT_TOKENS` (`parse_output_limit` / `max_answer_tokens()`) so
  an operator on a smaller-limit gateway can lower the 32k ceiling without a rebuild.
- `4aa332c` fixes the live thought-row bug (operator: empty/"Thought" rows stack at the top):
  `ThoughtDelta` frames carry `seq: 0`, so the periodic 1.5 s `mergeKnownScopes` refresh sorted
  them above every durable step. `mergeEventLists` now keeps transient deltas at the live edge,
  drops a delta once its `ThoughtCompleted` (or matching durable `ThoughtStarted`) is present,
  and `scopeEventSteps` no-ops a duplicate `ThoughtStarted` instead of pushing a second empty
  row. Settled thought rows with no summary/detail are dropped. Regression tests simulate live
  deltas plus refresh (`live thought deltas stay at the active step...`, `a duplicate
  ThoughtStarted frame never adds an empty thought row`; UI suite 195 tests green).
- `b3e6554` pins the latest task list above the composer (`latestTasks(turns)` reads the newest
  task list across the conversation, not just the last turn), scrollable inside a compact panel;
  operator requested this so progress does not require scrolling the thread.
- `7a8e649` lets that panel fold to a one-line summary (`Tasks x/y · active task`) and close to
  a tiny `Tasks x/y` chip that reopens it; expanded/folded/closed states were exercised live in
  the browser while `hotel-10` was running.

## Critic pass (SubQ #max, read-only)

Reports: `.reports/builtin-assistant-parity/critic-w7-{harness,accounting,runtime-ux}.md`.
No P0; usage accounting reconciles exactly (51,394 + 398,720 + 11,451 + 27,153 = 488,718);
`reasoning_effort` reaches all three bodies with `temperature` omitted. Disposition:

- P1 open risk: flat 32k `max_tokens` ignores a model's own output limit (e.g. fresh-install
  `gpt-4o-mini`, limit 16,384, rejects above it). Mitigated here by `5f4bb78`'s env override
  for the operator's gateway; a catalog-limit clamp is still open for non-operator installs.
- P2 provider wire: variant-less bodies still send `temperature: 0.2`; raw saved
  `reasoning_effort` is unvalidated; early stream read/error frames skip the per-stream log;
  stream fallback guard is coarse (up to 8 provider attempts) and there is no global per-call
  cap; usage from a failed stream is not added to turn totals; pre-existing `max_tokens` field
  name for OpenAI reasoning models. Logged as trade-offs, not hidden.
- Inherited P1s (not introduced by W7, queued for W10/W11): `destructive_shell` wrappers,
  `terminal.send` tool-wide remembered rule, MCP/HTTP bridge `AllowAll` in plan mode; Stop
  frees the composer before the turn stops and built-in approval wait is cancel-blind.
- P2 UI items in `critic-w7-runtime-ux.md` remain queued; the thought-row hoist it observed
  is fixed by `4aa332c` above.
- Log line now exists for every successful stream call: `hotel-7` retained log
  (`/home/spanexx/parity-logs/server-4310-run2.log`) has 24 `assistant stream:` lines
  (23 `finish_reason=tool_calls`, 1 `stop`) and 0 `retrying without streaming` / empty-answer
  lines. `hotel-6` predated `7afea49`, which is why its log had none.

## Verification continued

- `hotel-7` (first run after the stream log landed): 24 steps, 45 ActionProposed / 44
  ActionStarted / 1 ActionFailed, 24 ThoughtCompleted, 20 InterimMessage, sealed `final`;
  79,055 uncached in, 395,648 cached, 11,567 out, 43,047 reasoning, 529,317 total, 635.2 s
  wall, median thought 12.59 s, 0 empty-reply retries. Log had 24 stream lines, 23 `tool_calls`
  + 1 `stop`, 0 fallback lines. This run still had the pre-`4aa332c` UI thought hoisting live
  and a session resume; it is diagnostic evidence for provider logging, not the final UX run.

- `hotel-10` final fresh run on HEAD `7a8e649` (built-in engine, `subq-savant-1.4-free`,
  `thinking: max`): **completed**, live book / check-in / check-out test passed, Blueprint
  diagram view opened, sealed `final`, tasks 6/6. Retained log
  `/home/spanexx/parity-logs/server-4310-run5.log` has 14 `assistant stream:` lines
  (13 `finish_reason=tool_calls`, 1 `stop`) and 0 retry/fallback/empty-answer lines.

  | Metric | hotel-10 | W7 target |
  | --- | ---: | ---: |
  | Steps | 14 | - |
  | Tool calls | 44 | - |
  | Uncached input | 34,252 | - |
  | Cache read | 162,688 | - |
  | Output | 7,888 | - |
  | Reasoning | 24,522 | ~9,500 |
  | Total tokens | 229,350 | <= 771,737 |
  | Wall time | 362.3 s (row 362,348 ms) | <= 329 s |
  | Median thought | 13.38 s | ~7.2 s |
  | Empty-reply retries | 0 | 0 |
  | W4 provider retries / fallbacks | 0 / 0 | 0 |

  Live UI evidence on this run: no leading `ThoughtStarted` rows at any sampled mid-run
  checkpoint (`leadingThoughtStarted=0`; at the end 63 rendered rows, 0 working rows, 10 visible
  settled `ThoughtCompleted` rows; the other 4 persisted thoughts were empty-reasoning rows
  filtered by the settled-empty rule). The pinned task panel showed 6/6 tasks outside the
  scrolling thread (panel bottom 754 px, thread bottom 624.25 px; `scrollTop=0` did not move it).
  Fold turned it into a one-line `Tasks 6/6` summary, reopening restored all 6 items, Close
  turned it into the tiny `Tasks 6/6` chip, and reopening restored the panel again.

  Honest reading: total tokens and empty retries beat the targets; reasoning (24.5k), median
  thought (13.38 s) and wall time (362 s vs 329 s) still miss because `thinking: max` was locked
  by the operator and drives long reasoning. Compared with hotel-7 (529k tokens, 635 s,
  43k reasoning) this run is much leaner and avoids the resume/duplicate-step churn.

## Final Scout 1 verification on PR #77 (`9878431` + `e257a79`)

Both fresh hospitality runs used the same model (`subq-savant-1.4-free`, `thinking: max`), fresh
project roots, retained logs and built-in `agent_traces` rows (26 rows each: `turn.start` + 24
`model.step` + `turn.finish`). Neither completed; both hit the 24-step cap because
`workspace.generateCode` still wrote comment stubs (Scout 3 fix queued) and the model then
hand-rewrote TypeScript.

| Metric | Default (`hotel-scout1-default`) | Native messages (`hotel-scout1-native`, `FNSCOPE_NATIVE_MESSAGES=1`) |
| --- | ---: | ---: |
| Seal | `step_limit` at 24 steps, tasks 5/7 | `step_limit` at 24 steps, tasks 4/6 |
| ActionProposed / Observation / ActionFailed | 45 / 38 / 7 | 34 / 31 / 3 |
| Uncached input | 47,573 | 63,809 |
| Cache read | 302,720 | 373,248 |
| Output | 12,565 | 8,682 |
| Reasoning | 37,090 | **18,289** (-50.7%) |
| Total tokens | 399,948 | 464,028 (+16.0%) |
| Wall time (row) | 501,588 ms | **417,434 ms** (-16.8%) |
| Median thought | 11.16 s | **7.63 s** (-31.6%) |
| Empty-reply retries | 0 | 0 |
| W4 provider retries / fallbacks | 0 / 0 | 0 / 0 |
| Stream lines | 24, all `tool_calls`, outcome=ok | 24, all `tool_calls`, outcome=ok |

Reading: the native replay path is accepted by the gateway and materially cuts reasoning and
latency (reasoning 37.1k -> 18.3k, median 11.16 s -> 7.63 s) but sends more cached prompt
tokens and both arms were capped by the known stub-codegen repair loop. Keep native replay
opt-in (`FNSCOPE_NATIVE_MESSAGES=1`) until the Scout 3 codegen/validation fixes land and a
completion run confirms it. Earlier `hotel-10` on `7a8e649` completed in 14 steps / 229,350
tokens / 362.3 s / 0 retries (default), which remains the completion evidence before the
no-temperature and trace changes. Tracer/logging findings: every successful stream call logs
one `assistant stream:` line with `finish_reason`, completion and reasoning tokens; every
`model.step` trace row carries finishReason/completion/reasoning/duration.

## Gate

- `cargo test -p fnscope-server --lib -- assistant`: both W7 tests plus the env-ceiling test
  (suite green); `cargo fmt --all -- --check`: OK. Earlier W7 gate: 52 assistant tests,
  `cargo test -p fnscope-server --lib` 373 passed before the log-line follow-up.
- UI: `bash ui/build.sh`, `npm run check` -> `UI_CHECK_OK (180 source files)`, `npm test` ->
  **195 pass / 0 fail** (new tests: live thought-delta refresh ordering, duplicate
  `ThoughtStarted` no-op, settled empty thought filter, latest task list, etc.).
- `bash scripts/check-culture.sh`: `CULTURE_OK`.
- Package batch gate for the crates untouched by this branch
  (`test-batch-w7.log`): recorded with the stack push.

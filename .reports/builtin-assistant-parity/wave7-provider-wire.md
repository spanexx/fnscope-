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

## Gate

- `cargo test -p fnscope-server --lib -- assistant`: 52 passed (two new tests:
  `reasoning_effort_replaces_temperature_when_a_thinking_variant_is_saved`,
  `an_empty_stream_reports_finish_reason_and_reasoning_tokens`).
- `cargo test -p fnscope-server --lib`: 373 passed before the log-line follow-up.
- `cargo fmt --all -- --check`: OK. `bash scripts/check-culture.sh`: `CULTURE_OK`.
- Package batch gate for the crates untouched by this branch
  (`test-batch-w7.log`): recorded with the stack push.

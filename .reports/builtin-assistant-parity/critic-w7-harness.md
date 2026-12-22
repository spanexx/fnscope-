# Critic 1 - Wave 7 harness and OpenCode parity review

Worktree: `feature-builtin-assistant-parity` · branch `feature/builtin-parity-provider-wire` · HEAD `7afea49`.
Read-only: no fnscope source edited, nothing committed. Rust gates were not run (AGENTS.md: agents never run
cargo in a shared worktree; the orchestrator runs them). Proof by reading plus one pure-computation probe.
Scale: P0 = breaks the shipped default or the tested deployment; P1 = real regression to fix before merge;
P2 = parity/diagnostic gap or trade-off to record.

## Verdict

All six changes are in HEAD and agree with each other. No P0 in the tested deployment. One P1 output-limit
risk for models with a small completion limit (including the shipped default), and several P2 gaps.

## P0

- None. The hotel run's gateway model accepted the 32k ceiling, the timeouts, and `reasoning_effort: max`.

## P1

1. **Flat 32k `max_tokens` ignores the model's output limit** - `crates/fnscope-server/src/assistant.rs:1133`
   (`MAX_ANSWER_TOKENS = 32_000`) is sent unchanged by the plain body (`:1472`), tools body (`:1529`) and
   stream body (`:1729`). OpenCode sends `min(model.limit.output, 32000)` (`transform.ts:1481-1483`).
   The shipped default is `gpt-4o-mini` (`crates/fnscope-server/src/ai_settings.rs:20`), whose completion
   limit is 16,384; OpenAI rejects `max_tokens` above the model limit with a 400. No model limit is
   available anywhere in `AiSettings` or the catalog (`agent/curated.rs` parses no `limit.output`), so a
   fresh install would fail every assistant request. The hotel run did not exercise this because its
   gateway model has a large limit. Fix: carry the selected model's output limit and clamp; if the
   provider turns out to clamp rather than reject, downgrade to P2.

## P2

2. **Temperature parity holds only when a variant is saved** - `assistant.rs:1344-1349`: with
   `thinking` empty the body still gets `temperature: 0.2`. OpenCode's `temperature()` returns
   `undefined` for `subq-savant-1.4-free` (`transform.ts:530-547`), so OpenCode sends no temperature in
   either case. The deployed `ai.json` has `thinking: "max"`, so the running config matches; a fresh or
   variant-less config does not.
3. **`reasoning_effort` is the raw saved token, unchecked** - `assistant.rs:1334-1349` + `lib.rs:207`.
   The UI clears a variant when the model does not advertise it (`ui/src/assistant/session.ts:60-67`),
   but a PUT without `thinking` preserves the old value (`ai_settings.rs:543-573`), so a stale or
   hand-edited `ai.json` can send `reasoning_effort` to a non-reasoning model (400). No validation at
   request time.
4. **The stream log is not once per stream** - the log at `assistant.rs:2025-2040` is skipped by the
   early read-error return (`:1943`) and the provider error-frame return (`:1963`), and never runs for a
   non-2xx response. A gateway that ignores `stream` logs `finish_reason=unknown ... 0` before the JSON
   usage is parsed (`:2041-2048`). Diagnostic-only, but the wave claim "every stream logs one line" is
   not literally true.
5. **Fallback guard is coarse** - `assistant.rs:1592`: zero fragments plus a non-empty-answer error
   falls back. A transport/5xx failure before the first byte is indistinguishable from "gateway rejects
   stream", so the request is re-sent after `send_chat` already made 4 attempts (up to 8 provider
   attempts). Conversely, an empty stream never falls back now, so a gateway with a broken stream but a
   working non-stream reply fails after 1 + 3 empty retries instead of recovering - intended by the
   design, but a behaviour change worth recording.
6. **No total or per-call budget** - `assistant.rs:1313-1320` sets only connect 10 s, resolve 10 s,
   per-read 300 s. `per_read` restarts on every transport read, so a wedged stream that trickles bytes
   (or SSE keep-alives) can run unbounded, and the send-request/send-body phases have no cap. 300 s idle
   is ~3-4x the worst observed step (74.7 s) and safe for normal reasoning, but a >5 min silent stretch
   at max effort still fails. A large per-call cap would bound it without re-introducing the 120 s bug.
7. **Usage from a failed stream is dropped** - `read_chat_stream` merges frames into a local `usage`,
   but `record_stream_usage` runs only on `Ok` (`assistant.rs:1711-1712`). An empty-answer stream reports
   its tokens in the error/log but not in `last_usage` or turn usage; the retry then overwrites. No
   double count: `FenceModel::record_usage` runs only after `Ok` (`agent/model.rs:58-67`, `:90`, `:115`).
8. **Pre-existing, not this wave**: OpenAI reasoning models reject `max_tokens` in favour of
   `max_completion_tokens`; the 32k change keeps the old field name.

## Confirmed by reading / probe

- **reasoning_effort vs temperature**: `apply_model_options` is called on all three chat bodies
  (`assistant.rs:1474`, `:1531`, `:1702`) and always sets exactly one of the two fields - never both,
  never neither. `chat_stream_body` no longer sets temperature (`:1726-1732`).
- **No 4096 output cap remains**: all three bodies use `MAX_ANSWER_TOKENS`. The other 4096s are a test
  fixture (`:2619`) and a byte buffer (`agent/opencode.rs:2924`).
- **Timeouts**: one `ureq::Agent` (`assistant.rs:1264`, built `:1313-1328`) serves all three call sites via
  `send_chat` (`:1632-1644`); `timeout_global` is gone from `assistant.rs`. The remaining 120 s values are
  unrelated (`fnscope-cli/src/active_server.rs:297` health probe, `runner/rust.rs:129` compile budget).
  ureq applies `per_read` to every transport read including the response-header wait
  (`ureq-3.5.2/src/unversioned/transport/tcp.rs:320`), so TTFB is bounded at 300 s per read.
- **Fallback proof by cases** (probe below): 2 fragments + read error -> no fallback; 0 fragments +
  "empty answer" -> no fallback; 0 fragments + stream/transport/non-JSON error -> fallback; Ok -> none.
- **Empty-stream retry**: the error keeps the `"empty answer"` substring (`assistant.rs:2086`) that the
  controller retries on (`fnscope-agent/src/controller/mod.rs:222`, max 3 at `:707`) and adds
  `finish_reason` plus completion/reasoning tokens.
- **`Callable now` move**: `agent/model.rs:213` now places it after the fixed instruction paragraph.
  `capabilities` is `ToolRegistry::specs()`, which returns every entry regardless of visibility
  (`fnscope-agent/src/tool.rs:400-405`); discovery only flips `visible` (`:408-414`). The directory and
  instruction bytes are therefore stable and only `active` changes. It still sits before the transcript,
  so discovery invalidates the conversation after it; moving it to the very end would preserve more.

## Probe

Pure-JS port of `openai_usage` + `merge_frame_usage` (`assistant.rs:1859-1927`) fed a full first frame
then one-field frames (total-only, completion-only, prompt-only, reasoning-only, then prompt+cached):
raw prompt/completion, reasoning and cached never decreased (`mergeRegressions: []`); only the derived
`output_tokens` re-balanced 60 -> 30 when reasoning rose for the same raw completion, which is expected
for disjoint buckets. The same probe evaluated the fallback guard for the seven cases above; all matched
(`guardFailures: []`). It is a faithful port, not the compiled crate, because cargo was not run here.

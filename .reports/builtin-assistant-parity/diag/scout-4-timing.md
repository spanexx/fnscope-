# Scout 4 - live timing breakdown + raw provider baseline

Worktree `feature-builtin-assistant-parity` · read-only · 2026-12-21
Sources: `fnscope.db` session `as_000000000000000018f330fd74599da10000`, scope `s2`
(`assistant_messages.seq=2`, `duration_ms=508559`), raw provider probe, MCP-arm session JSON.
`/tmp/builtin-parity/server-4310.log` and `agent_traces` rows for this session were **not
available** (tmp cleaned; zero trace rows) - no log cross-check was possible.

## 1. Wall-time budget (sums to the recorded 508,559 ms = 509 s)

| Category | Count | Total ms | Avg ms | % |
| --- | ---: | ---: | ---: | ---: |
| Provider connect/TLS (probe est., 1 handshake) | 1 | 292 | 292 | 0.06 |
| TTFB wait (probe est., tiny prompt) | 24 | 8,448 | 352 | 1.66 |
| Streaming generation (residual) | 24 | 425,015 | 17,709 | 83.58 |
| W4 retries + backoff sleeps | 0 observed | 0 | 0 | 0.00 |
| Empty-reply retries | 1 | 72,240 | 72,240 | 14.21 |
| Tool execution excluding rescans | 38 | 1,994 | 52 | 0.39 |
| Rescans + SQLite | 13 inval. | n/m | n/m | n/m |
| Event persistence/SSE/prompt assembly/permission | 235 ev. | 456 | 1.9 | 0.09 |
| Unexplained dead time | 21 gaps | 114 | 5 | 0.02 |
| **Total** | | **508,559** | | **100** |

How the split was made:
- Thought spans (`ThoughtStarted` -> `ThoughtCompleted`) = 505,995 ms, 99.5 % of the run.
  `ThoughtStarted` is emitted before the request is built (`controller/mod.rs:193`), so a
  span contains prompt assembly + connect + TTFB + generation.
- Connect and TTFB are probe-derived estimates (section 3), not measured per step; the
  generation row is the remainder and absorbs any probe error. With no connection reuse the
  connect row would be 24 x 292 = 7,008 ms and generation 418,299 ms.
- Empty-reply row is step 19 (72,240 ms, `fullText` empty, summary "provider returned an
  empty reply; retrying once"); it is carved out of the thought sum. The retry (step 20,
  35,833 ms) succeeded and is counted as generation.
- W4 retries: no retry evidence exists in the events and the server log is gone, so 0 is
  "not observed", not "proven absent". Backoff sleeps would hide inside a thought span.
- Tool row uses `ActionStarted` -> `Observation` wall time (1,994 ms); the 38
  `Observation.payload.durationMs` values sum to 1,880 ms.
- Rescans: 13 `WorkspaceInvalidated` events; their cost is async and not recorded in any
  event, so it is not separable (it can only sit inside the generation wait or the 456 ms).
- Persistence row = 508,559 - 505,995 - 1,994 - 114; includes 128 ms action dispatch
  (`ActionProposed` -> `ActionStarted`), 235 event gaps and the 55 ms span/duration delta.
- Dead time = last `Observation` -> next `ThoughtStarted`: 114 ms over 21 gaps, max 16.2 ms.
  The loop is never idle waiting for the UI or the user.

## 2. Steps and tools

24 steps (`maxSteps=24`, scope sealed `step_limit`), 24 model calls, 38 actions.
Thought: sum 505,995 · mean 21,083 · median 15,969 · min 2,861 · max 74,693 ms.

| Top 10 slowest steps | ms | % of run |
| --- | ---: | ---: |
| 14 - inspect each draft after repeat-call block | 74,693 | 14.7 |
| 19 - empty reply (retry) | 72,240 | 14.2 |
| 20 - retry succeeds | 35,833 | 7.0 |
| 17 - pre-write dir check | 35,812 | 7.0 |
| 7 - schemas done, start drafts | 32,882 | 6.5 |
| 6 - Invoice schema | 30,493 | 6.0 |
| 23 - controller scan | 28,844 | 5.7 |
| 15 - todo + HotelController draft | 27,826 | 5.5 |
| 21 - read controller | 23,342 | 4.6 |
| 18 - generate code | 18,365 | 3.6 |

Top 10 steps = 380,330 ms = 74.8 % of the run. Steps 14 + 19 alone = 28.9 %.

Tools (38 calls, 1,994 ms wall): Invoke `hotel-controller-book-stay` 1,551 · Write
`HotelController.ts` 166 · Screen `app.navigate` 91 · Generate 2 x 19 · Blueprint 12 x 50 ·
all others (Run, Discover, Read, Search, List) <= 1 ms each. The top 3 calls are 90.7 % of
tool time; tool execution is 0.4 % of the run.

## 3. Raw provider baseline probe

One request (limit was 2), WSL Debian, no proxy env vars. Endpoint `https://opencode.ai/inference/go/openai/v1/chat/completions`,
model `subq-savant-1.4-free`, headers `Authorization`, `Content-Type`, `User-Agent:
fnscope/0.19.0`, `x-opencode-session: as_...scout4probe0000`. Prompt "Reply with the single
word: ok", `stream: true`, `stream_options.include_usage`; apiKey never printed.

| Phase | ms |
| --- | ---: |
| DNS (`opencode.ai` -> 104.18.10.66) | 34.1 |
| TCP connect :443 | 138.5 |
| TLS 1.3 handshake | 119.4 |
| Connect subtotal | 292.0 |
| TTFB, first response byte (after send) | 352.4 |
| First SSE `data:` frame | 352.5 |
| Total, request -> last byte | 1,353 |
| Stream tail after TTFB | 1,001 |

HTTP 200, 5 SSE events, `finish_reason: stop`, text `ok`. Usage frame: `prompt_tokens 107`,
`completion_tokens 3`, `total_tokens 110`, `cached_tokens 0`, `reasoning_tokens 0`,
`cost 0`, billing source `go`.
Implication: connect + TTFB is ~0.64 s per call at most on a warm network -> ~15.4 s over
24 calls (3.0 %). The other ~491 s of thought time is prefill + generation, not transport.
TTFB on the real 27k-input (14k cached) prompts is likely higher than this tiny-prompt floor.

## 4. Cross-check against the OpenCode MCP arm

`hotel-task/mcp/opencode-session.json` (`~/Downloads` on Windows; copied to /tmp for parsing).

| Metric | Built-in (509 s run) | OpenCode MCP arm |
| --- | ---: | ---: |
| Session span | 508.5 s | 321.9 s |
| Model calls | 24 | 20 |
| Model time | 506.0 s (99.5 %) | 320.5 s (99.6 %) |
| Median / mean / max call | 16.0 / 21.1 / 74.7 s | 7.2 / 16.0 / 95.0 s |
| Tool time (39/38 calls) | 2.0 s | 14.6 s |
| Generated tokens (output+reasoning) | 31,494 | 18,824 |
| ms per generated token | 16.1 | 17.0 |

Both arms are model-bound at the same effective throughput (~58-62 tok/s); the built-in run
spent 187 s more because it generated 1.67x more tokens per call (1,312 vs 941), not because
of harness overhead. MCP tool calls are slower per call (14.6 s, e.g. invokeFn 2.3 s) but
still negligible next to model time.

## 5. Reading

1. 83.6 % is genuine streaming generation; 14.2 % is one empty provider reply; transport,
   tools, rescans, persistence and dead time together are < 2 %.
2. The lever is token volume per step (reasoning + output), not the loop, the headers or
   SQLite. Steps 14 and 19 are the only outliers worth chasing.
3. W4 backoff and rescan cost cannot be confirmed without the server log; re-run with the
   log retained if those two rows must be exact.

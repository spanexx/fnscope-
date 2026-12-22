# Scout 1 - Provider transport, client lifecycle, request parity

Worktree: `feature-builtin-assistant-parity` (read-only job; no source edits, no commits).
Date: 2026-12-21. Command lane: WSL Debian.
Evidence: `~/.../fnscope.db` (session `as_...da10000`, scope `s2`), OpenCode MCP arm under
`C:\Users\shuga\Downloads\toolmode-ab-evidence\hotel-task\mcp`, `~/opencode-ref` @ v1.19.5 (`810c0eba1a`).

**Missing evidence:** `/tmp/builtin-parity/server-4310.log` and `test-workspace-4.log` no longer exist
in WSL (`/tmp` was cleared); no copy found on disk. W4 retry counts per request are therefore
unverifiable; the DB events are the surviving record. The MCP arm archive reports OpenCode **1.18.29**,
not v1.19.5, so ref line references are a proxy for that arm.

## Headline

- The HTTP client is built **once** and shared; it is never recreated per step or per request.
- Transport is not the bottleneck: in the final run **505,995 ms of 508,559 ms (99.5%) is model wait**;
  tool execution and bookkeeping are 2,564 ms. Median step 16.96 s, max 74.69 s.
- The only observable retry in the final run is one **empty-reply retry costing 72.24 s (14.2% of wall)**.
- Per-step model latency is ~2x the MCP arm (median 16.96 s vs 7.16 s), with ~2x reasoning tokens per
  step (983 vs 477); the prompt is smaller per step. This points at reasoning behaviour, not transport.
- Request parity gaps that can drive reasoning: no `reasoning_effort`/thinking parameter is ever sent,
  `max_tokens` is 4096, and the loop conversation is flattened into one user message instead of native
  assistant/tool messages.

## Findings

| Area | file:line | Measured / observed | Impact on latency | Confidence |
|---|---|---|---|---|
| Client ownership | crates/fnscope-server/src/assistant.rs:1282-1318 | `OpenAiAssistant` holds one `ureq::Agent` (1257), built in `from_provider` at 1306-1317 | none; pool amortised | high |
| Client construction site | crates/fnscope-server/src/lib.rs:199-220 | `load_ai_runtime` builds the backend once at server start (`from_provider` at 202), stores `Arc<dyn AssistantBackend>` (140, 207) | none per request | high |
| Client re-creation | crates/fnscope-server/src/lib.rs:2840-2851, 2770, 2779 | only on AI settings save/delete (`reload_ai`); per-request path clones the Arc at 3003 and 3506 | rare; new pool + new session id | high |
| Per-request sharing | crates/fnscope-server/src/lib.rs:2987-3013, 3500-3520 | one backend clone per HTTP request, moved into `spawn_blocking`; turns can overlap | no serialisation | high |
| Pool / keep-alive | Cargo.toml:50 + ureq-3.5.2/src/config.rs:1088-1090 | defaults: 10 idle conns, 3 per host, idle age 15 s; HTTP/1.1 keep-alive | reuses conn within a run; new TLS after >15 s idle (e.g. long terminal tool) | high |
| HTTP version | ureq-3.5.2/src/request.rs:309-310 | ureq handles only HTTP/1.1 and HTTP/1.0; no h2, no multiplexing | one connection per in-flight turn; no head-of-line sharing | high |
| Timeouts | crates/fnscope-server/src/assistant.rs:1307 | `timeout_global(120s)` is the only timeout override; covers headers + streamed body | hard 120 s cap per request; a slow step is cut, then retried/fallen back | high |
| Proxy | ureq-3.5.2/src/config.rs:1073 | `Config::default` calls `Proxy::try_from_env()`; fnscope sets no proxy, so HTTP(S)_PROXY/ALL_PROXY/NO_PROXY are still honoured | none measured; env-dependent | high |
| Compression | Cargo.toml:50 + ureq-3.5.2/src/run.rs:311-313 | gzip feature is on by default -> `Accept-Encoding: gzip`; transparent decode | negligible for SSE | medium |
| HTTP status handling | crates/fnscope-server/src/assistant.rs:1308 | `http_status_as_error(false)`; callers check status and surface provider text (1336-1353) | none | high |
| Mutexes | crates/fnscope-server/src/assistant.rs:1259, 1625-1637; crates/fnscope-server/src/agent/model.rs:31, 57-67 | only `usage` mutexes; never held across I/O | none measured; cross-turn usage race possible | high |
| W4 retry loop | crates/fnscope-server/src/assistant.rs:1576-1618; 1756-1778 | 4 attempts; retries 408/409/425/429/5xx/524 and transport errors; sleeps 0.75/1.5/3 s (cap 8 s), honours Retry-After | can add ~5.25 s + up to 4x120 s per phase on failure | high |
| Stream->body fallback | crates/fnscope-server/src/assistant.rs:1547-1565 | any stream error re-sends the same request non-streaming; reasoning then arrives as one delta (1554-1562) | doubles the request cost of every failed stream; loses live deltas | high |
| Empty-reply retry | crates/fnscope-agent/src/controller/mod.rs:217-257, 707 | up to 3 retries, keyed on `error.contains("empty answer")`; injects a system message and consumes a step | measured 72.24 s wasted in final run; 334.1 s across 4 retries in the session | high |
| Task nudge | crates/fnscope-agent/src/controller/mod.rs:282-290, 704, 724-754 | up to 2 extra model calls on text-only reply with open tasks | 0 fired in s2 (no ThoughtSummary "Still unfinished") | high |
| Retry counts (final run) | DB `agent_events` s2, run 5 (06:30:29-06:38:58) | 24 steps; 1 empty retry (72,240 ms); 0 `model-step-*` failures; 0 task nudges; 40 tools proposed, 38 executed | 72 s retry = 14.2% of wall | high |
| Retry counts (all 5 runs on s2) | DB `agent_events` s2 | 66 steps; 4 empty retries (83,082/87,841/90,948/72,240 ms, all empty); seals: 2 error-empty, 1 HTTP-400, 1 final, 1 step_limit | retries alone 334 s | high |
| Wire: stream | crates/fnscope-server/src/assistant.rs:1683-1684 vs packages/llm/src/protocols/openai-chat.ts:359-360 | both `stream: true`, `stream_options.include_usage: true` | parity | high |
| Wire: max_tokens | crates/fnscope-server/src/assistant.rs:1128, 1682 vs packages/opencode/src/provider/transform.ts:1481-1483 | 4096 always vs `min(model.limit.output, 32000)` | built-in can truncate reasoning before content (empty replies); caps long answers | high |
| Wire: temperature | crates/fnscope-server/src/assistant.rs:1681 vs packages/opencode/src/provider/transform.ts:530-547 | 0.2 always vs omitted for this model (`undefined`) | sampling difference; plausible reasoning-length effect | high |
| Wire: reasoning/thinking | crates/fnscope-server/src/assistant.rs:1673-1691 (absent) vs packages/opencode/src/session/llm.ts:315-322 + packages/opencode/src/provider/transform.ts:1220-1478 | fnscope never sends reasoning_effort/thinking; OpenCode passes providerOptions when the model advertises it; saved `thinking` reaches only the OpenCode sidecar (crates/fnscope-server/src/lib.rs:3354) | unconstrained model default likely raises reasoning tokens | medium |
| Wire: tools | crates/fnscope-agent/src/controller/discovery.rs:8-53; crates/fnscope-server/src/assistant.rs:1686-1689 | built-in advertises 29 core specs max (+13 discovered in final run); OpenCode sends full MCP catalog + built-ins, sorted (packages/opencode/src/session/llm/request.ts:183) | larger OpenCode schema set yet lower latency -> not the cause | high |
| Wire: tool_choice | crates/fnscope-server/src/assistant.rs:1688 vs packages/opencode/src/session/llm.ts:318 | `"auto"` always vs `input.toolChoice` (may be omitted) | low | high |
| Wire: messages | crates/fnscope-server/src/agent/model.rs:161-219, 252-258 | whole loop transcript flattened to one user message; tool results are text lines; OpenCode keeps system/assistant/tool messages with tool_call_id (packages/opencode/src/session/llm/request.ts:100-110) | changes model behaviour and cache granularity | high |
| Wire: system prompt | crates/fnscope-server/src/assistant_memory.rs:336-347 | 2,572 chars (643 est. tokens) + culture (empty in this session); MCP arm system was 7,308 chars | smaller built-in prompt, yet slower | high |
| Wire: headers | crates/fnscope-server/src/assistant.rs:1585-1596 vs packages/opencode/src/session/llm/request.ts:186-201 | fnscope: UA `fnscope/<ver>`, `x-opencode-session: fnscope-<pid>-<nanos>` only; OpenCode: UA `opencode/<ver>`, `x-opencode-session-id`, `x-opencode-session`, `x-opencode-request`, `x-opencode-client`, `x-opencode-project` | gateway routing/cache-affinity difference; unmeasured | high |
| Wire: retry layering | crates/fnscope-server/src/assistant.rs:1576-1618 vs packages/opencode/src/session/llm.ts:322 + packages/opencode/src/session/retry.ts:31 | in-process 4 attempts vs AI SDK `maxRetries: 0` plus 5 outer session retries | different failure shapes; both bounded | high |
| Wire: timeout | crates/fnscope-server/src/assistant.rs:1307 vs packages/opencode/src/session/llm.ts:279-325 | 120 s global vs no explicit request timeout (abort signal) | built-in can fail long steps OpenCode would finish | medium |
| TTFB path | crates/fnscope-server/src/assistant.rs:1655, 1661-1663, 1883-1895, 1924-1936 | `send_json` returns on headers; `BufReader::lines()` feeds each SSE frame to `on_delta` as it arrives | true streaming; no full-body buffer | high |
| TTFB to UI | crates/fnscope-agent/src/controller/mod.rs:198-206; crates/fnscope-server/src/agent/run/sink.rs:28-34 | delta -> `ThoughtDelta` -> `emit_live` -> transient SSE, no SQLite write | immediate paint | high |
| TTFB caveats | crates/fnscope-server/src/assistant.rs:1926-1928, 1996-2000 | content deltas suppressed once reasoning/calls started; reply only returned after stream end; empty prose+calls = error | first visible token is reasoning; retry starts only after full stream | high |
| Cache: stable bytes | crates/fnscope-server/src/agent/model.rs:161-219 | system, history, context, rules, capability directory and instruction text are fixed within a turn | stable prefix | high |
| Cache: changing bytes | crates/fnscope-server/src/agent/model.rs:172-177; crates/fnscope-agent/src/controller/tasks.rs:46-64 | `Callable now` grows after each tools.discover (4x in final run) and sits before the instruction text; conversation grows at the tail; task block changes at the very tail (6 TasksUpdated) | discover invalidates the larger suffix; task changes are cheap | high |
| Cache: clipping | crates/fnscope-server/src/agent/model.rs:217, 275-290 | transcript clipped to the last 240k chars; once hit, the prefix shifts each step | would invalidate the conversation prefix; not hit in final run (42,883 chars appended) | medium |
| Cache efficacy (measured) | DB usage_json, run 5 | cached 335,104 of 362,428 prompt tokens = 92.5% | caching works; not a latency gap | high |
| Cache efficacy (MCP arm) | hotel-task/mcp/summary.json | cached 674,304 of 752,913 = 89.6% | comparable | high |
| Tool schema volume | arm-mcp/mcp-tools-list.json (proxy) | MCP catalog 59 tools / 21,851 bytes; the 27 core specs present there total 8,090 bytes | built-in sends less; not the cause | medium |

## Latency ledger (measured)

| Run | Wall | Steps | Model wait | Median step | Max step | Empty retries | Reasoning |
|---|---|---|---|---|---|---|---|
| Built-in final (06:30:29-06:38:58) | 508,559 ms | 24 | 505,995 ms (99.5%) | 16,962 ms | 74,693 ms | 1 x 72,240 ms | 23,591 |
| MCP arm (same task/model) | 329,037 ms | 20 | 320,528 ms | 7,162 ms | 94,961 ms | 0 visible | 9,533 |

Built-in final usage: input 27,324, output 7,903, reasoning 23,591, cached 335,104, total 393,922.
MCP arm: input 78,609, output 9,291, reasoning 9,533, cache read 674,304, total 771,737.
The built-in reaches the 24-step limit (`step_limit` seal) after one retry; the MCP arm finishes in 20 steps.

## Confidence limits

- Logs are gone, so W4 retries and stream-fallback occurrences in the 509 s run cannot be counted;
  DB events only record retries that surface as `ThoughtCompleted`/`ActionFailed`.
- OpenCode evidence is one arm at 1.18.29 while the source ref is v1.19.5; model `limit.output`,
  reasoning variant and provider options were not archived, so the exact OpenCode `max_tokens` and
  reasoning parameter values are unknown.
- One run per arm: the per-step latency difference is a signal, not a controlled measurement.

## Next

1. Re-run with the server log retained to count W4 retries, stream fallbacks and empty retries per step.
2. Send the saved thinking variant (or an explicit reasoning_effort) from `OpenAiAssistant`, and raise
   `max_tokens` above the reasoning budget; re-measure empty replies.
3. Consider native tool/assistant message replay instead of the flattened transcript to align cache
   checkpoints and reasoning behaviour with the MCP arm.

# Critic 1 - harness & OpenCode parity review

Worktree: `feature-builtin-assistant-parity` reviewed at stack top `e3ed637`
(W1 `3af973e`, W2 `3c51501`, W3 `126ac8a`, W4 `e3ed637`). The worktree has since
moved to `feature/builtin-parity-turn-state` (`914777b`, W5/W6 by other agents);
none of the files cited below were touched by that later work.
Read: `AGENTS.md`, contract §35/§37/§50/§54, wave records 1-4, `controller/{mod,guard,tasks,discovery}.rs`,
`assistant.rs`, `agent/model.rs`, `agent/run/mod.rs`, `spill.rs`, `tool.rs`, W2 diff.
OpenCode reference: `/home/spanexx/opencode-ref` @ `v1.19.5` (`810c0eba1a`).
Read-only probes: scratch crate `/tmp/fnscope-critic-probe` (path deps on the worktree,
no fnscope file edited) plus the requested test filters.
Severity: P0 = wrong turn outcome/security on the default path; P1 = contract break or
wrong user-visible value on a plausible shape; P2 = edge/cosmetic/robustness or a known gap.

## Findings
### P1

**1. W3 usage merge double counts cached tokens on multi-frame streams.**
`assistant.rs:1848-1872` max-merges fields already derived by `openai_usage`
(`assistant.rs:1829-1834`: `input = prompt - cached`). Max does not commute with
subtraction: a later cumulative frame with more cached tokens raises `cached` while
`input` keeps the earlier, larger uncached figure. Probe A (real `OpenAiAssistant`
against a mock SSE server): `input=100 cached=80 output=20 reasoning=0 total=120 -> buckets_sum=200`.
Contract §50 says "Consumers add the buckets"; the persisted `usage_json` now has
buckets summing to 200 against a provider total of 120. `D-64` is marked Resolved and
`stream_usage_frames_merge_field_by_field` (only disjoint frames) cannot catch it.
Fix: merge raw provider counters first and derive once, or replace on a full snapshot.

### P2

**2. W4 provider attempts are 8, not 4, on the streaming path.**
`answer_with_tools_streaming_with_images` falls back to a full non-stream request on
*any* stream error (`assistant.rs:1547-1565`) after `send_chat` already used 4 attempts
(`1576-1618`, `PROVIDER_ATTEMPTS=4` at `1756`). Probe C: `503x3 then 200 -> requests=4
reply=Ok("recovered")` (per-request bound holds). Probe D: `503 forever -> requests=8
error=Some("provider returned HTTP 503: overloaded")`. With the 3 empty-reply retries
(`controller/mod.rs:222`) this reaches 32 sends in one turn. It also masks the real
error: with only 4 server responses the probe returned `assistant request failed: io:
Connection refused` instead of the provider's 503. Contract §50 says "retry up to 4
attempts". Fix: fall back only on stream-shape errors, or charge the fallback to the same budget.

**3. W4 retry/backoff ignores cancellation.**
`send_chat` sleeps with `std::thread::sleep` (`assistant.rs:1603-1612`) and the backend
holds no `CancelToken`. `CancelToken`'s doc promises the in-flight call may finish
(`contract.rs:12-14`), but up to 8 sends x 8 s is not one call. Probe F confirms the
between-calls path is correct: cancel from inside call 1 -> `reason=Cancelled seal=Some("cancelled")
answer="" calls_executed=1 steps=1`.

**4. W1 nudge at the step limit loses the model text and seals `step_limit`, not `final`.**
The nudge path `continue`s without updating `last_text` (`controller/mod.rs:282-290`;
only set at `322`), and the step-limit outcome uses `last_text` (`686-700`). Probe H
(open task, always-final model, `max_steps=2`): `reason=StepLimit answer=""
finalReplies=0 nudges=2 seal=Some("step_limit")`. Contract §35 promises `final` with the
exact model text after two nudges. Fix: set `last_text = text` before nudging (or seal
`final` when the nudge budget is spent).

**5. W4 empty-reply detection is a fragile substring and its message is wrong.**
`controller/mod.rs:222` retries only `error.contains("empty answer")`, but the stream
parser's empty error is `assistant stream ended without an answer` (`assistant.rs:1992`).
Probe E: `empty stream -> requests=2 error=Some("assistant returned an empty answer")` -
the controller only sees a matching message because the non-stream fallback ran first.
If the fallback fails another way (non-JSON body, no message), the empty retry silently
does not run. The emitted summary still says "retrying once" (`controller/mod.rs:229`)
although `MAX_EMPTY_REPLY_RETRIES = 3` (`707`).

**6. W2 reducer settles non-thought rows too.**
`ui/src/assistant/agentEvents.ts:429-433` closes every earlier `working` row, not only
thought rows; a permission row emitted from a nested `flow.run` step makes the still-running
outer flow row look done. UI-only, transient. Filtered UI test passes: `a later phase
settles earlier thought rows even without their completion frame` (190 tests, 2 pass, 0 fail).

**7. Alternating-call guard self-disables after one trip.**
`guard.rs:44-50` compares full signatures including outcome, and
`controller/mod.rs:669-682` records the synthetic call as `duplicate`. Probe I:
`alternating A,B x8 -> reason=StepLimit duplicateObservations=1 seal=Some("step_limit")`;
calls 6-8 were dispatched for real. The guard still never seals by itself (contract
§35/§37 hold), but it stops injecting on a continuing alternation.

**8. Malformed tool-call JSON becomes `{}` silently (OpenCode returns an error result).**
`assistant.rs:1722-1726` (non-stream) and `1984-1985` (stream) coerce bad arguments.
Probe B: `malformed tool args -> name=workspace.read_file args={}`. OpenCode's
`packages/llm/src/tool-runtime.ts` returns `Invalid tool input: ...`. For a tool with
all-optional args this runs with defaults; otherwise the model gets a schema validation
error, a usable repair. Already in goal ledger §5 as an audit P1; no wave fixed it.

**9. Unknown tool name: no gap, but no test.**
`tool.rs:539-552` returns a failed observation. Probe G: `no.such.tool: error -> unknown
tool \`no.such.tool\` | error_kind=not_found`, matching OpenCode's `Unknown tool: ...`.
Only `mcp_bridge` asserts the absence of the message; the dispatcher path is untested.

## Long context, spill and bounds (question 4)

Transcript is tail-clipped at 240k chars with a marker (`agent/model.rs:11,15,217,275-290`),
context head-clipped at 40k (`13,214,293-306`), observations inline <=24k else spilled with a
4k head + 1k tail preview and `spillPath` (`spill.rs:16-20`, `tool.rs:126-139`). History (12
messages) and the tool directory are outside these caps, so the payload can still exceed a
16k-token ceiling (scout-context-compaction #2, open); clipped-away spill paths become
unreachable (scout #7, open). No loop can exceed the W1 nudge bound (2) or the empty-reply
bound (3+1); finding 2 is the only multiplier, with step budget and repeat guard as stops.

## OpenCode v1.19.5 divergences not documented as deliberate

Finding 1 is an undocumented divergence in the stack's own accounting (retry constants are
documented in `wave4-provider-retry.md`; W1/W2/W3 are A-5, A-7, D-64). Findings 2-5 are
robustness gaps around documented bounds, and 8 is a pre-existing gap already in the goal ledger.

## Tests run

- `cargo test -p fnscope-agent --lib -- controller`: 32 passed, 0 failed.
- `cargo test -p fnscope-server --lib -- assistant`: 50 passed, 0 failed.
- `cargo test -p fnscope-server --lib -- agent::model::tests`: 4 passed, 0 failed.
- `node --test --test-name-pattern "later phase settles earlier thought rows" scripts/test-lib.mjs`
  (in `ui/`): 190 tests, 2 pass, 0 fail, 188 filtered.
- Scratch probe outputs A-I as quoted above.

## Verdict

No P0. The waves keep their bounds and between-step/between-call cancel is correct;
finding 1 is a real contract break to fix before the stack is declared done, 2-5 a follow-up.

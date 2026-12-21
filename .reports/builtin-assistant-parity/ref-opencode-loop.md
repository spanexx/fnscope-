# Ref map: how OpenCode stops or continues an agent turn

Reference checkout: `~/opencode-ref`, tag **v1.19.5** (commit `810c0eba1a`), read-only.
Two loops coexist in this tag: the legacy `SessionPrompt` loop (`packages/opencode`) and the new
core runner (`packages/core`). Every claim below is from v1.19.5.
fnscope side: this worktree (`feature-builtin-assistant-parity`).

## 1. Turn finished vs continues after a text-only reply; does a todo force it?

- **fnscope issue:** a text-only `Final` seals immediately (`crates/fnscope-agent/src/controller/mod.rs:266-298`); the only forced continue is the bounded todo nudge (2 tries, `mod.rs:277-285`, `698-746`).
- **OpenCode ref (v1.19.5):**
  - Legacy `packages/opencode/src/session/prompt.ts` `runLoop` (`1081-1341`): breaks at `1111-1130` only when `lastAssistant.finish` is set, is not `tool-calls`/`unknown`, there is no tool call, and `parentID === lastUser.id` (`hasToolCalls` at `1106-1109` ignores provider-executed and orphaned interrupted tools). Processor outcome `stop` also breaks (`1319-1329`; `processor.ts:693-695`).
  - Core `packages/core/src/session/runner/llm.ts` `runTurnAttempt` (`173-357`): `needsContinuation` starts false (`185`) and is set **only** when a local `tool-call` event arrives (`257`); returned at `354`; `run` (`392-415`) loops while it is true or steering is pending (`405-411`).
  - **Pending todo: no.** Todo is storage only (`packages/core/src/session/todo.ts`, `packages/opencode/src/session/todo.ts`); the only force is prompt text (`packages/opencode/src/session/prompt/anthropic.txt:24-27`). The core runner checklist even leaves `[ ] Continue for compaction or another continuation condition` open (`runner/llm.ts:78`).
- **Pattern to adopt:** continuation is evidence-driven (settled tool calls, compaction, steering), never reply text; a text-only reply ends the turn.
- **fnscope match/beat:** keep text-only `Final` terminal. Keep the nudge but make it a visible counter on the scope (UI can show "continued 1/2"), trigger it only when tasks are open and no tool ran, and never let it exceed `MAX_PENDING_TASK_NUDGES`. fnscope can be stricter than OpenCode by refusing to seal with silently-open tasks while still guaranteeing termination.

## 2. Nudges for empty replies, unfinished todos, repeated errors

- **fnscope issue:** one empty-reply retry keyed on the error string `"empty answer"` (`controller/mod.rs:217-231`); bounded todo nudge; no consecutive-error cap, so a varying failure can run to the step limit.
- **OpenCode ref (v1.19.5):**
  - **Empty reply: no nudge.** A stop finish with no text simply breaks (`prompt.ts:1111-1130`). The only "prefill" mention is a comment (`prompt.ts:98`).
  - **Unfinished todo: no nudge.** Prompt guidance only (`anthropic.txt:24-27`, `prompt/meta.txt:36-40`).
  - **Repeated errors:** bounded provider retry, 5 attempts (`retry.ts:26-31`), then halt with an error; identical tool calls hit the doom-loop permission (`processor.ts:371-379`); context overflow compacts instead of retrying (`retry.ts:87`; `processor.ts:621-631`).
  - Other continuation sources: compaction (`prompt.ts:1149-1168`, `1319-1328`; core `224-225`, `286-297`), steering (core `396-414`), plan/build reminder (`reminders.ts:26-47`), subtask (`prompt.ts:1144-1147`).
- **Pattern to adopt:** keep "retry a transient provider failure" separate from "nudge the model"; never spend steps silently on empty replies.
- **fnscope match/beat:** classify the empty reply as a typed provider error (not `contains`), count it in a retry budget, and add a consecutive-error cap that seals `Error` with the last observation attached. Because fnscope owns the loop in-process, the cap can inspect tool outcomes, not just model errors. OpenCode has no such cap in either loop.

## 3. Doom loop / repeated tool calls

- **fnscope issue:** `controller/guard.rs` signature is `tool|normalized args|outcome` (`6-8`), `trailing_repeat` (`32-41`), `alternating` (`44-50`); thresholds 3 and 4 (`contract.rs:182-183`). On a repeat it injects a synthetic failed observation (`mod.rs:474-481`) and never executes the call; including the outcome means a call whose error text varies evades detection.
- **OpenCode ref (v1.19.5):**
  - `packages/opencode/src/session/processor.ts`: `DOOM_LOOP_THRESHOLD = 3` (`29`); on `tool-call`, take the last 3 parts, require all tool parts with the same name, not pending, and equal `JSON.stringify(part.state.input)` (`353-369`); then `permission.ask({ permission: "doom_loop", patterns: [name], always: [name], ruleset: agent.permission })` (`371-379`).
  - Default is `doom_loop: "ask"` (`packages/opencode/src/agent/agent.ts:121`). A denial becomes `RejectedError`, `failToolCall` sets `ctx.blocked` (`processor.ts:200-202`), `process` returns `stop` (`694`), and the loop breaks.
  - No error-based or no-progress detection. The core runner has none yet: `[ ] Bound provider retries and repeated identical tool calls` (`runner/llm.ts:55`).
- **Pattern to adopt:** detect on `(tool, args)` only, ask the user instead of silently blocking, remember "always" per tool for the session, and stop the turn on denial.
- **fnscope match/beat:** drop `outcome` from the signature, keep alternating detection (OpenCode lacks it), route repeats through the existing `PermissionGate` instead of a fake tool result, and seal with `SealingReason::PermissionDenied` (currently dead: `contract.rs:198`, `209`). That matches OpenCode's ask UX and beats it on A,B,A,B detection.

## 4. Step limit and how it seals

- **fnscope issue:** `for step in 1..=config.max_steps.max(1)` (`controller/mod.rs:184`), default 24 (`contract.rs:181`); on exhaustion it uses `last_text` and seals `StepLimit` (`681-695`). The model is never told to wrap up and tools stay available on the last step. Test: `controller/tests.rs:1095`.
- **OpenCode ref (v1.19.5):**
  - Legacy: `agent.steps` (`agent.ts:54`), `maxSteps` and `isLastStep` (`prompt.ts:1178-1179`), `MAX_STEPS_PROMPT` appended as an assistant message (`1281`). Soft seal: tools and `toolChoice` are unchanged.
  - Core `runner/llm.ts`: `isLastStep` (`202`), tool set omitted on the last step (`203`), `MAX_STEPS_PROMPT` as an assistant message plus `toolChoice: "none"` (`220-222`), and any tool call that still arrives is failed with "Tools are disabled after the maximum agent steps" (`253-255`), without setting `needsContinuation`.
  - The prompt itself is `packages/core/src/session/runner/max-steps.ts:1-16` (max reached, summarize done/remaining/next, text only).
- **Pattern to adopt:** the last step is a summarization step: remove tools, force text, tell the model what to report.
- **fnscope match/beat:** on the final step stop advertising tools, append the max-steps prompt as a system message, and seal `StepLimit` with the model's summary plus the open task list so the next turn can resume. fnscope persists tasks per session, so its summary can be structured (`completed`, `open`, `next`) instead of prose.

## 5. Parallel tool calls within one step

- **fnscope issue:** strictly serial: `for mut call in calls` (`controller/mod.rs:347`), dispatch at `498`; N calls pay N latencies plus N permission waits (`scout-tool-loop.md` finding 12).
- **OpenCode ref (v1.19.5):**
  - Core `runner/llm.ts`: a `FiberSet` per turn (`184`), each local tool call started eagerly as its own fiber (`257-280`, `FiberSet.run`), results published as they settle, all awaited with `awaitToolFibers = Effect.raceFirst(FiberSet.join, FiberSet.awaitEmpty)` (`141-142`); checklist: "Start each recorded local call eagerly and await all settlements before continuation" (`73`).
  - Legacy `processor.ts`: one `Deferred` per call (`ctx.toolcalls`), and cleanup awaits every one with `concurrency: "unbounded"` (`585-589`). No semaphore or mutex exists in `session/tools.ts` or `processor.ts`; the AI SDK dispatches each call to its `execute`.
- **Pattern to adopt:** start every call of a step, await all settlements before the next model call, and still emit per-call events.
- **fnscope match/beat:** the dispatcher is in-process and synchronous, so use a scoped pool with bounded concurrency (e.g. 4): emit `ActionProposed` for all calls first, serialize permission prompts in call order, run independent backend calls concurrently, and write results back by index so the transcript order is deterministic. OpenCode publishes results in arrival order; fnscope can guarantee call order.

## 6. Retry/backoff for provider errors (429/5xx/timeouts)

- **fnscope issue:** none. One non-2xx or transport error becomes a provider string, then at most one empty-answer retry and `Error` seal (`crates/fnscope-server/src/assistant.rs:1306-1315`, `1521-1533`, `1644-1651`; `controller/mod.rs:217-251`). No `Retry-After`, no attempt cap, no jitter.
- **OpenCode ref (v1.19.5):**
  - Legacy `packages/opencode/src/session/retry.ts`: constants (`26-31`: 2 s base, x2, 25 % jitter, 30 s cap without headers, 5 retries); `RETRYABLE_MESSAGE_PATTERNS` (`33-41`: 429/500/502/503/504/524, rate limit, overloaded, network, timeout); `delay` (`47-78`) honors `retry-after-ms`, `retry-after` seconds and HTTP dates; `retryable` (`85-155`) never retries `ContextOverflowError` (`87`) and always retries 5xx (`88-98`); `policy` (`183-207`). Wired at `processor.ts:674-688` with a `retry` status event. AI SDK internal retries are off: `maxRetries: input.retries ?? 0` (`session/llm.ts:322`).
  - Core `packages/llm/src/route/executor.ts`: `retryStatusFailures` (`353-364`, `MAX_RETRIES = 2` at `36`, `BASE_DELAY_MS = 500`, `MAX_DELAY_MS = 10_000`), `retryDelay` (`345-351`, honors `retryAfterMs`), `retryableStatus` (`91`: 429/503/504/529; plus `>= 500` at `266`), `execute` (`378`).
- **Pattern to adopt:** classify, cap, exponential backoff with jitter, honor `Retry-After`, publish attempt status, never retry context overflow.
- **fnscope match/beat:** wrap the in-process HTTP call in `assistant.rs` with a typed `ProviderError { status, retryable, retry_after }`, 5 attempts, 2 s·2^n with jitter capped at 30 s, and emit a retry event through the existing sink. Because fnscope streams frames itself, it can keep the partial text and mark the attempt as a retry segment, while OpenCode restarts the whole stream.

## 7. Usage on streamed requests and normalization

- **fnscope issue:** the streaming body does not send `stream_options.include_usage` (`assistant.rs:1623-1629`; no `include_usage` anywhere in `crates/`), reasoning is added to output in the UI (`ui/src/assistant/replyMeta.ts:49`), cached tokens are not subtracted from input (`replyMeta.ts:47-54`, `87-88`), and `AssistantUsage` has no cache-write field (`assistant.rs:1358-1369`).
- **OpenCode ref (v1.19.5):**
  - **Requests usage: yes.** Native protocol `packages/llm/src/protocols/openai-chat.ts` always sends `stream_options: { include_usage: true }` (`360`; schema at `97`). AI SDK path: `provider.ts:1809-1810` sets `includeUsage` for `@ai-sdk/openai-compatible`; `packages/core/src/github-copilot/chat/openai-compatible-chat-language-model.ts:313` maps it to `stream_options.include_usage`.
  - **Normalization:** `packages/llm/src/schema/events.ts` `Usage` (`51-68`) documents the invariant `nonCachedInputTokens + cacheRead + cacheWrite = inputTokens` and `reasoningTokens <= outputTokens` (`20-26`); `visibleOutputTokens = outputTokens - reasoningTokens` (`67-69`). `packages/core/src/session/runner/publish-llm-event.ts` `tokens()` (`18-28`) stores fresh input, visible output, reasoning separately, and `cache {read, write}`.
  - Legacy: `packages/opencode/src/session/llm/ai-sdk.ts` `usage()` (`45-65`) maps AI SDK v6 fields, then `Session.getUsage` (`packages/opencode/src/session/session.ts:338-397`) does `input = inputTokens - cacheRead - cacheWrite` (`361-364`), `output = outputTokens - reasoning` (`371`), reasoning separate (`372`), cache read/write (`373-376`), raw total (`366`), and cost including Copilot `totalNanoAiu` (`388-397`).
- **Pattern to adopt:** request usage on every stream and keep one normalized tuple (fresh input, cache read, cache write, visible output, reasoning, total), with reasoning a subset of output and cache outside input.
- **fnscope match/beat:** send `include_usage: true`, add `cache_write_tokens`, compute `uncached = prompt - cached` at the adapter boundary instead of the UI, never add reasoning to output, keep the raw provider usage for audit, and merge usage frames field-wise (`assistant.rs:1770-1783` currently replaces wholesale) instead of keeping the last frame.

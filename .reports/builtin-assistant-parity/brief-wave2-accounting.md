# Wave 2 brief - token-accounting honesty

Worktree `feature-builtin-assistant-parity` · 2026-12-21 · read-only (this brief only, no source edits).
Sources: scout-token-accounting.md, AGENTS.md, rust-api.md §50 (2811-2855) and §54 (3110-3116), plus the code cited below. Line numbers are current HEAD.

**Locked by this wave:** `AssistantUsage` holds disjoint buckets (input = uncached prompt, cached = cache reads, output = completion without reasoning, reasoning = reasoning); adapters normalize server-side and the UI never adds a subset twice; usage is recorded on Ok and Err and drained once; child usage rolls into the parent.

## Fix 1 - streaming asks for the final usage frame; frames merge field-wise

**File:** `crates/fnscope-server/src/assistant.rs`

**1a. Request (`stream_with_tools` 1609-1657, body 1623-1629).** Extract the body so a unit test can assert it (no HTTP mock exists here):

```rust
/// Streaming chat body; include_usage makes OpenAI-shaped providers send the final usage frame.
fn chat_stream_body(model: &str, messages: serde_json::Value, tools: &[serde_json::Value]) -> serde_json::Value {
    let mut body = serde_json::json!({
        "model": model, "messages": messages, "temperature": 0.2,
        "max_tokens": MAX_ANSWER_TOKENS, "stream": true,
        "stream_options": { "include_usage": true },
    });
    if !tools.is_empty() { body["tools"] = serde_json::Value::Array(tools.to_vec()); body["tool_choice"] = serde_json::json!("auto"); }
    body
}
```

`stream_with_tools` keeps its request/header code and calls `chat_stream_body(&self.model, messages, tools)`. `read_chat_stream` (1786-1914) already reads usage before the delta (1820-1823), so the final usage-only frame (`choices: []`) is parsed; no code change there, only tests.

**1b. Field-wise merge (`merge_frame_usage` 1770-1783).** Frames are cumulative snapshots, so take the max per field:

```rust
fn merge_frame_usage(accumulated: &mut Option<BackendUsage>, observed: BackendUsage) {
    match accumulated {
        Some(current) => {
            if observed.model.is_some() { current.model = observed.model; }
            let (cur, obs) = (&mut current.usage, observed.usage);
            cur.input_tokens = cur.input_tokens.max(obs.input_tokens);
            cur.output_tokens = cur.output_tokens.max(obs.output_tokens);
            cur.reasoning_tokens = cur.reasoning_tokens.max(obs.reasoning_tokens);
            cur.cached_tokens = cur.cached_tokens.max(obs.cached_tokens);
            cur.total_tokens = cur.total_tokens.max(obs.total_tokens);
        }
        None => *accumulated = Some(observed),
    }
}
```

**Tests.** New `assistant.rs::tests::stream_request_asks_for_the_final_usage_frame` (chat_stream_body has `stream_options.include_usage == true`, with and without tools); new `stream_usage_frames_merge_field_by_field` (prompt-only frame, then completion-only, then total-only -> input 10 / output 5 / total 15); new `usage_only_final_frame_is_read` (content, then `{"choices":[],"usage":{...}}`, then `[DONE]`); existing streaming tests 2216-2249 and 2280-2309 unchanged.

## Fix 2 - one usage convention, normalized in the server adapter

**Decision:** normalize in `openai_usage` (server), not the UI, to the disjoint shape OpenCode already emits. Stored JSON stays self-describing and every consumer can add fields without knowing the provider.

**Files:** `assistant.rs` (1355-1369, 1400-1415, 1739-1768), `agent/opencode.rs` (1866-1888 comment only), `ui/src/assistant/replyMeta.ts` (41-65, 78-94), `ui/src/lib/types.ts` (695-703 doc only).

**Struct/field changes.** No field added, removed or renamed. `input_tokens` becomes fresh/uncached, `output_tokens` excludes reasoning, `cached_tokens`/`reasoning_tokens` are separate buckets, `total_tokens` stays the provider total (sum of buckets when absent). Add a private `AssistantUsage::add(&mut self, next: &AssistantUsage)` that sums all five fields; `TurnUsage::merge` (1400-1415) keeps the newest-model rule then calls it.

**`openai_usage` sketch (1739-1768).**

```rust
let input = prompt.saturating_sub(cached);        // OpenAI prompt includes cache reads
let output = completion.saturating_sub(reasoning); // OpenAI completion includes reasoning
let total = value.get("total_tokens").and_then(serde_json::Value::as_u64)
    .unwrap_or(input + cached + output + reasoning); // equals prompt + completion
```

**OpenCode adapter.** `tokens_usage` (opencode.rs:1866-1888) keeps its mapping exactly: `tokens.input` already excludes `cache.read`, and output/reasoning/cache.read are already separate, so OpenCode is the canonical convention. Add only a `///` line saying so, so a later edit does not fold cache into input. Its `total` fallback (finding #8) stays out of scope.

**UI (`replyMeta.ts`).** Line 49: `const output = formatReplyTokens(usage.outputTokens);` (drop `+ usage.reasoningTokens`). Line 87: `detail.push(\`input (uncached) ${count(usage.inputTokens)}\`);`. Update the doc comment: input is already uncached and reasoning is a separate bucket, so nothing is folded; reasoning stays in the title.

**Tests.** New `assistant.rs::tests::openai_usage_normalizes_inclusive_subsets_to_disjoint_buckets` (prompt 1200 / cached 800 / completion 340 / reasoning 120 -> input 400, cached 800, output 220, reasoning 120, total 1540; no-total body -> bucket sum). Changed `openai_usage_reads_provider_totals_and_detail_subsets` (2252-2278): input 400, output 220 (nested 10/5 stays 10/5/15). Changed `ui/scripts/test-lib.mjs` 1012-1037: `['72.3k in','285k cached','6k out']`, `['1.2k in','340 out']`, `['469 in','23.8k cached','150 out']`, title `input 1,200 (uncached) · ...`. Unchanged `opencode.rs::tokens_usage_maps_cache_reads_and_provider_total` (4802-4821) proves OpenCode did not move.

## Fix 3 - record usage from failed/retried model calls

**Files:** `assistant.rs` (trait 1158-1248, slot 1251-1260, record 1588-1606, stream 1644-1656), `agent/model.rs` (57-67, 79-91, 103-116). Shape: the existing backend slot (explicitly allowed by the task), drained per attempt.

```rust
// AssistantBackend trait
/// Drains usage recorded since the last drain, so a failed call still counts exactly once.
fn take_usage(&self) -> Option<BackendUsage> { None }

// impl AssistantBackend for OpenAiAssistant (next to last_usage, 1471-1476)
fn take_usage(&self) -> Option<BackendUsage> {
    self.usage.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take()
}

// free helper + record methods (1588-1606)
/// Adds one attempt to the unread slot; stream and fallback attempts both count.
fn add_backend_usage(slot: &mut Option<BackendUsage>, observed: BackendUsage) { /* AssistantUsage::add, newest model wins */ }
fn record_body_usage(&self, body: &str) { /* parse; add_backend_usage(&mut slot, usage_from_body(&value)?) */ }
fn record_stream_usage(&self, usage: Option<BackendUsage>) { /* add_backend_usage when Some */ }

// stream_with_tools (1652-1656)
let reply = read_chat_stream(reader, on_delta, &mut usage);
self.record_stream_usage(usage); // was only after `?`, dropping partial usage
reply

// model.rs, both complete methods
let result = self.backend.answer_with_tools...(...);
self.record_usage(); // drains take_usage(); runs on Ok and Err
let raw = result?;
self.interpret(raw)
```

`record_usage` (model.rs:57-67) switches from `last_usage()` to `take_usage()` so nothing is counted twice; `last_usage` stays in the trait unchanged.

**Tests.** New `model.rs::tests::failed_model_call_still_records_backend_usage` (fake errors in `answer_with_tools` but `take_usage` returns 10 in / 5 out; `complete` errors yet `TurnUsage` holds 10/5). New `retried_model_calls_add_each_attempt` (Err then Ok, each 10/5 -> 20/10). New `assistant.rs::tests::backend_usage_slot_adds_attempts_until_drained` and `stream_error_keeps_usage_already_read` (usage frame then error frame -> Err with usage kept). Changed `model.rs::tests::fence_model_accumulates_backend_usage_across_steps` (346-403) to implement `take_usage`. Out of scope, same class: `opencode.rs:2748-2758` returns `TurnUsage::default()` on a sidecar error.

## Fix 4 - fold delegated child-turn usage into the parent

**Files:** `agent/run/mod.rs` (145-180, 237-307), `agent/run/child.rs` (40-100). `execute_scope_with_ui` already returns `TurnUsage`; child.rs:60 discards it. The parent usage `Arc` is created inside `execute_scope_with_ui` (274) after the harness is built (145), so lift it.

```rust
// run/mod.rs, run_turn_with_ui: create before the harness
let usage = Arc::new(Mutex::new(TurnUsage::default()));
let harness: Arc<dyn ExternalHarness> = Arc::new(ChildHarness { /* ... */ usage: Arc::clone(&usage), /* ... */ });
let (outcome, wrote, turn_usage) = execute_scope_with_ui(/* ... */ Arc::clone(&usage), /* ... */)?;

// execute_scope_with_ui signature: add `usage: Arc<Mutex<TurnUsage>>` beside `backend`;
// delete line 274; still return the cloned TurnUsage (302-306).

// child.rs: add `pub(super) usage: Arc<Mutex<TurnUsage>>,` and
let (outcome, wrote, child_usage) = execute_scope_with_ui(/* ... */ Arc::new(Mutex::new(TurnUsage::default())), /* ... */)?;
{
    let mut total = self.usage.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    total.merge(BackendUsage { model: child_usage.model, usage: child_usage.usage });
}
```

`run/mod.rs` imports `BackendUsage` next to `AssistantUsage, TurnUsage` (line 33).

**Tests.** New `run/tests.rs::delegated_child_usage_rolls_into_the_parent_total`: a Delegating-style fake with a `Mutex<Option<BackendUsage>>` slot set only for the child prompt and drained by `take_usage`; assert `AgentTurnResult.usage` contains the child tokens and `model` is set. Changed call sites of `execute_scope_with_ui` (1166, 1404) pass a fresh usage Arc. Existing delegation test 735-798 keeps its assertions.

## Contract text (`docs/contract/rust-api.md`)

**§50 (2811-2855).**
1. Struct snippet 2817-2825 becomes:
   ```rust
   pub struct AssistantUsage {
       pub input_tokens: u64,     // uncached prompt tokens (fresh input)
       pub output_tokens: u64,    // completion tokens excluding reasoning
       pub reasoning_tokens: u64, // reasoning tokens, a separate bucket
       pub cached_tokens: u64,    // prompt tokens served from cache, a separate bucket
       pub total_tokens: u64,     // provider total; the sum of the buckets when absent
   }
   ```
2. Trait snippet 2830-2833 gains:
   ```rust
   /// Drains usage recorded since the last drain, so a failed call still counts once.
   fn take_usage(&self) -> Option<BackendUsage> { None }
   ```
3. Replace the "streamed usage is read best-effort" clause (2843): "the streaming body sends `stream_options: {"include_usage": true}` and reads the final usage-only frame; frames merge field by field (max per field), so a partial frame never erases an earlier count."
4. Add after the `OpenAiAssistant` bullet: "Every adapter stores disjoint buckets. OpenAI-shaped `prompt_tokens` includes `cached_tokens` and `completion_tokens` includes `reasoning_tokens`, so `OpenAiAssistant` stores `prompt - cached` and `completion - reasoning` (saturating); OpenCode already reports disjoint `tokens.input` (cache read excluded), `output`, `reasoning` and `cache.read`. Consumers add the buckets, never a subset twice."
5. Add: "`FenceModel` drains `take_usage()` after both `Ok` and `Err`, so failed and retried attempts are counted; the stream-to-body fallback adds both attempts."
6. Add: "`ChildHarness` merges each delegated scope's `TurnUsage` into the parent's, so child tokens appear in the parent reply metadata."

**§54 (3110-3116).** Replace the paragraph with:

> `ui/src/assistant/replyMeta.ts`: with `cached > 0` the row shows `{in} in · {cached} cached · {out} out` where `in = inputTokens` (already uncached) and `out = outputTokens` (reasoning is never folded in); with `cached == 0` it shows `{in} in · {out} out`, and total-only usage keeps `{total} tokens`. The hover title keeps exact integers: input (uncached), cached, output, reasoning and total processed. `opencode.rs` token mapping is unchanged; `assistant.rs` normalizes OpenAI-shaped usage to the same disjoint buckets.

**Drift:** add the next `D-N` before the edits (§50's old subset comments vs disjoint storage), owner Wave 2, resolved with the test commands.

## Commits (orchestrator-owned)

`fix(assistant): request and merge streamed usage frames` · `fix(assistant): normalize usage to disjoint buckets` (§50/§54 + UI) · `fix(agent): keep usage from failed and retried model calls` · `fix(agent): fold delegated child usage into the parent turn`

## Risks

- Old `usage_json` rows keep the old meaning (no version flag): legacy OpenAI rows overstate fresh input, legacy OpenCode rows understate output. A convention marker or migration is a later wave.
- Saturating subtraction understates input for providers that report cached outside prompt (Anthropic-style proxies); only the OpenAI detail key is read.
- Summing stream + fallback counts the prompt twice when the failed stream carried usage; chosen as honest billing (alternative: replace on fallback success).
- Max-per-field assumes cumulative frames (an incremental provider undercounts); `stream_options` may be rejected by a non-compliant gateway, which the non-stream fallback covers.
- Scout findings #7/#8/#9/#11/#12 stay out of scope.

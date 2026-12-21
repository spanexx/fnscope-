# Scout - token accounting in the built-in native assistant

Worktree: `feature-builtin-assistant-parity` · Date: 2026-12-21 · Read-only audit, no source edits.
Contract read first: `docs/contract/rust-api.md` §50 (2809-2853) and §54 (3108-3114).

## 1. Full path of one usage number

### Built-in OpenAI-compatible engine
1. Raw HTTP: `crates/fnscope-server/src/assistant.rs:1622-1656` (streaming request) or `1501-1533` (plain body). The stream request body (`1623-1629`) does **not** send `stream_options.include_usage`.
2. Frame parse: `read_chat_stream` `assistant.rs:1786-1913`; each frame is fed to `usage_from_body` at `1820-1823`.
3. Struct: `usage_from_body` `1722-1737` -> `openai_usage` `1739-1768`:
   - prompt/input: `usage.prompt_tokens` -> `input_tokens` (`1741-1744`)
   - completion/output: `usage.completion_tokens` -> `output_tokens` (`1745-1748`)
   - reasoning: `usage.completion_tokens_details.reasoning_tokens` -> `reasoning_tokens` (`1749-1752`)
   - cached: `usage.prompt_tokens_details.cached_tokens` -> `cached_tokens` (`1753-1756`)
   - cache write: **no field exists** (`AssistantUsage` `1355-1369`)
   - total: `usage.total_tokens`, else `input + output` (`1757-1760`)
4. Last-call slot: `record_stream_usage` `1600-1606` / `record_body_usage` `1588-1598`; `merge_frame_usage` `1770-1783` replaces the whole value per frame.
5. Per-step accumulation: `agent/model.rs:57-67` (`record_usage`, called after each backend call at `90` and `115`) -> `TurnUsage::merge` `assistant.rs:1400-1415` (adds input, output, reasoning, cached, total) into `Arc<Mutex<TurnUsage>>` created at `agent/run/mod.rs:274`.
6. UsageJson: `agent/run/mod.rs:204-213` serializes `AssistantUsage` (camelCase, `assistant.rs:1357`) into the `usage_json` column via `set_assistant_message_meta` (`crates/fnscope-store/src/lib.rs:3324-3349`; column `lib.rs:213`). Read back by `assistant.rs:512-517`.
7. SSE: **usage never travels on SSE.** `AgentEvent` has no usage variant (`crates/fnscope-agent/src/events.rs:24-154`; `FinalReply` carries only `content`, `154`), and `StreamEvent` forwards only event payloads (`agent/stream.rs:12-21`). The live reply line gets usage from the POST body (`ui/src/assistant/AssistantProvider.tsx:1510`); the archive line gets it from `ui/src/assistant/session.ts:192` via `ui/src/api.ts:1595-1614,1627`.
8. UI reply line: `ui/src/assistant/AssistantPanel.tsx:726,758` -> `replyMeta.ts:45-65` (headline), `68-76` (row), `79-94` (title).

### OpenCode engine
1. Raw sidecar message JSON `tokens` -> `tokens_usage` `agent/opencode.rs:1866-1888`: `tokens.input` (`1870`), `tokens.output` (`1871`), `tokens.reasoning` (`1872`), `tokens.cache.read` -> cached (`1873-1876`), `tokens.cache.write` **ignored**, `tokens.total` else `input+output+reasoning` (`1877-1880`).
2. Snapshots: `observe_message_usage` `1988-2012` (keyed by message id), `observe_step_usage` `2014-2021` (keyed by part id).
3. Accumulation: `turn_usage` `2023-2042` sums one source (message snapshots win, step-finish is fallback).
4. Persist/return: `opencode.rs:2777-2786`, `2802-2815`; SSE again carries no usage.

## 2. Double counting and dropped fields
- No accumulation double count found: the backend slot is replaced per call (`assistant.rs:1600-1606`), and OpenCode usage is keyed by message/part id (`opencode.rs:2009,2018`).
- Display double counts: `out = output + reasoning` (`replyMeta.ts:49`) although reasoning is documented as a subset of completion (`assistant.rs:1363`, `rust-api.md:2820`); and `cached` is printed next to `in` without subtracting it (`replyMeta.ts:47-54,87-88`) although OpenAI `prompt_tokens` already includes cached.
- Dropped: failed/retried calls (`controller/mod.rs:216-230`, `model.rs:90,115` record only on `Ok`; the stream-to-body fallback sends two requests but records one, `assistant.rs:1566-1583`).
- Dropped: built-in child/delegated turns (`run/child.rs:60` discards the returned `TurnUsage`), while OpenCode folds child messages into the parent total (`opencode.rs:2576-2580`, `2023-2042`).
- Dropped: cache write, provider cost, OpenCode `usage_steps` when any message usage exists (`opencode.rs:2025-2029`), and the non-agent path's usage (`lib.rs:3686-3699`).

## 3. Estimated vs measured
- Measured: provider token counts when present, model id, wall duration (`run/mod.rs:188`, `opencode.rs:2785`).
- Estimated: every prompt/compaction decision uses `ceil(chars/4)` (`assistant_memory.rs:141-144`, applied at `223,230,244,...`; culture compaction `844`).
- Synthesised: `total_tokens` fallbacks (`assistant.rs:1757-1760`, `opencode.rs:1877-1880`) and the UI `out` value (`replyMeta.ts:49`).
- `tokenCeiling` is a user pick, not a model measurement (`ai_settings.rs:22-26`).

## 4. Prompt budget: real context window or guess?
Guess. The ceiling is a three-value enum `[16000, 50000, 200000]` (`ai_settings.rs:26`) stored per session (`fnscope-store/src/lib.rs:174-176`) and applied with `chars/4` (`assistant_memory.rs:163-167`). No model context-window metadata is parsed anywhere (`curated.rs` reads label/cost/capabilities, no limit). Worse, the ReAct loop adds up to 240k transcript chars + 40k context chars (`model.rs:11-17`, `214-217`) plus system prompt and full tool schemas (`84-87`) with no `tokenCeiling` check, so a 16k session can send several times its ceiling after step 1. Compaction only runs at session build, never mid-turn.

## 5. Cache accounting
- `cache.read` is preserved in both engines (`opencode.rs:1873-1876`, `assistant.rs:1753-1756`) and displayed separately (`replyMeta.ts:48,53,88`).
- `cache.write` is not represented at all: no field in `AssistantUsage` (`assistant.rs:1355-1369`, contract `rust-api.md:2815-2823`), ignored at `opencode.rs:1873-1876`. Anthropic-style `cache_creation_input_tokens` / `cache_read_input_tokens` are also ignored; only the OpenAI detail key is read (`assistant.rs:1753-1756`).
- Honesty: the title claims "input (uncached)" (`rust-api.md:3113`) but prints raw `inputTokens` (`replyMeta.ts:87`). For OpenCode that is honest (input excludes cache read); for OpenAI-compatible providers it overstates input.

## Findings (ranked)

| # | Sev | Tag | Finding | Evidence | Proof | OpenCode-style fix |
|---|---|---|---|---|---|---|
| 1 | P0 | built-in-only | Streamed turns usually report no usage at all: the request never asks for it. | `assistant.rs:1623-1629`, `1653-1655`, `1820-1823` | OpenAI-compatible streams send `usage` only with `stream_options.include_usage`; the code sets no such option and clears the slot with `None` when absent. | Send `stream_options:{"include_usage":true}` and read the final usage frame, as OpenCode gets `tokens` from message info. |
| 2 | P0 | shared-API | UI adds reasoning to output, but reasoning is a subset of completion for OpenAI-shaped usage. | `replyMeta.ts:49`; `assistant.rs:1363`; `rust-api.md:2820`; `ui/scripts/test-lib.mjs:1020-1021` | Test expects `output 340 + reasoning 60 -> 400 out`; the struct itself calls reasoning a subset detail. OpenCode's `tokens.reasoning` is separate, OpenAI's is not. | Normalize in the adapter to one convention (or store a convention flag) and display `output` only, like OpenCode's separate input/output/cache fields. |
| 3 | P0 | shared-API | `in` and `cached` are shown as separate buckets without removing cached from input. | `replyMeta.ts:47-54`, `87-88`; `rust-api.md:3113` | Contract says the title shows "input (uncached)"; code prints `usage.inputTokens` unchanged. OpenAI `prompt_tokens` includes cached; OpenCode `tokens.input` does not. | Compute `uncached = input - cached` for adapters whose input includes cache, or store fresh input per adapter. |
| 4 | P0 | architectural-gap | Prompt budget is a user-picked enum plus a `chars/4` guess, and the ReAct loop ignores it, clipping by fixed char caps. | `ai_settings.rs:26`; `assistant_memory.rs:141-144,163-167`; `model.rs:11-17,214-217` | A 16k session can send 240k transcript chars (~60k tokens) + 40k context chars + schemas; no mid-turn compaction exists. | Carry the model's real context limit from the catalog and enforce remaining budget each step before sending (OpenCode compacts against the model window). |
| 5 | P1 | built-in-only | Usage from failed/retried model calls is dropped, and the empty-reply retry only matches the non-streaming error string. | `controller/mod.rs:216-230`; `model.rs:90,115`; `assistant.rs:1566-1583,1902` | `record_usage` runs only after `?` succeeds; streaming error is "ended without an answer", not "empty answer". | Record usage on the error path too; OpenCode keeps per-message tokens regardless of outcome. |
| 6 | P1 | built-in-only | Delegated child turns' tokens never reach the parent total. | `run/child.rs:60` | `let (outcome, wrote, _) = execute_scope_with_ui(...)` discards `TurnUsage`. | Return the child's `TurnUsage` and merge it into the parent, as `TurnState` does (`opencode.rs:2023-2042`). |
| 7 | P1 | shared-API | Cache write (and provider cost) is not represented anywhere. | `assistant.rs:1355-1369`; `opencode.rs:1873-1876`; `rust-api.md:2815-2823` | The struct has no cache-write or cost field; `tokens.cache.write` is never read. | Add `cache_write_tokens` and cost, following OpenCode's `tokens.cache.write` / message cost. |
| 8 | P1 | shared-API | OpenCode `total` fallback omits cache read/write, undercounting by up to ~95%. | `opencode.rs:1877-1880`; test `4802-4819` | Fixture without `total`: `469+150+496 = 1,115` vs real `24,923`. | `total = input+output+reasoning+cache.read+cache.write`. |
| 9 | P2 | shared-API | Step-finish usage is discarded whenever any message usage exists. | `opencode.rs:2025-2029` | One message with tokens switches off the fallback for every other message. | Choose per message: message snapshot, else its step-finish sum. |
| 10 | P2 | built-in-only | The last non-empty usage frame replaces the whole usage, so a frame carrying one field erases earlier fields. | `assistant.rs:1770-1783` | `current.usage = observed.usage` replaces all counters. | Merge field-wise (max per field) instead of wholesale replace. |
| 11 | P2 | shared-API | The non-agent one-shot path reports `model/usage/duration` as `None` although the backend recorded them. | `lib.rs:3686-3699` | Response hardcodes `model: None, usage: None, duration_ms: None`. | Call `backend.last_usage()` there too, as the agent path does. |
| 12 | P2 | shared-API | A genuine all-zero usage object is hidden in both server and UI. | `assistant.rs:1372-1379`; `ui/src/api.ts:1604-1612` | A free/local model that reports zeros renders nothing. | Keep a "reported" flag separate from the numeric zero check. |

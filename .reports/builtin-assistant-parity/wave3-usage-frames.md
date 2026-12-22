# Wave 3 - streamed usage frames and one usage convention

Branch: `feature/builtin-parity-usage-stream` (stacked on Wave 2) · Commit `126ac8a`.
Brief: `brief-wave2-accounting.md` (fixes 1 and 2). Drift: D-64.

## Root cause

- The streaming chat body never sent `stream_options.include_usage`, so most OpenAI-shaped providers
  sent no usage at all for streamed turns.
- `merge_frame_usage` replaced the whole usage with the newest frame, so a frame carrying one field
  erased earlier counts.
- The UI added `reasoningTokens` to `outputTokens` although reasoning is a subset of completion for
  OpenAI-shaped usage, and printed `inputTokens` beside cached tokens although prompt tokens include
  the cache read: both subsets were counted twice.

## Change

- `chat_stream_body` (new, `assistant.rs`): always sends
  `stream_options: {"include_usage": true}`; `stream_with_tools` posts it.
- `merge_frame_usage`: field-wise max, since frames are cumulative snapshots.
- `openai_usage`: stores disjoint buckets (`input = prompt - cached`,
  `output = completion - reasoning`, cached/reasoning separate, total = provider total or bucket
  sum). `AssistantUsage` doc comments updated.
- `replyMeta.ts`: headline shows `inputTokens` and `outputTokens` as stored; hover title says
  `input (uncached)`.
- Contract §50/§54 rewritten; drift D-64 recorded and resolved.

## OpenCode reference and surpass ledger

| Issue | OpenCode ref (v1.19.5) | Pattern adopted | How fnscope matches/beats |
| --- | --- | --- | --- |
| Missing streamed usage | `packages/llm/src/protocols/openai-chat.ts:360` always sends `stream_options.include_usage` | Ask for the final usage frame on every stream | fnscope also merges frames field-wise, so partial frames can't erase counts |
| Subset double counting | `packages/opencode/src/session/session.ts` `getUsage` (338-397): `input = inputTokens - cacheRead - cacheWrite`, `output = outputTokens - reasoning` | Normalize to disjoint buckets at the adapter boundary | fnscope keeps the provider total for audit and documents the convention in the contract |

## Gate

- `cargo test -p fnscope-server --lib -- assistant`: 49 passed at commit time (50 on the next
  branch after adding the retry tests).
- `npm --prefix ui test`: 190 passed. `npm --prefix ui run check`: `UI_CHECK_OK (180 source files)`
  after `bash ui/build.sh`.
- `cargo fmt --all -- --check`: OK. `bash scripts/check-culture.sh`: `CULTURE_OK`.
- Full workspace gate: run on the stack top (`test-workspace-2.log`).

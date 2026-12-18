# VERIFY — assistant reply metadata (model, duration, tokens)

Pack: `assistant-reply-meta`
Date: 2026-12-19
Worktree branch: `feature/assistant-reply-meta`
GRILL: `docs/features/assistant-reply-meta/GRILL-assistant-reply-meta.txt`
PRD-TRD: `docs/features/assistant-reply-meta/PRD-TRD-assistant-reply-meta.md`

## Gates

| Gate | Result |
| --- | --- |
| `cargo fmt --all -- --check` | pass |
| `cargo test --workspace` | pass before the last three test additions; the final run had one known-flaky Node runtime test fail (`a_stateful_typescript_sequence_runs_live_when_node_supports_stripping`) and it passed on isolated rerun (2.38s). Counts: store 72 (1 new), server 334 (3 new), agent 185, CLI 70, parser 59, enrich 49, model 12, core 31 |
| `npm --prefix ui test` | pass (182 tests, 1 new reply-metadata test) |
| `npm --prefix ui run check` | `UI_CHECK_OK (174 source files)` |
| `bash ui/build.sh` | pass |
| `node docs/features/assistant-reply-meta/simulate.mjs` | `SIM_OK` (14 scenarios) |
| `bash scripts/check-culture.sh` | `CULTURE_OK` |

## Store and server evidence

1. **Schema 24 migration and archive round-trip.**
   `assistant_message_meta_round_trips_and_defaults_for_older_rows` proves older rows read
   `model`/`usage_json`/`duration_ms` as `None`, `set_assistant_message_meta` persists all
   three, list and get return them, and an unknown seq is an error. The migration is the
   same idempotent ALTER loop, so schema 23 databases gain the columns on open.
2. **Provider usage parsing.** `openai_usage_reads_provider_totals_and_detail_subsets`
   proves `prompt_tokens`/`completion_tokens`/`total_tokens` plus the cached and reasoning
   detail subsets map into `AssistantUsage`, that usage nested under the choice is
   accepted, and an empty frame yields nothing.
3. **OpenCode token mapping.** `tokens_usage_maps_cache_reads_and_provider_total` proves
   `cache.read`, `reasoning` and the provider `total` are kept, and that older snapshots
   without `total` fall back to the component sum.
4. **Turn accumulation.** `fence_model_accumulates_backend_usage_across_steps` proves two
   model steps merge into one `TurnUsage` (model kept, counters summed).
5. **Live API.** A real turn on the running server returned
   `"model":"fnscope/deepseek-v4.1-flash"`,
   `"usage":{"inputTokens":23864,"outputTokens":3,"reasoningTokens":0,"cachedTokens":1792,"totalTokens":25659}`,
   `"durationMs":54658`, `"assistantStatus":"complete"` with `answer: "OK"`.

## Browser evidence (server on 4310, `ui_hash: b88dd0c2823df9e7`)

After a full page reload and opening the assistant drawer, the archived reply `#m4`
rendered exactly one `[data-reply-meta]` row next to Copy/Reply (user turns have none):
text `fnscope/deepseek-v4.1-flash · 55s · 25.7k tokens`, title
`fnscope/deepseek-v4.1-flash · 55s · 25.7k tokens` + newline +
`input 23,864 · output 3 · cached 1,792`. Computed display was `none` before hovering and
`flex` after a real pointer hover over the reply's Copy button, so the row is hover/focus
revealed without shifting layout.

## Surface delivery

Pending the Desktop workflow for this commit; the browser and WSL CLI surfaces already
carry `b88dd0c2823df9e7`.

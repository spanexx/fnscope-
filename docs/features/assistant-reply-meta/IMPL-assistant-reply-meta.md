# IMPL — assistant reply metadata (model, duration, tokens)

Pack: `assistant-reply-meta`
Route: feature-pipeline
Worktree: `feature/assistant-reply-meta`
Contract: `docs/contract/rust-api.md` §50

## Phase 1 — Store (schema 24)
- [x] `STORE_SCHEMA_VERSION = 24`.
- [x] `assistant_messages` adds `model TEXT`, `usage_json TEXT`, `duration_ms INTEGER`
      (create block + idempotent ALTER loop).
- [x] `fnscope_store::AssistantMessage` gains `model`, `usage_json`, `duration_ms`.
- [x] Shared column list/order updated in `append_assistant_message`,
      `list_assistant_messages`, `recall_assistant_messages`, `get_assistant_message`,
      `select_assistant_range` and `map_assistant_message`.
- [x] `set_assistant_message_meta(session_id, seq, model, usage_json, duration_ms)`.
- [x] Store test: meta round-trips, survives list/get/recall, and older rows read `None`.

## Phase 2 — Server capture
- [x] `assistant.rs`: `BackendUsage`, `AssistantUsage` (Serialize + Deserialize),
      `AssistantBackend::last_usage()` default `None`.
- [x] `OpenAiAssistant`: record model + `/usage` for non-streaming and streamed bodies.
- [x] `agent/model.rs`: `FenceModel` accumulates usage into a shared handle.
- [x] `agent/run/mod.rs`: `AgentTurnResult` gains `model`, `usage`, `duration_ms`;
      `run_turn` times the controller, writes meta after the message update.
- [x] `agent/opencode.rs`: `TurnState` tracks model + per-message/per-step tokens; the
      turn writes meta with sidecar duration.
- [x] `agent/engine.rs`: external turns write model = engine id, no usage, drive duration.
- [x] `assistant.rs` views and `lib.rs` ask responses expose `model`, `usage`,
      `durationMs`; session mapping includes them.

## Phase 3 — UI
- [x] `ui/src/lib/types.ts`: `AssistantUsage`; fields on `AssistantArchiveMessage`
      and `AssistantResponse`.
- [x] `ui/src/api.ts` normalizes `model`, `usage`, `durationMs`.
- [x] `ui/src/assistant/AssistantProvider.tsx`: `Turn` carries them; hydration and the
      ask response fill them.
- [x] `ui/src/assistant/replyMeta.ts`: `formatReplyDuration`, `formatReplyTokens`,
      `replyMetaItems`, `replyMetaTitle`.
- [x] `AssistantPanel.tsx`: hover/focus meta row in the assistant actions with title.

## Phase 4 — Docs and gates
- [x] Contract §50, CHANGELOG Unreleased entry.
- [x] UI tests (`ui/scripts/test-lib.mjs`) for the pure helpers.
- [x] Post-impl simulation `simulate.mjs` over the bundled helpers.
- [x] `cargo fmt --all -- --check`, workspace tests, `npm --prefix ui test`,
      `npm --prefix ui run check`, `bash ui/build.sh`, `bash scripts/check-culture.sh`.
- [x] VERIFY with real evidence, drift check, push and open the PR.

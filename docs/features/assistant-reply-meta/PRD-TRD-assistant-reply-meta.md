# PRD-TRD — assistant reply metadata (model, duration, tokens)

Pack: `assistant-reply-meta`
Route: feature-pipeline
GRILL: `docs/features/assistant-reply-meta/GRILL-assistant-reply-meta.txt`

## Outcome

Every assistant reply can show, on hover or keyboard focus beside Copy/Reply, the
model that produced it, how long the turn took and how many tokens it used. The
values are captured per engine, persisted with the turn, and survive a reload.
Missing engine data renders nothing.

## Behavior

- The meta row appears only for `role: "assistant"` turns, in the actions row
  under the reply bubble. It is hidden until the reply bubble is hovered or
  contains focus, and carries a `title` with the full breakdown.
- Model: `<providerID>/<modelID>` when a provider is known, else `<modelID>`,
  else the external engine id.
- Duration: human-readable (`850ms`, `32s`, `1m 05s`, `1h 02m`).
- Tokens: the turn total, compacted (`980`, `24.9k`, `1.2M`) and labelled
  `tokens`.
- The tooltip lists input, output, reasoning and cached tokens when present.
- User turns are unchanged. Replies with no metadata look exactly as today.

## Technical design

Store schema 24 is additive:

```rust
pub const STORE_SCHEMA_VERSION: i64 = 24;

pub struct AssistantMessage {
    // existing fields ...
    pub model: Option<String>,
    pub usage_json: Option<String>,
    pub duration_ms: Option<i64>,
}

pub fn set_assistant_message_meta(
    &self, session_id: &str, seq: i64,
    model: Option<&str>, usage_json: Option<&str>, duration_ms: Option<i64>,
) -> Result<()>;
```

Server types (`crates/fnscope-server/src/assistant.rs`):

```rust
pub struct BackendUsage {
    pub model: Option<String>,
    pub input_tokens: u64, pub output_tokens: u64,
    pub reasoning_tokens: u64, pub cached_tokens: u64, pub total_tokens: u64,
}

pub struct AssistantUsage { /* same token fields, Deserialize + Serialize */ }

pub trait AssistantBackend {
    /// Token usage and model of the most recent call, when the backend reports it.
    fn last_usage(&self) -> Option<BackendUsage> { None }
}
```

- `OpenAiAssistant` records `/usage` (prompt/completion tokens, cached and
  reasoning details) and its model after each call; streaming frames are read
  best-effort.
- `FenceModel` accumulates `last_usage()` per model step into a shared
  `Arc<Mutex<TurnUsage>>`; `run_turn` reads it after the controller returns.
- `AgentTurnResult` gains `model: Option<String>`, `usage: Option<AssistantUsage>`
  and `duration_ms: i64`; each engine fills them and writes the message meta.
- OpenCode sums per-message `tokens` (falling back to `step-finish` parts), takes
  the last `modelID`/`providerID`, and times `run_sidecar_turn`.
- External engines store the engine id as model, no tokens, adapter drive time.
- `AssistantResponse`, `AssistantMessageView` and the session payload add
  `model`, `usage` and `durationMs` (all optional, omitted when absent).
- UI: `ui/src/assistant/replyMeta.ts` owns pure formatting; `Turn` and
  `AssistantArchiveMessage` carry the fields; `api.ts` normalizes them;
  `session.ts` hydrates them; `AssistantPanel.tsx` renders the hover row.

## Simulation contract

The post-impl simulation (a JS run over the bundled pure helpers) must show:
1. `formatReplyDuration` for ms, seconds, minutes and hours.
2. `formatReplyTokens` for hundreds, thousands and millions.
3. `replyMetaItems` omitting absent fields and `replyMetaTitle` with the
   breakdown.

## Non-goals

- No cost or tokens-per-second display.
- No per-step attribution; the turn total is the unit.
- No changes to graph scanning, blueprints or prompt-budget estimates.
- External NDJSON engines get no token numbers (the protocol has none).

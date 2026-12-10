# IMPL — 50K session memory & recall

Route: feature-pipeline backend (layers 2–4) + surgical UI (layer 5). Worktree chain:

1. `feat/live-operator-hud` ← `main` (HUD, done first)
2. `feat/session-archive` ← `feat/live-operator-hud`
3. `feat/session-prompt-builder` ← `feat/session-archive`
4. `feat/session-recall` ← `feat/session-prompt-builder`
5. `feat/session-ui` ← `feat/session-recall`

The pack docs live in `docs/features/session-memory/` and travel with layer 2; each layer appends
its VERIFY section.

## Layer 2 — archive & m<N> (store + server + route)

Phase 2.0 guardrails:
- `STORE_SCHEMA_VERSION` 7 → 8; add the two tables + index; explicit delete in `forget`.
- Add `AssistantSession`/`AssistantMessage` types, `message_ref(seq)` and the store helpers.
- Tests first: seq monotonic in one session, independent across scopes, status update, list order,
  forget cascade, get_or_create idempotent.

Phase 2.1 persistence:
- In `answer_in_scope`, clone `state.registry.store()`; if present:
  - `get_or_create` the session by canonical `scope_id`;
  - if the session has no messages and `request.history` is non-empty, seed those role/content
    turns once;
  - insert the user message (the normalized question **without** the UI's active-context prefix is
    not separable, so store the received question verbatim);
  - insert the assistant placeholder with `status='streaming'`, `source_msg_id=user.id`;
  - on success update content/status/actions (`awaiting_confirmation` when any returned action is
    destructive, else `complete`); on backend error update `interrupted` and return the existing
    error shape;
  - add `sessionId`, `userSeq`, `assistantSeq`, `assistantStatus` to the response.
- A missing store leaves the old stateless behavior.

Phase 2.2 routes:
- `GET /api/assistant/session?scopeId=...` and `GET /api/scopes/{id}/assistant/session` (alias) →
  session + messages; 404 unknown scope; `scopeId` required on the global route.
- `POST /api/assistant/session/reset?scopeId=...` → advance focus/clear culture.
- `POST /api/assistant/session/settings?scopeId=...` → ceiling/mode.
- Contract §28 types; keep §10/§11 untouched.

Exit: store + route tests; `cargo fmt`; server tests.

## Layer 3 — index, hints, 50K builder

Phase 3.0 settings:
- `SavedAiSettings`/`AiSettings`/`AiSettingsUpdate`/`AiSettingsView` gain `tokenCeiling` (default
  50000) and `compactionMode` (default deterministic) with serde defaults; validate
  {16000,50000,100000} and {deterministic,llm}; `save` updates the active session.

Phase 3.1 pure builder (`assistant/session.rs` or `assistant.rs`):
- `estimate_tokens`, `LayerBudget`, `build_chat_layers(session, messages, culture, recall, tail)`
  returning `(system, history, prompt, stats)` in cache order.
- Hot window newest-first until 20K; skip `actions_json`; recall slot 15K; tail hints then context
  then question.
- Deterministic extractor and `culture_notes` JSON; hint scanner with dedupe/limit.
- Tests: order, trimming, action stripping, token counts, culture cap, hints dedupe/no-hot-window,
  empty session, 16K/100K ceilings.

Phase 3.2 integration:
- `answer_in_scope` loads the session messages, builds the layers, calls the backend with
  `(system, history, prompt, image)`; keeps the existing context summary for the UI.
- Persist the assistant answer; update culture notes deterministically (optional llm summary).
- Return the same response shape plus ids.

Exit: 460+ Rust tests; real server ask smoke.

## Layer 4 — recall

Phase 4.0 parser/executor:
- Recognize `{verb:"session",action:"recall",args:{…}}` in the fenced block; do not add it to the
  UI catalog.
- `RecallQuery` parse: ids+radius, from/to, query+limit, includeActions; reject/ignore malformed.
- Store lookup with caps; format results `[m14] user: …` / `[m15] assistant: …`; include actions
  only when asked.
- Tests: each shape, m-ref parsing, radius clamp, range inclusive, query limit, cap, hot-window
  tag, invalid args.

Phase 4.1 loop:
- After the first answer, if recall requests exist, append the payload to the recall slot and
  re-invoke; max 2 rounds; drop later requests with a note.
- Strip recall envelopes from the returned actions; persist the final answer/actions.
- Tests: one round, two rounds, third dropped, no UI action leak, failure mid-loop marks
  interrupted.

Exit: real server smoke: seed messages, ask a question that triggers a mock recall, assert the
model saw the recall payload.

## Layer 5 — UI hydration, @m<N>, settings

Phase 5.0 API/types:
- `fetchAssistantSession`, `resetAssistantSession`, `saveAssistantSessionSettings`; response types.
- Hydration in `AssistantProvider`: map messages to `Turn.seq`, restore `awaiting_confirmation`
  chips with the documented heuristic, ignore stale seqs.
- `#mN` badge on each message; click inserts `@mN ` into the active composer.
- Clear Working Focus in the drawer header; AI settings controls for ceiling/mode.
- HUD `↗` passes the latest seq; drawer scrolls/highlights `[data-seq]`.
- Tests: hydrate mapping, chip reconstruction, @m insertion, settings state, expand target.

Phase 5.1 browser/evidence:
- Reload restores messages and pending chips; `@m1` inserts; Clear Working Focus empties the
  working view but not the archive; HUD expand highlights.
- Gates: UI tests, source check, build, culture; full Rust suite.

## File ownership

- Backend worker: `crates/fnscope-store/src/lib.rs`, `crates/fnscope-server/src/{assistant.rs,assistant/session.rs,lib.rs,ai_settings.rs}` and tests.
- UI worker: `ui/src/assistant/**`, `ui/src/ai/**`, `ui/src/App.tsx`, `ui/src/api.ts`,
  `ui/src/lib/types.ts`, `ui/scripts/test-lib.mjs`.
- Orchestrator: contract §28, docs, drift, gates, commits, PRs.
- No worker touches `Cargo.toml`/lockfiles, `docs/**`, `ui/dist`, or another layer's files.

## Risks

- The existing route is stateless; a persistence failure must not break the answer. Log/return the
  answer even if the archive write fails? No: a silently missing archive violates the spec. Fail the
  ask with a 500 and an honest message; the UI keeps the turn and shows the error. Record this.
- The provider `answer` trait has no streaming; the "streaming" status is a placeholder until the
  synchronous call returns.
- A 20K hot window plus 15K recall plus 3K culture must still leave the 2K static prompt and tail;
  the builder enforces the total ceiling and trims in the documented order.
- The UI's `history` and the archive both exist in layer 2; only seed when the session is empty.

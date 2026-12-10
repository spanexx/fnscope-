# PRD-TRD — 50K cache-ordered session memory & recall

## Goal

Persist every assistant turn per scope, give it a monotonic `m<N>` id, build a cache-ordered
50K prompt, surface proactive hints and `session.recall`, and hydrate both the drawer and the HUD
from the archive. Additive: `FnGraph`, existing routes and the action catalog stay intact.

## Data model (store schema 8)

```sql
CREATE TABLE assistant_sessions (
  id TEXT PRIMARY KEY,                 -- as_<uuid-ish>
  scope_id TEXT NOT NULL UNIQUE,       -- canonical project root
  culture_notes TEXT NOT NULL DEFAULT '',
  compaction_mode TEXT NOT NULL DEFAULT 'deterministic',
  token_ceiling INTEGER NOT NULL DEFAULT 50000,
  focus_seq INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
CREATE TABLE assistant_messages (
  id TEXT PRIMARY KEY,                 -- am_<uuid-ish>
  session_id TEXT NOT NULL REFERENCES assistant_sessions(id) ON DELETE CASCADE,
  seq INTEGER NOT NULL,
  role TEXT NOT NULL,                  -- user | assistant
  content TEXT NOT NULL,
  status TEXT NOT NULL,                -- streaming | awaiting_confirmation | complete | interrupted
  actions_json TEXT,                   -- raw envelopes; never part of prompt text
  source_msg_id TEXT,                  -- user message that caused this assistant turn
  created_at TEXT NOT NULL,
  UNIQUE(session_id, seq)
);
CREATE INDEX assistant_messages_session_seq ON assistant_messages(session_id, seq);
```

`m<N> = "m" + seq`. `seq = COALESCE(MAX(seq),0)+1` inside the insert transaction. Forgetting a
project deletes its sessions/messages explicitly in the same transaction.

## Store API (additive)

```rust
pub struct AssistantSession { id, scope_id, culture_notes, compaction_mode, token_ceiling, focus_seq, created_at, updated_at }
pub struct AssistantMessage { id, session_id, seq, role, content, status, actions_json, source_msg_id, created_at }
pub fn get_or_create_assistant_session(&self, scope_id: &str) -> Result<AssistantSession>;
pub fn append_assistant_message(&self, session_id: &str, role: &str, content: &str, status: &str, actions_json: Option<&str>, source_msg_id: Option<&str>) -> Result<AssistantMessage>;
pub fn update_assistant_message(&self, session_id: &str, seq: i64, status: &str, content: Option<&str>, actions_json: Option<&str>) -> Result<()>;
pub fn list_assistant_messages(&self, session_id: &str, limit: usize) -> Result<Vec<AssistantMessage>>;
pub fn recall_assistant_messages(&self, session_id: &str, ids: &[i64], radius: i64, from: Option<i64>, to: Option<i64>, query: Option<&str>, limit: usize, include_actions: bool) -> Result<Vec<AssistantMessage>>;
pub fn reset_assistant_focus(&self, session_id: &str) -> Result<AssistantSession>;
pub fn set_assistant_settings(&self, session_id: &str, ceiling: i64, mode: &str) -> Result<()>;
```

## API (contract §28, additive)

`GET /api/assistant/session?scopeId=...` →
```json
{ "session": { "id":"as_…","scopeId":"…","createdAt":"…","updatedAt":"…","compactionMode":"deterministic","tokenCeiling":50000,"focusSeq":0,"cultureNotes":"…" },
  "messages": [ { "id":"am_…","seq":1,"ref":"m1","role":"user","content":"…","status":"complete","createdAt":"…" } ] }
```
`POST /api/assistant/session/reset?scopeId=...` returns the same shape after `focus_seq` advances
and culture clears. `POST /api/assistant/session/settings?scopeId=...` with
`{tokenCeiling, compactionMode}` updates the active session and returns the session view.

`POST /api/assistant` and `/api/scopes/{id}/assistant` responses gain:
```json
{ "sessionId":"as_…", "userSeq":3, "assistantSeq":4, "assistantStatus":"complete" }
```
Existing fields and status codes are unchanged. A missing session route (older server) leaves the
UI on its in-memory path.

## Prompt builder (§ layer 3)

`build_session_prompt(session, messages, culture, recall, dynamic)`:
1. **System**: `system_prompt()` extended with the action/recall contract and the session culture
   (locked decisions, conventions, entity ledger, turn map). Cap ~3K tokens; if culture exceeds it,
   keep the newest entries and a count of omitted ones.
2. **Hot window**: completed messages after `focus_seq`, newest-first until ~20K tokens, then
   reversed to chronological order. `actions_json` is never serialized.
3. **Recall**: up to ~15K tokens of recalled turns, tagged `mN`, appended after the hot window.
4. **Dynamic tail**: existing workspace context (selected function/scope anchor), then up to five
   Memory Hints, then the terminal digest when supplied, then `Question: …`.
Total ceiling from `session.token_ceiling` (16K/50K/100K). If the tail alone exceeds the ceiling,
trim hints first, then context, then the question is clipped at `MAX_QUESTION_CHARS`.

`estimate_tokens(text) = (text.chars().count() + 3) / 4`. Each layer exposes its token count for
tests.

## Deterministic index

On completion, scan the user and assistant text for:
- backtick-quoted and CamelCase identifiers;
- `schema`, `draft`, `function`, `file`, `path` mentions;
- error codes/status phrases (`panic`, `error`, `failed`, `409`, `nil`);
- explicit directives (`always`, `never`, `don't`, `must`, `use … instead`).
Store as JSON in `culture_notes`: `{entities:[], errors:[], directives:[], turnMap:[{seq,summary}]}`,
capped at 80 entries/8K chars. The extractor is deterministic and tested. `llm` mode requests a
short summary only when notes exceed 3K and the backend is configured; failure keeps the
deterministic notes.

## Hints

`scan_memory_hints(messages, hot_window_start, question, active_ids, file_paths, max=5)`:
- Tokens: lowercased words >= 4 chars from the question, active ids and file paths.
- A message outside the hot window matches if its content contains a token or an active id.
- One line: `[Memory Hint · mN (label): first sentence, ≤120 chars. Call session.recall(ids=["mN"], radius=1) if relevant, or skip.]`
- Skip ids already in the hot window; dedupe ids; newest first; max 5.

## Recall

Parser accepts the model's `session.recall` envelope:
`{ids?:["m14"],radius?:1}` | `{from?:"m12",to?:"m18"}` | `{query?:"DictationSession",limit?:6}`,
plus `includeActions?:true`. It is not in the UI catalog. The server:
1. Parses the first answer; separates recall requests from UI actions.
2. Executes lookups (ids+radius, range, query; cap 15K tokens; `includeActions` includes
   `actions_json`).
3. Re-invokes the model with the recall payload appended to the recall slot.
4. Repeats at most two rounds; any third request is dropped and a note says the limit was reached.
5. Returns only UI actions to the browser and marks the assistant message `complete` (or
   `awaiting_confirmation` when a destructive action remains).

## UI hydration & settings

- On scope load, fetch the session; map `seq` to `Turn.seq`; render `#mN` badges; click inserts
  `@mN ` into the active composer.
- `awaiting_confirmation` messages hydrate chips: before the first destructive envelope → `done`,
  the destructive one → `confirmation-required`, later ones → `queued`.
- A drawer header **Clear Working Focus** calls reset, clears turns and reloads the empty focus.
- AI settings gain `tokenCeiling` and `compactionMode` controls; saving updates `ai.json` and the
  active session.
- HUD `↗` passes the latest assistant `seq`; the drawer opens, scrolls that `[data-seq]` into view
  and highlights it. No focus stealing in the terminal.

## Edge cases

- Two asks racing: the session insert is transactional; the UI aborts the prior request. A stale
  response keyed by `assistantSeq` is ignored if a newer ask started.
- A model failure marks the placeholder `interrupted`, leaves the user message, and returns the
  existing error shape.
- A scope with no session creates one lazily.
- A project forget deletes sessions/messages, never orphans them.
- `@m99` with no message inserts the text and the model can recall nothing; the server returns an
  empty recall with a note.
- A recall of ids inside the hot window is tagged `inHotWindow` and still returned (the spec says
  tag, not omit).
- Images are never persisted (only the text turn and a `viewport: true` flag in the UI turn).

## Tests

- Store: monotonic seq, status transitions, scope isolation, reset, settings, recall shapes,
  forget cascade, seeding history once.
- Assistant: budget layers/order, hot-window trimming, action stripping, hint dedupe/limit,
  culture extraction, recall parser (all shapes + invalid), max-round guard, response ids.
- Routes: session GET/reset/settings, scoped isolation, ask persists one user+assistant, failure
  marks interrupted.
- UI: hydration mapping, `@mN` insertion, pending chip reconstruction, settings state, HUD expand
  target.

# PRD-TRD — isolated session runtime and follow-up messages

Pack: `session-runtime`
Route: feature-pipeline
GRILL: `docs/features/session-runtime/GRILL-session-runtime.txt`
Contract: `docs/contract/rust-api.md` (session/inbox additions)

## Why

Session ownership is spread across `crates/fnscope-store` tables,
`crates/fnscope-server/src/lib.rs` handlers, `agent/turns.rs`,
`agent/opencode.rs`, `watchers.rs`, and the browser's
`AssistantProvider.tsx` / `session.ts` / `scopes.ts`. Two turns can appear open
at once, scope ids are only session-local, and the UI cannot submit a message
while a turn is active. OpenCode V2 solves the corresponding problem with a
durable session inbox (pending inputs outside history until delivery), explicit
`queue`/`steer` delivery, and one process-local execution coordinator per
session.

## What it does

- Adds `crates/fnscope-server/src/session/` as the session module:
  - keys (`SessionKey`/`session_scope_key`), inbox admission/list/mutation,
    pending pump, and snapshot hydration;
  - routes for queue admission, steer/queue/cancel of pending items, and
    session snapshot include pending rows;
  - live `InboxChanged` frame on the existing per-session stream.
- Adds schema 31 `session_inbox` (durable pending human messages).
- `queue`: waits for the active main turn; delivers FIFO as normal turns.
- `steer`: takes priority over queued items; if main is active human, the pump
  cooperatively cancels it at the next boundary (next streamed frame for
  built-in SSE, or in-flight step completion for non-streaming/opaque backends;
  partial output preserved), waits for release, then runs the steered prompt.
  If a watcher is active, human preemption applies. If idle, it starts
  immediately.
- Existing direct `POST .../assistant` keeps its 409 overlap guard.
- UI: composer stays usable while busy; sending while busy adds a queued pending
  item; queue strip above the composer shows pending cards with delivery badge,
  `Steer` and `Remove`; polling/SSE/snapshot keep pending rows synchronized.

## API

- `POST /api/scopes/{id}/assistant/inbox` body is `AssistantRequest` plus
  `delivery: "queue" | "steer"` (default `queue` when omitted). Returns 200
  `{ ok: true, pending: PendingInput, sessionId }`; 404 unknown scope; 400 bad
  request.
- `GET /api/scopes/{id}/assistant/inbox` -> `{ pending: PendingInput[] }`.
- `POST /api/scopes/{id}/assistant/inbox/{item_id}/steer` -> `{ ok:true, pending }`.
- `POST /api/scopes/{id}/assistant/inbox/{item_id}/queue` -> `{ ok:true, pending }`.
- `POST /api/scopes/{id}/assistant/inbox/{item_id}/cancel` -> `{ ok:true, cancelled:true }`.
- `GET /api/scopes/{id}/assistant/session` -> `{ session, messages, pending }`.
- `StreamEvent` gains `kind: "InboxChanged"` with payload `{ pending: number }`
  and `scopeId: ""` (session-level), filtered only by session id.
- `AssistantRequest` unchanged (new route carries delivery); `AssistantSessionResponse`
  adds `pending` (`#[serde(default, skip_serializing_if = "Vec::is_empty")]`).

## Store (schema 31)

```sql
session_inbox(
  id TEXT PRIMARY KEY,
  assistant_session_id TEXT NOT NULL REFERENCES assistant_sessions(id) ON DELETE CASCADE,
  project_scope_id TEXT NOT NULL,
  owner_key TEXT NOT NULL,
  seq INTEGER NOT NULL,
  delivery TEXT NOT NULL, -- queue | steer
  text TEXT NOT NULL,
  request_json TEXT NOT NULL,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  UNIQUE(assistant_session_id, seq)
)
```

Store helpers: `admit_session_inbox`, `list_session_inbox`,
`update_session_inbox_delivery`, `cancel_session_inbox`,
`promote_session_inbox` (delete one row inside a transaction, steer first then
FIFO queue), `get_session_inbox`, plus cascade cleanup on project forget via
assistant_sessions FK. Startup resumes pending rows.

## Session module invariants

- Pending rows are durable and outside transcript until delivery.
- Per session `seq` orders queue items; steers are selected before queues at a
  delivery boundary; only one pump drains one session at a time.
- A delivered row is removed and its request runs through the normal turn path;
  a cancelled row is removed without a model call.
- Existing direct turn overlap still returns 409; pending admission does not.
- Snapshot pending + messages come from the same SQLite connection transaction
  point; SSE InboxChanged only asks clients to refresh the snapshot.

## Non-goals

- Intra-turn step injection into opaque OpenCode sidecars (documented safe
  turn-boundary steer adaptation instead).
- Drag reordering, inline queue editing, attachments/vision on pending rows,
  watcher direct-session queueing, revert/rollback file snapshots.

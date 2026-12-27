# PRD-TRD — server-owned assistant turns and watcher queueing

Pack: `turn-controller`
Route: feature-pipeline
GRILL: `docs/features/turn-controller/GRILL-turn-controller.txt`
Contract: `docs/contract/rust-api.md` §28, §30, §53

## Why this exists

Today an assistant turn exists only while an HTTP request is open. Ownership is split
between a browser-local `busy` flag, the HTTP connection, an in-memory project-root
`AssistantTurnGate`, monotonic assistant message seqs, execution scopes and an OpenCode
session binding. Watcher auto-continue calls the normal assistant route in the
background; two watcher countdowns or a human message can collide on the main
conversation. The second request gets `409 Conflict` before persistence, which prevents
corruption but makes the second watcher auto-continue fail permanently with a
`dispatch_failed` stop/finding. Cancel also cancels every live run in the project, not a
specific turn.

## What it does

- Every accepted assistant turn is a durable **Turn** with a unique `trn_<hex>` id and
  records the owning conversation key `(project_scope_id, owner_key)`, origin, owner
  kind, status, timestamps, assistant session/message seqs and scope id.
- A conversation runs at most one turn at a time.
- Human turns on the main conversation never queue behind watcher turns:
  - an active human turn makes a second human request return `409 Conflict` before
    archiving anything or calling a model;
  - an active watcher auto-continue is cancelled, queued watcher auto-continues are
    dropped with a `human` stop notice, and the human turn runs once the active lease
    releases.
- Watcher auto-continue prompts that fire while the main conversation is busy are
  queued FIFO. On dequeue they are revalidated (profile exists, profile and project state
  enabled, mode `auto_continue`, turn cap allows a turn, non-empty prompt); stale queued
  prompts stop without a model call. Real model/route failures still record
  `dispatch_failed` and `watcher-auto-continue-failed`.
- Watcher verdict wakes, manual runs and direct chat use the watcher's own conversation
  key and serialize only within that watcher; different watchers remain independent.
- Assistant responses include `turnId`; live SSE frames include `turnId`; scope-event
  responses include `turnId` when the scope belongs to a known turn.
- `POST /api/scopes/{id}/turns/{turn_id}/cancel` cancels only that turn (active token or
  queued entry). The legacy `POST /api/scopes/{id}/assistant/cancel` remains a
  project-wide fallback.
- `GET /api/scopes/{id}/assistant/status` returns the active and queued main
  conversation turns.
- After a clean final turn, watcher wake cycles run detached and serialized per project.
  The main turn finishes and releases its conversation lease before watcher wakes complete,
  so a slow or retrying watcher cannot delay the assistant response or block the next human
  ask.
- The UI captures the live `turnId` from responses/SSE and uses the turn-targeted cancel
  route for Stop when known, falling back to the legacy route for older servers.

## Behavioral scenarios (simulation contract)

1. Two watcher countdowns expire while the main conversation is busy: both dispatches
   queue, neither records `dispatch_failed`; after the active turn finishes they run in
   FIFO order and each archives its normal watcher-origin turn.
2. A watcher auto-continue is queued while its profile/scope is disabled before dequeue:
   no model call occurs, the queued turn finishes cancelled, and a stop notice records
   the disabled state.
3. A human sends while a watcher auto-continue is active and another is queued: both
   watcher dispatches receive `human` stop notices, the human turn runs after the active
   watcher lease releases, and no watcher-origin turn is archived after the human turn.
4. Two human requests race on the main conversation: one starts, the other returns 409
   before archiving any message or creating an assistant session.
5. Watcher A and watcher B direct wakes run in their own conversations without blocking
   each other; cancelling watcher A's turn id does not cancel watcher B or the main turn.
6. Live SSE frames and assistant responses for a turn carry the same `turnId`, and
   scope-event requests for that turn report it.

## Technical design

### Store (schema 30)

Add table:

```sql
turns(
  id TEXT PRIMARY KEY,                 -- trn_<hex>
  project_scope_id TEXT NOT NULL,      -- canonical project root
  owner_key TEXT NOT NULL,             -- main | watcher:<id> | ...
  origin TEXT,                         -- NULL for human, watcher:<id> for watcher
  owner_kind TEXT NOT NULL,            -- human | watcher | system
  status TEXT NOT NULL,                -- queued | running | completed |
                                       -- interrupted | failed | cancelled
  queued_at TEXT NOT NULL,
  started_at TEXT,
  finished_at TEXT,
  assistant_session_id TEXT,
  user_seq INTEGER,
  assistant_seq INTEGER,
  scope_id TEXT,
  error TEXT,
  updated_at TEXT NOT NULL
)
```

Indexes on `(project_scope_id, owner_key)` and `(assistant_session_id, scope_id)`.
Store helpers create/update/finish turns, bind a turn to an archived session/messages/
scope, list active/queued turns, and mark dangling running turns interrupted on startup.
Existing tables and history are preserved; schema 30 is additive.

### Server TurnController

New `crates/fnscope-server/src/agent/turns.rs` module. It owns:

- active turn per conversation key and a FIFO queue per conversation key;
- one `CancelToken` per turn (shared with `AgentRuns`);
- a `tokio` waiter for queued turns;
- optional `Arc<Store>` for durable turn rows;
- status snapshots for the HTTP status route.

Public seam (in-process):

```rust
enum OwnerKind { Human, Watcher, System }
enum SubmitDecision { Started(TurnLease), Busy { active: TurnInfo }, Queued { turn_id, position } }
impl TurnController {
    fn preempt_watchers(&self, project: &str, owner_key: &str) -> Vec<String>;
    fn start_human(...) -> Result<TurnLease, TurnInfo>;
    fn acquire_queued(...) -> ... // async waiter resolved when the prior turn releases
    fn cancel_turn(&self, turn_id: &str) -> bool;
    fn cancel_project(&self, project: &str) -> usize;
    fn status(&self, project: &str, owner_key: &str) -> ConversationStatus;
}
```

`TurnLease` releases the conversation slot on every return path via `Drop`, activates
the next queued turn and wakes its waiter, and writes the final turn status. A lease is
bound to the archived assistant session/message/scope when the turn starts. The engine
`AgentRuns` registry registers the same cancel token so legacy project cancellation still
works.

### Routing

- `answer_in_scope` resolves origin: watcher-origin calls are watcher auto-continue
  requests into the main conversation; all other calls are human turns. Human requests
  preempt watcher turns for the main conversation and use `start_human`; watcher
  entries use the queued path and are invoked from `dispatch_watcher_auto_continue` after
  revalidation.
- `run_watcher_wake` and `run_watcher_chat` acquire a queued unit in the watcher's own
  conversation key before spawning blocking watcher work, passing the cancel token and
  turn id.
- `persist_ask_start` and watcher wake/chat bind the turn after archiving messages and
  opening the scope. Stream scope binding attaches the turn id so `StreamEvent.turnId`
  is populated without changing every engine input struct.
- OpenCode exclusivity is enforced by the conversation lease; `ensure_session` is only
  called while holding it.
- `AgentRuns::register` registers an existing cancel token; `begin` stays for tests and
  lower-level compatibility.

### HTTP

- `AssistantResponse` adds optional `turnId`.
- `StreamEvent` adds optional `turnId` (serialized as `turnId`).
- `ScopeEventsResponse` adds optional `turnId`.
- `POST /api/scopes/{id}/turns/{turn_id}/cancel` -> `{ok, cancelled: bool}` (404 unknown
  scope/turn mismatch).
- `POST /api/scopes/{id}/assistant/cancel` remains available and reports live cancelled
  count as before.
- `GET /api/scopes/{id}/assistant/status` -> `{activeTurn?, queued: [...]}` for the main
  conversation.

### UI

- `AssistantProvider` captures `turnId` from the ask response or the live SSE frame for
  the active ask; Stop calls the turn-targeted cancel route when a turn id is known, else
  the legacy cancel route. Optimistic bubble restore on 409 remains.
- Types/API clients add `turnId` and the turn cancel/status endpoints; UI source tests
  cover the helpers/wiring. Rebuild committed `ui/dist`.

## Non-goals

- True parallel turns inside one conversation or per-turn OpenCode sessions.
- Durable queued watcher requests across server restarts (active turn rows are durable;
  queued watcher requests remain in memory, consistent with ephemeral countdowns).
- Full composer/queue UI redesign.
- Changing watcher read-only policy, model selection, finding rules or find/chat content.

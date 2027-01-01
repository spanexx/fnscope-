# PRD-TRD — watcher coordination and liveness

Status: Implemented (2027-01-01, schema 38; design locked in GRILL)

## Problem

The planning supervisor (`builtin-planning`) and implementation-flow supervisor
(`builtin-flow`) run independently on every clean final seal. Each can return a
`next_prompt`; in `auto_continue` mode each schedules its own countdown and
dispatches its own turn. There is:

- no shared liveness state (idle / checking / waiting / driving / stale);
- no claim on a work item (for example patch 3);
- no state-freshness check at dispatch time;
- no project-level guarantee that only one watcher prompt drives a turn;
- no dedupe when two watchers propose the same work with different wording.

The screenshot pair shows flow supervisor reporting patch 3 done (m20) followed
by planning supervisor proposing the same patch 3 implementation (m21).

## Goals

1. Two or more enabled watchers can supervise one project without issuing
   duplicate or stale automatic prompts.
2. Every pending prompt has an owner, a typed intent and a state fingerprint.
3. A stale claim is visibly superseded rather than silently dispatched.
4. Watcher liveness is visible in API and UI, including after a process crash
   (stale lease expiry) and server restart.
5. The design is a black-box coordinator usable by today's in-process server and
   the future persistent daemon.

## Black-box modules

### `WatcherIntent` (pure, in `fnscope-model` or a new `fnscope-watcher` crate)

- Input: watcher verdict findings, `next_prompt`, current goal + plan snapshot.
- Output: `Vec<WatcherIntent>` with:
  - `key`: canonical stable key, e.g. `patch:<plan_id>:<patch_id>`,
    `goal-coverage:<goal_revision>:<area_id>`, `annotation:<id>`,
    `freeform:<sha256(normalized prompt)>`;
  - `kind`: `patch | goal-coverage | plan | annotation | freeform`;
  - `target_id`;
  - `action`: `implement | link-blueprint | update-plan | review | freeform`;
  - `observed`: state fingerprint (goal revision, plan updatedAt/revision,
    patch status/schemaIds/draftIds/goalRefs, linked changes count);
  - `prompt`: normalized text or structured instruction;
  - `priority`: error > warn > info; flow finding for patch work outranks a
    planning suggestion for the same patch;
  - `source_watcher_id`.
- Deterministic target inference uses stable finding keys first, then an
  explicit patch id, patch title, or `patch N` ordinal mentioned in
  `nextPrompt`; unmatched prompts stay freeform (hashed normalized text).
  Targets are validated against the current plan snapshot; unknown/stale
  targets fail closed to a human prompt/stale stop.

### `WatcherStateView` (pure projection)

- Reads goal + plan + patch links + annotation counts.
- Methods: `fingerprint(intent) -> String`, `freshness(observed) ->
  Fresh | Stale(reason) | Satisfied(reason)`.
- `Satisfied` if the target patch is `done`, or the goal area is already
  covered, or the linked work already exists.
- `Stale` if the goal revision, plan content or target patch fields changed
  since `observed`.

### `WatcherBoard` (store-backed facade on `Store`)

- Delivered as `fnscope-store::watcher_claims` (`watcher_claims` store methods,
  schema 38) with the server freshness adapter in
  `crates/fnscope-server/src/watchers/coordination.rs`.
- Owns durable rows in the `watcher_claims` table (schema 38).
- Public operations, each one atomic transaction:
  - `propose(project, intent, watcher_id) -> Proposed | Duplicate(owner) | Rejected(reason)`;
  - `schedule(project, claim_id, countdown_seconds) -> Claim`;
  - `heartbeat(project, claim_id, generation) -> bool`;
  - `claim_dispatch(project, claim_id, generation) -> DispatchGuard | Lost`;
  - `complete(project, claim_id, generation, outcome) -> bool`;
  - `supersede(project, claim_id, reason) -> bool`;
  - `expire_stale(project, now, ttl) -> Vec<ExpiredClaim>`;
  - `active(project) -> Vec<ClaimView>` and `watcher_presence(project)`.
- Claim states: `proposed -> scheduled -> dispatching -> running -> done`
  with terminal `superseded | expired | failed | cancelled`.
- One `dispatching|running` claim per `project_scope_id`; one active
  (proposed/scheduled/dispatching/running) claim per `intent_key`.
- Fencing: every mutation includes `generation`; a stale generation loses.
- TTL: heartbeat every 5 s, lease expires after 30 s (values configurable).
- No LLM calls and no sleeps inside the board.

### `WatcherCoordinator` (orchestrator in `crates/fnscope-server/src/watchers/`)

- Dependencies: store, `WatcherBoard`, `WatcherStateView`, presence notifier,
  turn dispatcher, clock/sleeper trait for tests.
- Inputs: clean final seal, manual run, countdown expiry, turn completion,
  watcher profile change, server startup.
- Flow after a final seal:
  1. Run enabled watchers' deterministic checks + bounded read-only turns
     (existing wake lane, one project at a time).
  2. Parse verdicts; reject `halt` project-wide (existing veto).
  3. Build intents via `WatcherIntent`; call `board.propose` for each.
     Duplicates are recorded as `deduped` notice and do not create countdowns.
  4. For each accepted auto-continue intent, revalidate `freshness`; only
     `Fresh` intents get a countdown. `Satisfied`/`Stale` are recorded and
     never dispatched.
  5. At countdown expiry, re-read state and profile; call `claim_dispatch`.
     If stale/satisfied/lost generation, cancel with a visible stop reason.
  6. Dispatch one coalesced prompt under the project execution lease; attach
     `claim_id` to the turn. Heartbeat while the turn runs; release on turn
     finish and write outcome back to the board.
  7. After a turn, re-evaluate remaining queued claims against the new state.
- Manual checks / human chat do not create claims; they mark watcher presence
  busy/idle for observability only.

### `WatcherPresence` (in-memory fast path)

- Extended with `WatcherHeartbeat { state, active_claim_id, active_turn_id,
  last_seen_at }` and `stop_reason` additions: `deduped`, `superseded`,
  `stale`, `claim_lost`, `expired`.
- UI polls existing watcher list; watcher rows carry additive `claim` data and
  stop notices for `deduped | stale | satisfied | claim_lost | superseded |
  expired`, rendered with labels/tones in the existing supervisor sidebar,
  sticker and session tab (no new dialog control).
- On restart `AppState::new` expires all active claims and records a
  human-visible `expired` stop notice; no automatic prompt is replayed.

## Data model (proposed schema bump)

```sql
CREATE TABLE IF NOT EXISTS watcher_claims (
    project_scope_id TEXT NOT NULL,
    claim_id TEXT PRIMARY KEY,
    intent_key TEXT NOT NULL,
    kind TEXT NOT NULL,
    target_id TEXT NOT NULL DEFAULT '',
    action TEXT NOT NULL,
    prompt TEXT NOT NULL,
    prompt_hash TEXT NOT NULL,
    source_watcher_id TEXT NOT NULL,
    state_fingerprint TEXT NOT NULL,
    priority INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL,
    generation INTEGER NOT NULL DEFAULT 1,
    countdown_seconds INTEGER,
    scheduled_at TEXT,
    deadline_at TEXT,
    claimed_at TEXT,
    heartbeat_at TEXT,
    expires_at TEXT,
    turn_id TEXT,
    outcome TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS watcher_claims_project_status
    ON watcher_claims(project_scope_id, status);
CREATE UNIQUE INDEX IF NOT EXISTS watcher_claims_active_intent
    ON watcher_claims(project_scope_id, intent_key)
    WHERE status IN ('proposed','scheduled','dispatching','running');
```

The exact migration number follows the current schema version at implementation
time. Old claims are read-only history after terminal state.

## API and UI

- `GET /api/scopes/{id}/watcher-board` returns active claims, recent terminal
  claims (bounded), and per-watcher presence.
- `WatcherScopeView` gains additive `presence` and `claim` fields.
- `WatcherRun`/verdict keeps `nextPrompt` compatible; optional structured
  `targets` are additive.
- UI: supervisor strip/sticker shows alive dot + `checking`, `waiting 12s`,
  `driving`, `stale`; pending prompt card shows the owning watcher and any
  deduped watcher names. A suppressed prompt displays its stop notice instead of
  a countdown.
- No new fake controls: manual Run check and chat remain unchanged.

## Loopholes and guardrails

| Loophole | Guardrail |
| --- | --- |
| Two prompts for same patch with different wording | Canonical intent key from target; deterministic findings first; freeform hash fallback only. |
| Stale prompt fires after another watcher/turn changed state | Fingerprint revalidation at proposal, schedule expiry and dispatch. |
| Process crash leaves forever-running claim | Heartbeat + TTL; startup `expire_stale`; no replay of expired prompts. |
| Two workers dispatch at once | Single coordinator + store transaction claims one `running` lease per project; fencing generation prevents stale writers. |
| Lock held across LLM/turn | Board transactions are short; coordinator never holds DB locks while awaiting a turn. |
| LLM invents patch id or state | Targets validated against current plan snapshot; unknown => no auto-continue. |
| High-priority intent starves others | Claims are terminalized after a turn; queue ordered by priority then age; cap pending claims. |
| Duplicate proposals after repeated finals | Same active intent dedupes; repeated rejected/superseded intents become a no-progress stop for the human. |
| Watcher disabled/deleted mid-countdown | Re-read profile at expiry/dispatch; cancel with visible reason. |
| Human takes over | Existing presence `human_preempt` plus cancel pending claims for that project; manual activity pauses countdowns. |
| Different projects contend | Claims and execution leases are scoped per `project_scope_id`; projects run independently. |

## Acceptance criteria

1. Flow + planning watchers on the same patch produce one countdown/prompt; the
   other watcher shows `deduped` with the owner name.
2. After patch is marked done (or plan revision changes), a pending countdown
   from an earlier verdict is cancelled as `stale`/`satisfied` with no turn.
3. A second watcher prompt for another intent waits, revalidates after the first
   turn, and only dispatches if still fresh.
4. Killing the server mid-countdown/claim leaves no automatic replay; after
   restart the board shows the claim expired and a human-visible notice.
5. Concurrent test dispatches cannot acquire two running claims for one project.
6. Existing manual watcher check/chat, halt veto, turn caps and presence pause
   behavior continue to pass.
7. UI shows watcher presence and claim owner without layout overflow.

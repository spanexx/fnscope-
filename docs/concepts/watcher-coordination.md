# Watcher coordination and liveness

Status: implemented 2027-01-01 (schema 38) in `WatcherIntent`/`WatcherStateView`,
the store `watcher_claims` board, the server coordination adapter, and the
watcher routes/UI stop labels.

## Why

Watchers are independent read-only supervisors that inspect one project and may
propose a next prompt. Today each enabled watcher schedules and dispatches its
own prompt. Two built-in supervisors can therefore react to the same project
state and ask the assistant to implement the same patch twice, or dispatch a
prompt that became stale while another watcher's turn was running.

The fix is not a smarter prompt. It is a black-box coordination layer with
explicit identities, liveness, claims and state revalidation.

## Boundary map

```
fnscope-model
  WatcherIntent (pure)
      │ intents + state fingerprint
      ▼
fnscope-store
  WatcherBoard (durable leases, atomic claim/fence)
      │ claim view
      ▼
fnscope-server::watchers
  WatcherStateView (freshness against goal/plan)
  WatcherCoordinator (single scheduler; no LLM calls)
  WatcherPresence (ephemeral UI fast path + heartbeats)
      │ one dispatch per project execution lease
      ▼
assistant turn / existing WatcherRun + StopView views
```

### `WatcherIntent` (pure)

Inputs: watcher verdict findings, optional structured verdict `target`, the
current goal and plan snapshot. Output: typed intents with canonical key,
target, action, priority, source watcher and `observed` state fingerprint.

- Patch work: `patch:<plan_id>:<patch_id>`.
- Goal coverage: `goal-coverage:<goal_revision>:<area_id>`.
- Plan staleness: `plan:<goal_revision>:<plan_id>`.
- Annotations: `annotation:<id>`.
- Freeform fallback: `freeform:<sha256(normalized prompt)>`; this only dedupes
  identical text and never auto-continues when target inference is ambiguous.

Stable deterministic finding keys are preferred over LLM text. An LLM-provided
target is validated against the snapshot; unknown IDs fail closed to a human
prompt rather than auto-continue.

### `WatcherStateView` (pure)

Computes a fingerprint of the fields that determine whether proposed work is
still needed: goal id/revision, plan id/updatedAt/revision, target patch
status/goalRefs/schemaIds/draftIds, linked work counts. `freshness(observed)`
returns:

- `Fresh`: claim may continue;
- `Satisfied`: work is already done (for example patch status `done` or goal
  area covered);
- `Stale(reason)`: fingerprint changed or target disappeared.

### `WatcherBoard` (durable facade)

Store-backed state machine with short atomic transactions:

```
proposed ──schedule──▶ scheduled ──countdown + fresh──▶ dispatching ──▶ running ──▶ done
    │                       │                                  │             │
    └──── duplicate/supersede/stale/expire/cancel/fail ─────────┘             └──▶ failed
```

- One active (non-terminal) claim per `(project_scope_id, intent_key)`.
- One `dispatching|running` claim per project (project execution lease).
- Each mutation checks a monotonic `generation` (fencing); a stale worker
  cannot dispatch or complete another generation's claim.
- Every claim carries `heartbeat_at` and `expires_at`; a running turn renews
  its lease. Expired claims are terminal and never replayed.
- `propose` is idempotent by intent key and returns the current owner when a
  duplicate arrives.
- `claim_dispatch` is the single transaction that moves a fresh scheduled claim
  to `dispatching` under the project lease; failure returns `Lost` with reason.

### `WatcherCoordinator`

The only component allowed to schedule auto-continue countdowns and dispatch
watcher prompts. It never calls an LLM and never holds a database lock across
an await or turn.

Flow:

1. After a clean final seal (or manual event), run watcher checks/turns as
   today, serialized per project.
2. Parse verdicts; collect all results before scheduling. A `halt` still vetoes
   every auto-continue for that seal.
3. Convert each actionable verdict to intents and call `board.propose`.
   Duplicates become visible `deduped` notices naming the owner.
4. Revalidate freshness; only `Fresh` intents get a countdown. `Satisfied` and
   `Stale` intents are recorded with stop reasons and never scheduled.
5. At countdown expiry, revalidate state and profile, then `claim_dispatch`.
   Lost races/freshness failures cancel with a visible reason.
6. Coalesce compatible prompts for one intent into one prompt (deterministic
   flow finding wins over a planning suggestion for the same patch), dispatch
   under the project lease, heartbeat while the turn runs, and write the
   outcome back to the board.
7. On turn completion, re-evaluate queued claims against the new state; stale
   ones are superseded before they can fire.

Manual runs and human chat stay outside auto-coordination; they mark presence
busy/idle for observability only.

### Presence (liveness)

`WatcherPresence` keeps the ephemeral UI fast path and adds per-watcher
heartbeat:

- `idle`, `checking`, `waiting` (with countdown), `driving` (with claim/turn),
  `stale`/`expired`.
- Stop reasons extend with `deduped`, `superseded`, `stale`, `claim_lost`,
  `expired`.

On restart, the board expires all non-terminal claims and presence records a
human-visible notice. Nothing replays automatically.

## Loopholes and guardrails

- **Same work, different wording** — canonical intent from typed target/finding
  keys, not text similarity; freeform hash only exact duplicates.
- **Prompt computed before another turn changed state** — fingerprint
  revalidation at proposal, countdown expiry and dispatch.
- **Crash leaves a claim live forever** — TTL + heartbeat; startup expiry; no
  replay.
- **Two dispatches at once** — single coordinator, store-enforced unique active
  intent and project running lease, fencing generation.
- **Lock held across model call** — only short store transactions; coordinator
  uses an explicit grant/guard.
- **LLM invents target/state** — validate targets against current snapshot;
  unknown/ambiguous => no auto-continue.
- **Repeated stale proposal loops** — same intent proposals without a state
  change become a no-progress stop; human decides.
- **Unrelated patches starve** — queue ordered by priority then age; bounded
  pending claims; projects independent.
- **Human takeover/disable mid-countdown** — re-read profile and human presence
  at each transition; cancel visibly.

## Scaling to the persistent service

The coordinator/board pair is intentionally process-agnostic: a long-lived
daemon owns the tick loop and SQLite store while UI/CLI just read board
snapshots and send manual commands. Multiple assistant surfaces (browser,
desktop, CLI) never schedule watchers directly. See
`docs/concepts/persistent-service.md`.

## Non-goals

- No orchestrator dashboard, subagent UI redesign or new watcher profiles.
- No change to read-only enforcement or bounded watcher turns.
- No automatic prompt replay after restart.

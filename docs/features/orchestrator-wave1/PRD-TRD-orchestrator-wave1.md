# PRD-TRD — Wave 1 orchestrator foundation (2027-01-02, schema 39)

Pack: `orchestrator-wave1`
Route: feature-pipeline (delegated Wave 1 brief)
GRILL: `docs/features/orchestrator-wave1/GRILL-orchestrator-wave1.txt`
Contract: `docs/contract/rust-api.md` §68

## Outcome

The durable orchestrator kernel gets a safe restart boundary, a durable clock/receipts ledger,
consistent engine capabilities and guidance, and target-session metadata on waits/questions,
while canonical vocabulary separates the future Global Orchestrator from the per-project Project
Conductor.

## Behavior

### Recovery safety
- Startup calls `suspend_dangling_turns` through `TurnController::new` and `suspend_all` for
  subagents; it never calls auto-resume. Suspended turns remain `suspended` with request
  checkpoints; `GET /api/scopes/{id}/turns/suspended` reports `checkpointSummary` derived from a
  stored summary or request question/origin.
- `POST /api/scopes/{id}/turns/{turn_id}/resume` and `.../discard` remain the explicit recovery
  actions. In-process OpenCode sidecar failure retry stays bounded at 3 attempts while the
  process is alive; a process restart parks the turn instead.

### Clock and work receipts (schema 39)
- `work_receipts`: append-only `id, project_scope_id, kind, actor, summary, payload_json,
  created_at`; kinds `last_edit | last_test_pass | last_watcher_nudge | last_user_input |
  last_worker_run`; empty scope key = global.
- `cadence_counters`: `(scope_key, counter_key, value, updated_at)` primary key
  `(scope_key, counter_key)`.
- `append_work_receipt` increments `receipts.total` and `receipts.<kind>` for scope and global.
- `clock_snapshot_at`/`clock_snapshot` return `now`, `localTime`, `timezoneOffset`, `scopeKey`,
  latest receipt per kind with `ageSeconds`, scope `counters` and `globalCounters`; query only.
- `Store::forget` deletes project receipts/counters for canonical and derived scope keys.
- Prompt context gets a low-priority `clock` section; `clock.get` tool returns the snapshot and
  is allowed in plan mode; receipt hooks cover human input, file edits, watcher nudges, worker
  runs and passing test-like shell commands.

### Naming and mode lock
- Global Orchestrator = system-wide target; Project Conductor = per-project main session.
  `agent_sessions` main label is `Project Conductor`; guidance prompts say Project Conductor.
- Modes are `plan | build`; legacy `orchestrator` scope mode reads as `build` in compaction
  scope scaffolding; contract comments updated.

### Engine capability alignment
- `EngineCapabilities.subagents`: builtin true, OpenCode true, external manifest-declared.
- `guidance.rs`: `SubagentMode::{None, FnscopeTools, Native}`, `conductor_rules`, `shared_rules`,
  `native_guidance_for_engine`; builtin prompt assembly emits shared + conductor rules based on
  advertised tools; OpenCode uses Native; external uses Native only when manifest says subagents.
- Images: early `assistant_entry::image_engine_error` rejects when active engine capabilities
  .images is false; external NDJSON request includes `image`; builtin vision model check remains.
- External sub-agent parity contract: capabilities/guidance only in Wave 1; external `agent.spawn`
  durable tools are not exposed via MCP bridge; durable external child rows are future work.

### Wait/question target metadata
- `session_waits.owner_key` and `ask_user_questions.owner_key` (default `main`) are derived from
  the target `assistant_sessions.owner_key` at insert; existing `assistant_session_id` remains
  the session id. Tool payloads and list routes expose additive `sessionId` and `ownerKey`.

## Interfaces

```rust
pub const GLOBAL_SCOPE_KEY: &str = "";
pub const RECEIPT_LAST_EDIT: &str = "last_edit";
pub const RECEIPT_LAST_TEST_PASS: &str = "last_test_pass";
pub const RECEIPT_LAST_WATCHER_NUDGE: &str = "last_watcher_nudge";
pub const RECEIPT_LAST_USER_INPUT: &str = "last_user_input";
pub const RECEIPT_LAST_WORKER_RUN: &str = "last_worker_run";
pub const WORK_RECEIPT_KINDS: [&str; 5];

pub struct WorkReceipt { pub id: String, pub project_scope_id: String, pub kind: String,
    pub actor: Option<String>, pub summary: String, pub payload_json: String,
    pub created_at: String }
pub struct CadenceCounter { pub scope_key: String, pub counter_key: String, pub value: i64,
    pub updated_at: String }
pub struct ReceiptDelta { pub kind: String, pub at: String, pub age_seconds: i64,
    pub actor: Option<String>, pub summary: String, pub payload_json: String }
pub struct ClockSnapshot { pub now: String, pub local_time: String, pub timezone_offset: String,
    pub scope_key: String, pub receipts: Vec<ReceiptDelta>,
    pub counters: Vec<CadenceCounter>, pub global_counters: Vec<CadenceCounter> }
```

Methods: `append_work_receipt`, `list_work_receipts`, `increment_cadence_counter`,
`get_cadence_counter`, `list_cadence_counters`, `clock_snapshot_at`, `clock_snapshot`.

```rust
pub enum SubagentMode { None, FnscopeTools, Native }
pub fn conductor_rules(mode: SubagentMode) -> &'static str;
pub fn shared_rules() -> &'static str;
pub fn native_guidance_for_engine(mode: &str, subagent_mode: SubagentMode, tool_mode: ToolMode) -> String;
```

## Non-goals

Daemon/service lifecycle, auth tokens, global skills, worker registry/leases, durable external
child-session rows, OS perception/input/accessibility.

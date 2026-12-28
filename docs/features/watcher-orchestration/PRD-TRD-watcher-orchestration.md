# PRD-TRD — persistent read-only watchers (Phase 4)

Pack: `watcher-orchestration`
Route: feature-pipeline
GRILL: `docs/features/watcher-orchestration/GRILL-watcher-orchestration.txt`
Contract: `docs/contract/rust-api.md` §53

## Outcome

Configurable, persistent, read-only watcher sessions with a manual check that stages its
next prompt for review.

## Behavior

- A watcher profile names its engine, model, thinking, standing instructions, allowed
  tools, mode (`nudge | auto_continue | audit_only`), countdown seconds (stored, unused
  in this item), presence awareness, max consecutive turns and a persistent session
  policy with **Reset session**.
- One profile can be enabled per project; enabling maps a persistent session
  (`agent_sessions` owner `watcher:<id>`, supervised).
- **Run check now** runs the five deterministic zero-token checks over the project:
  empty schemas (`schema-empty:*`, warn), dangling schema relations
  (`schema-relation-dangling:*`, error), dangling draft edges (`draft-edge-dangling:*`,
  error), unreviewed graph changes (`graph-unreviewed`, info) and active annotations
  (`annotations-active`, info). Info-only findings never escalate to a nudge or a staged
  prompt; warnings nudge and errors halt. A recent-failures check is not part of v1. It stores
  any findings and returns a verdict plus a staged digest prompt. It never sends a turn.
  Waking an LLM watcher session and the countdown are the next item (`WATCHERS-PLAN.md`).

## Loop breaker (discovery fix, 2026-12-28)

- Automatic watcher wakes run only after a non-watcher-origin final seal; a watcher-origin
  auto-continue final never wakes watchers again, so one human turn starts at most one round.
- `verdict_for` treats info-only findings as `complete` (no prompt), warnings as `nudge` and
  errors as `halt`.
- Before persisting an automatic verdict, the combined unresolved `(key, severity)` finding set
  is compared with the watcher's previous open findings, ignoring internal `watcher-*` sentinel
  keys; an identical non-empty set halts with `watcher-no-progress` and clears `nextPrompt`.
  Manual runs never self-brake.
- A model `nudge`/`continue` whose own findings are all `info` (and whose merged findings stay
  info-only) completes with no staged prompt; info-only work is never auto-dispatched.
- Partial `PUT /api/watchers/{id}` preserves every absent field, including `mode`; explicit
  valid modes still update and present blank `model`/`thinking` still clears overrides.

## Store (schema 27)

```rust
pub const STORE_SCHEMA_VERSION: i64 = 27;

pub struct WatcherProfile {
    pub id: String, pub name: String, pub enabled: bool,
    pub engine_id: String, pub model: Option<String>, pub thinking: Option<String>,
    pub instructions: String, pub allowed_tools_json: String,
    pub mode: String, pub countdown_seconds: i64, pub presence_aware: bool,
    pub max_consecutive_turns: i64, pub session_policy: String,
    pub created_at: String, pub updated_at: String,
}
pub struct WatcherScopeState {
    pub project_scope_id: String, pub watcher_id: String, pub enabled: bool,
    pub last_session_id: Option<String>, pub consecutive_turns: i64,
    pub last_finding: Option<String>, pub updated_at: String,
}
pub struct OpenFinding {
    pub project_scope_id: String, pub watcher_id: String, pub finding_key: String,
    pub severity: String, pub title: String, pub detail: String,
    pub created_at: String, pub resolved_at: Option<String>,
}

pub fn create_watcher_profile(&self, profile: &WatcherProfile) -> Result<WatcherProfile>;
pub fn list_watcher_profiles(&self) -> Result<Vec<WatcherProfile>>;
pub fn get_watcher_profile(&self, id: &str) -> Result<Option<WatcherProfile>>;
pub fn update_watcher_profile(&self, id: &str, name: Option<&str>, enabled: Option<bool>,
    engine_id: Option<&str>, model: Option<&str>, thinking: Option<&str>,
    instructions: Option<&str>, allowed_tools_json: Option<&str>, mode: Option<&str>,
    countdown_seconds: Option<i64>, presence_aware: Option<bool>,
    max_consecutive_turns: Option<i64>) -> Result<()>;
pub fn delete_watcher_profile(&self, id: &str) -> Result<()>;
pub fn set_watcher_scope_enabled(&self, project_scope_id: &str, watcher_id: &str, enabled: bool) -> Result<()>;
pub fn list_watcher_scope_states(&self, project_scope_id: &str) -> Result<Vec<WatcherScopeState>>;
pub fn get_watcher_scope_state(&self, project_scope_id: &str, watcher_id: &str) -> Result<Option<WatcherScopeState>>;
pub fn upsert_open_findings(&self, project_scope_id: &str, watcher_id: &str, findings: &[OpenFinding]) -> Result<usize>;
pub fn list_open_findings(&self, project_scope_id: &str, watcher_id: Option<&str>) -> Result<Vec<OpenFinding>>;
pub fn resolve_open_finding(&self, project_scope_id: &str, watcher_id: &str, key: &str) -> Result<bool>;
```

Tables: `watcher_profiles`, `watcher_scope_state(project_scope_id, watcher_id, ...,
PRIMARY KEY(project_scope_id, watcher_id))`, `open_findings(..., PRIMARY KEY(project_scope_id,
watcher_id, finding_key))`. Profiles are global; scope state and findings are deleted with
the project.

## Server

- `GET|POST /api/watchers` (profiles), `PUT|DELETE /api/watchers/{id}`.
- `GET /api/scopes/{id}/watchers` -> profiles joined with this project's state.
- `POST /api/scopes/{id}/watchers/{watcher_id}/enable` body `{enabled: bool}`.
- `POST /api/scopes/{id}/watchers/{watcher_id}/run` -> runs the manual check and returns
  `{ ok, verdict, nextPrompt?, rationale, findings: [{key,severity,title,detail}], sessionId }`.
- `POST /api/scopes/{id}/watchers/{watcher_id}/reset` -> clears the mapped session.
- The run creates/updates the `watcher:<id>` `agent_sessions` row, runs one turn with
  `mode = plan`, `access = limited`, an instruction block that demands the JSON verdict,
  parses it leniently, stores findings and returns the staged prompt.
- Automatic watcher wakes omit the watcher's own prior automatic verdict turns from model
  history; an identical consecutive automatic `nextPrompt` halts with
  `watcher-repeated-prompt` instead of looping. Raw `instrument:` final text is retried by
  the controller and sealed as an error if retries are exhausted, never persisted.

## UI

- Watcher settings in AI Settings: profile list/create/edit (name, engine, model, thinking,
  instructions, allowed tools checkboxes with mutating tools locked, mode, countdown,
  presence, max turns). The model picker lists the Built-in provider catalog and the
  reasoning picker follows the chosen model's advertised levels; both default to the
  assistant configuration, and **Use assistant model** clears saved overrides (present
  blank `model`/`thinking` on `PUT /api/watchers/{id}` clears them in the store).
- Watcher sticker beside the assistant panel (outside the drawer, next to the tasks
  sticker) for the active project: enabled watcher status, **Run check now**,
  verdict/findings/stop display, countdown controls, and a **Stage** action that fills
  the composer with `nextPrompt`. Manual run notices append the first error finding
  detail. Tasks use only their side sticker; there is no duplicate tasks panel above the
  composer.
- Pure helpers in `ui/src/watchers/` (`rules.ts` facade over `tools.ts`,
  `verdict.ts`, `presentation.ts`) for verdict labels, tool allowlists and
  staging. The workspace dialog, profile editor, draft and stickers also live
  under `ui/src/watchers/`; `ui/src/lib/types.ts` re-exports watcher shapes
  while the rest of `ui/src/lib/` is modularized.

## Non-goals (delivered later, 2026-12-26)

- Automatic countdown and auto-continue dispatch (Phase 4), multi-watcher veto and
  NDJSON watcher parity (Phase 5), and OpenCode watcher isolation (Phase 3 Option B)
  were out of scope for the initial Built-in watcher item and are now implemented.

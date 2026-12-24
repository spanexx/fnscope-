# Watcher brief - locked direction (2026-12-23)

Source: operator brief (2026-12-23) plus the read-only repo audit of `main`
`76f0559` (v0.20.0, SQLite schema 27). The audit's full evidence lives in the
session report; this file records the decisions, not the whole prompt.

## What the watcher is

- A detachable, read-only **supervisor** owned by fnscope, not an OpenCode
  sub-agent of the orchestrator. Peer session keyed `(scope_id,
  owner_key="watcher:<id>", engine_id)`.
- It runs **between turns**, only after `ScopeSealed { reason: "final" }`.
  Never on `cancelled`, `error`, `step_limit`, `session.idle` or mid-turn.
- It returns exactly one verdict: `continue { nextPrompt, rationale,
  focusRefs }`, `nudge { ... }`, `halt { findings, rationale }` or
  `complete { summary }`.
- `auto_continue` submits `nextPrompt` through the normal assistant route into
  the main session stamped `origin: "watcher:<id>"`; `nudge` stages it.

## Must never do

- Edit workspace state. Read-only is enforced in code: `read_only: true` plus
  `allowed_tools` checked before dispatch, not prompt-only.
- Escalate authority: no `goal.proposeEdit`, change-blueprint apply, or
  annotation status writes.
- Hang when no UI is attached: `limited` approvals without an SSE client must
  fail closed with `permission_unavailable` (today only Code Mode does).
- Fight the Built-in W1 anti-quit nudge (it acts inside a turn; the watcher acts
  after the seal).

## Sequencing (from the brief, verified against the audit)

0. **Read-only hardening (no migration, first slice).** One canonical
   mutability classifier (add `annotation.reply`, `annotation.markInProgress`,
   `terminal.send`, `workspace.applyFix`); replace the MCP route's `AllowAll`
   with `ServerPermission`; enforce per-session `allowedTools` + `readOnly`
   (including Code Mode signature filtering); lift fail-closed approvals
   globally.
1. **Schema 28:** multi-session binding (`owner_key`, unique
   `(scope_id, owner_key)`) - `assistant_sessions.scope_id UNIQUE` blocks a
   persistent watcher session today.
2. **Phase 2:** Built-in watcher wake in `plan` mode with the profile's
   engine/model/thinking, `GET /api/scopes/{id}/findings`, manual Run check.
3. **Phase 3:** OpenCode sidecar isolation (per-session denies, not `*: allow`).
4. **Schema 29:** presence route `POST .../assistant/activity`, countdown,
   `auto_continue`, `maxConsecutiveTurns`.
5. **Phase 5:** sequential multi-watcher arbitration (Auditor halt vetoes
   Conductor continue) and NDJSON parity.

## Corrections recorded against the brief

- `annotation.setStatus` does not exist; the real tools are
  `annotation.reply` and `annotation.markInProgress`.
- Next migration numbers are 28 and 29 (ledger 25, sessions 26, watchers 27).
- Cheapest measured LLM surface is Code Mode plan mode (Code v9: 82,654 total
  tokens) versus Built-in W6 (393,922) and OpenCode MCP (771,737).

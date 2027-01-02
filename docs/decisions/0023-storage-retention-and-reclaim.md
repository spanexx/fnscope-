# 0023 - Storage retention, complete cleanup and SQLite page reclaim

Status: accepted 2027-01-02.

## Context

Issue #186 observed a local `fnscope.db` of ~262 MB with ~249 MB in free pages and only
~12 MB of live payload. Several derived ledgers grew without bounds, project forget and
watcher-session reset missed project/session-scoped tables and in-memory state, persistent
wait tasks could not be cancelled or bounded, and SQLite never reclaimed freed pages.

## Decisions

- Add `RetentionPolicy`/`RetentionReport` and `Store::{apply_retention, apply_retention_at,
  apply_retention_with, prune_storage, run_retention}` for age/count caps over receipts,
  terminal claims, terminal waits/questions, delivered subagent messages, closed agent
  sessions, terminal worker assignments, released leases, host audit, stale enrich cache,
  old traces/events and oversized old payloads. Assistant conversation tables are excluded.
- Complete `Store::forget` with watcher claims, worker assignments/leases, skill promotions,
  API workbench tables, session bindings/permission rules and both scope aliases; server
  removal also clears rescan maps, terminals, waits, subagent/REPL workers and watcher wakes.
- Strengthen `delete_assistant_session_for_owner` (watcher reset) to clean every derived row
  for the session/owner tree and descendant agent sessions without touching main history.
- Add a wait cancellation registry keyed by wait id/session/owner/project, bounded command
  timeout/output and bounded event/file wait lifetime.
- New DBs set `auto_vacuum=INCREMENTAL` before schema creation; `reclaim_pages` performs
  bounded incremental vacuum; `compact_database`/`compact_if_needed` provide one-time safe
  VACUUM for existing non-incremental DBs, invoked only by guarded startup preflight.
- Schema version stays 42; only additive indexes are added through `schema.sql`.

## Why

This closes the growth, orphan-row, task-leak and disk-reclaim gaps while keeping locked
store/HTTP shapes and user-visible conversation history intact. Incremental auto-vacuum
avoids a full startup VACUUM on every launch; explicit guarded compaction handles legacy
databases once.

## Consequences

- Long-idle old diagnostics and terminal work rows disappear; the latest user conversation
  remains.
- Watcher reset / project deletion requires the server memory cleanup calls as well as the
  store transaction; both are covered by tests.
- Bounded wait command output and timeouts change long-running command waits to report
  `timedOut` instead of hanging forever.

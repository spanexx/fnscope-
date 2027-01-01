# 0016 - Wave 5 watcher cadence and budget enforcement

Status: accepted 2027-01-02.

## Context

Wave 1 added the receipt/counter ledger; watcher wakes still ran one bounded model turn after each
clean final seal without a rolling-hour project/global budget or per-watcher cadence, and cadence
was not observable in the clock ledger (docs/orchestrator-master-spec.md:83,302-332,336).

## Decisions

- Add `WatcherBudgetPolicy` (defaults 20/project/hour, 60 global/hour, 30s minimum interval; env
  overrides clamped) and enforce it in `run_watcher_wake` before a turn lease/model call for
  automatic triggers using rolling-hour `last_watcher_nudge` receipts.
- Denials record a visible `watcher-budget` blocked finding and increment `watcher.blocked`;
  allowed wakes increment `watcher.runs` (project + global). Manual wakes count as allowed; human
  chat is untouched.

## Why

The Wave 1 receipt ledger already records watcher nudges by canonical project root, so a rolling
window over real work receipts is durable and avoids a new schema table while making denials
explicit rather than silently skipping.

## Consequences

- Automatic watchers are bounded per project, globally and per watcher; operators can inspect
  `watcher.runs`/`watcher.blocked` via cadence counters/clock snapshot.
- Token-cost pricing, durable countdown persistence and new event predicates remain future work.

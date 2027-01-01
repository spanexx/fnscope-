# PRD-TRD — Wave 5 watcher cadence and budget enforcement

Status: Implemented (Wave 5, 2027-01-02). Contract §72; decision 0016; drift D-158.

## Problem

Watchers could run one bounded model turn after every clean final seal without a rolling-hour cap
or per-watcher cadence, and cadence/spend was not connected to the Wave 1 work-receipt and
cadence-counter ledger.

## Requirements

- Rolling-hour project budget (default 20), global budget (default 60), and per-watcher minimum
  interval (default 30s), configurable via env overrides with bounded parsing.
- Automatic watcher wakes (`run_watcher_wake` non-manual) check budget/cadence before acquiring a
  turn lease or running a model turn; denial records a visible fail-closed `watcher-budget` finding
  and returns a halt run without invoking the engine.
- Allowed wakes increment `watcher.runs` (project + global); blocked wakes increment
  `watcher.blocked` (project + global); counters are readable through Wave 1 store/counter APIs and
  clock snapshots.
- Manual `Run check now` bypasses budget/cadence caps but counts as an allowed run; human chat is
  untouched.

## Acceptance

1. Policy env parsing clamps values and keeps defaults for invalid/absent values.
2. Project budget, global budget and cadence cooldown each deny with a rationale naming the limit.
3. Fresh scope allows; counters increment for allowed/blocked decisions.
4. Existing watcher tests and full `verify-local.sh` pass.

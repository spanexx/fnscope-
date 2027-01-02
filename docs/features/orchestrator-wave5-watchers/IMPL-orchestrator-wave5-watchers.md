# IMPL — Wave 5 watcher cadence and budget enforcement

Status: Implemented (Wave 5).

- `crates/fnscope-server/src/watchers/budget.rs`: `WatcherBudgetPolicy` with env/pure resolver,
  `WatcherBudgetDecision`, rolling-hour receipt scan over `last_watcher_nudge`, project/global
  limits, per-watcher cadence, `record_watcher_budget` counters and unit tests.
- `crates/fnscope-server/src/watchers/mod.rs`: exports budget API and `WATCHER_BUDGET_KEY`.
- `crates/fnscope-server/src/app_state.rs`: captures `WatcherBudgetPolicy::from_env()` once at
  startup in `AppState.watcher_budget` so all routes share one policy and tests can override it
  without mutating process environment.
- `crates/fnscope-server/src/routes/watcher_wake_routes.rs`: `run_watcher_wake` checks budget
  before acquiring a turn lease for non-manual triggers, returns the existing blocked-wake finding
  on denial, and counts allowed/blocked wakes; manual wakes count as allowed.
- `crates/fnscope-server/src/tests/part13.rs`: the two back-to-back seal halt tests set
  `min_interval_seconds = 0` on their isolated state so they exercise halt detection rather than
  cadence cooldown.

Verification: budget tests, full watcher tests, `verify-local.sh` and four-surface check recorded
in `VERIFY-orchestrator-wave5-watchers.md`.

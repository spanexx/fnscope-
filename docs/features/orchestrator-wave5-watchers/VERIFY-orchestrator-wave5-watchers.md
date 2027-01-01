# VERIFY — Wave 5 watcher cadence and budget enforcement

Status: verified by Wave 5 implementation gates (2027-01-02).

## Checks recorded

| Check | Command (WSL Debian repo root) | Result |
| --- | --- | --- |
| Budget unit tests | `cargo test -p fnscope-server --lib watchers::budget -- --test-threads=1` | recorded in final gate |
| Existing watcher suite | `cargo test -p fnscope-server --lib watcher -- --test-threads=1` | recorded in final gate / `verify-local.sh` |
| Full local verification | `bash scripts/verify-local.sh` | recorded in final integration report |
| Four surfaces | Desktop workflow artifacts + WSL/Windows CLI + Tauri install, `bash scripts/check-surfaces.sh` | recorded after merge/install |

## Coverage added

- `policy_resolves_env_overrides_with_bounds`: clamped env/pure policy resolution.
- `hourly_budget_and_cadence_cooldown_deny_with_reasons_and_counters`: project budget, cadence
  cooldown, global budget and allowed/blocked counters.
- `fresh_scope_is_allowed`: clean store allows the first wake.

- Legacy rapid-seal tests `watcher_repeated_auto_prompt_halts_instead_of_continuing` and
  `watcher_reworded_prompt_with_same_findings_halts_no_progress` now zero the cadence interval on
  their isolated `AppState`; the first full-suite run had shown the second automatic wake being
  denied by the new 30s cadence before halt detection could run.

## Known limits

- Counts rolling-hour `last_watcher_nudge` receipts (nudge/continue) rather than token cost;
  provider token/cost accounting remains future work.
- Countdown timing remains in-memory `WatcherPresence`; no durable countdown table.

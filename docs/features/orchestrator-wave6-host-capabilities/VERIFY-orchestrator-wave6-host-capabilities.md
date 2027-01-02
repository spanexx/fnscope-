# VERIFY — Wave 6 Era B host-capability consent boundary

Status: verified by Wave 6 implementation gates (2027-01-02).

## Checks recorded

| Check | Command (WSL Debian repo root) | Result |
| --- | --- | --- |
| Host policy tests | `cargo test -p fnscope-store --lib tests::part32 -- --test-threads=1` | 3 passed |
| Host HTTP route tests | `cargo test -p fnscope-server --lib tests::part31 -- --test-threads=1` | 1 passed |
| Store full suite | `cargo test -p fnscope-store --lib -- --test-threads=1` | recorded in final gate / `verify-local.sh` |
| Full local verification | `bash scripts/verify-local.sh` | recorded in final integration report |
| Four surfaces | Desktop workflow artifacts + WSL/Windows CLI + Tauri install, `bash scripts/check-surfaces.sh` | recorded after merge/install |

## Coverage added

- `default_host_capability_policy_denies_everything_and_kill_switch_wins`: default deny,
  `hostExecution = not_present`, kill switch overrides allow.
- `per_app_allow_deny_matching_and_default_consent`: wildcard/exact allow, deny wins, default
  consent both values, unknown capability rejected.
- `authorization_decisions_are_audited_newest_first`: allow/deny audit rows and limit.
- `host_capability_routes_default_deny_allow_deny_audit_and_kill_switch`: HTTP status, policy
  save/normalize, authorize allow/deny, audit list, kill switch, invalid capability 400 and
  `hostExecution: "not_present"`.

## Honest limits

- OS screen capture, input injection and accessibility automation are **NOT PRESENT**; this wave
  only delivers the default-deny policy, per-app allow/deny rules, kill switch, audit and HTTP seam.
- No UI/desktop consent modal or global kill-switch hotkey.
- CI reliability: reordered `FakeSidecar::shutdown_idle` cleanup before its shutdown counter
  increment so `production_pool_reaps_after_short_timeout` no longer races directory removal under
  CI load (observed failing on the first Wave 6 CI run and passing standalone).

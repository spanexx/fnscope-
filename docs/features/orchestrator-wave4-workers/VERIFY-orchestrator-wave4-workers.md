# VERIFY — Wave 4 worker registry, leases and per-worker skill mix

Status: verified by Wave 4 implementation gates (2027-01-02).

## Checks recorded

| Check | Command (WSL Debian repo root) | Result |
| --- | --- | --- |
| Store schema + part31 | `cargo test -p fnscope-store --lib tests::part31 -- --test-threads=1` | 3 passed (profiles, leases/concurrency, assignment scorecard) |
| Store full suite | `cargo test -p fnscope-store --lib -- --test-threads=1` | recorded by `verify-local.sh` |
| Subagent tools | `cargo test -p fnscope-server --lib agent::subagents::tests -- --test-threads=1` | 3 passed (lifecycle, new profile/skill/lease/pause test, recovery) |
| Server workspace tests | `cargo test -p fnscope-server --lib -- --test-threads=1` | recorded by `verify-local.sh` |
| Modularity/culture | `bash scripts/check-modularity.sh`, `bash scripts/check-culture.sh` | rerun in final gate |
| Full local verification | `bash scripts/verify-local.sh` | recorded in final integration report |
| Four surfaces | Desktop workflow artifacts + WSL/Windows CLI + Tauri install, `bash scripts/check-surfaces.sh` | recorded after merge/install |

## Coverage added

- `tests::part31`: built-in seeding + custom profile CRUD/immutability; lease cap/release-all;
  assignment skill mix/pause/turn scorecard counters.
- `agent::subagents::tests::spawn_resolves_profile_skill_mix_and_enforces_concurrency_lease`:
  profile defaults, global skill snapshot provenance, allowed tools snapshot, concurrency limit,
  pause/resume, close releases lease.
- Existing spawn/send/inspect/compact/close and dangling recovery tests continue to pass.

## Known limits

- Workers still borrow the parent backend/runtime; model/thinking are stored/snapshotted but do not
  select a separate backend, and worker history remains parent-scoped.
- Lease concurrency is global/per-project worker capacity; git worktree/branch locks and reactive
  parent wait are deferred.

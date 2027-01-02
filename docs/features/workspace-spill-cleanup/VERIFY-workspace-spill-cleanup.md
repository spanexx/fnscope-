# VERIFY - workspace spill path containment and temp cleanup

This file reports results; it does not restate requirements. The author of issue #183 did not
run cargo/npm builds, tests, servers or installers (orchestrator gate lane).

| Check | Command | Result |
| --- | --- | --- |
| Rust formatting | `cargo fmt --all -- --check` | PENDING orchestrator |
| Scoped tests | `cargo test -p fnscope-agent -p fnscope-server` | PENDING orchestrator |
| Full workspace tests | `cargo test --workspace` | PENDING orchestrator |
| UI source/dist + tests | `bash ui/build.sh`, `node ui/scripts/check-ui.mjs`, `npm --prefix ui test` | PENDING orchestrator |
| Modularity ratchet | `bash scripts/check-modularity.sh` | PENDING orchestrator (manifest tightened) |
| Culture/origin/drift gates | `bash scripts/check-culture.sh` | PENDING orchestrator |
| Three surfaces | `docs/workflows/surface-checklist.md`, `bash scripts/check-surfaces.sh` | PENDING orchestrator |

## Focused coverage expected from the new tests

- Windows and WSL absolute project paths: read, search, list and write; existing spill read,
  search and delete tests pass the exact absolute `spillPath`.
- Per-scope cap eviction inside the active scope with the newest file protected; global cap keeps
  protecting the active folder from outside eviction.
- Turn scope guard/cleanup removes both the folder and shutdown registry entry; TTL cleanup keeps
  fresh files.
- Dead-owner sweeps remove dead spill/sidecar/engine temp folders and keep live ones.
- Failed sidecar spawn leaves no per-scope temp directory.
- Trace log rotates to `.1` before exceeding `TRACE_LOG_CAP_BYTES`.
- Runner cache prune removes stale files then oldest files until combined size fits the cap.

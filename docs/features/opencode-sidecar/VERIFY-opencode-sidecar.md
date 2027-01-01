# VERIFY — OpenCode sidecar integration

This file reports results; it does not restate the requirements (PRD-TRD) or the plan
(IMPL).

## Idle-shutdown delivery (2027-01-01, D-147)

Status: PENDING orchestrator verification. The implementation sub-agent wrote code, tests
and docs in the dedicated worktree and did not run cargo, UI build, browser or three-surface
gates (AGENTS.md reserves those for the orchestrator). No verdict marker below is a claimed
pass until the orchestrator replaces `PENDING` with real command output.

| Check | Command | Result |
| --- | --- | --- |
| Rust formatting | `cargo fmt --all -- --check` | PENDING orchestrator |
| Server check/tests (lifecycle policy/pool/adapter + existing opencode tests) | `cargo test -p fnscope-server --lib -- --test-threads=1` | PENDING orchestrator |
| Full workspace tests | `cargo test --workspace -- --test-threads=1` | PENDING orchestrator |
| Modularity ratchet | `bash scripts/check-modularity.sh` | PENDING orchestrator |
| Culture/origin/drift gates | `bash scripts/check-culture.sh` | PENDING orchestrator |
| Browser/API lane | `fnscope-browser-test` lane with fresh temp DB | PENDING orchestrator |
| Three surfaces (browser server, WSL CLI, installed Tauri desktop) | `docs/workflows/surface-checklist.md` then `bash scripts/check-surfaces.sh` | PENDING orchestrator |

### Tests added (not yet executed by the author)

- `agent/opencode_lifecycle_policy_tests.rs` (`policy_defaults_env_override_zero_invalid_and_clamp`,
  `idle_decision_reaps_only_when_due_unleased_and_fenced`): pure policy parsing
  (default `120`s, env override, `0` disable, invalid fallback, u64 overflow fallback,
  clamp to `86400`) and pure reap decisions across disabled/not-due/active-lease/generation/
  epoch cases.
- `agent/opencode_lifecycle_lease_tests.rs`: deterministic runtime tests with injected
  clock/scheduler and `FakeSidecar` for idle reap after timeout and clean respawn, active
  lease blocking and stale-timer fencing on re-acquire, replacement with an active lease
  (`before_replace` sees the old sidecar alive, temp ownership release + new generation),
  and watcher-key independence.
- `agent/opencode_lifecycle_cleanup_tests.rs`: `remove_project` clears main + watcher
  sidecar timers/processes/temp dirs without touching other scopes; active-lease cleanup
  leaves no timer; `shutdown` clears entries/timers and allows clean recreation; pool drop
  cleans sidecars and makes stale callbacks inert; production timer clamps cancel/join
  without firing and fire after a short delay; production pool reaps after a short timeout.
- `agent/opencode_sidecar_lifecycle_tests.rs`: real `Sidecar` adapter tests for idempotent
  process-tree termination + temp-directory removal, temp-ownership protection of a
  replacement directory, and `Drop` cleanup.
- Existing `opencode.rs` tests updated only for the `OpencodeManager { lifecycle: ... }`
  field; `cleanup_project_removes_scope_temp_dir_and_registered_binary_is_used` remains.

### Known limits (do not read as passes)

- The author has not run any Rust test/check, UI build, browser lane or surface install;
  all command rows above are `PENDING`.
- OpenCode itself is not started by the new lifecycle tests (they use stub/fake sidecars
  and a harmless idle child process for the real adapter test), so live OpenCode session
  continuity across an idle respawn still needs the orchestrator's live smoke.
- Windows `.cmd` wrapper termination relies on the existing `taskkill /PID /T /F` path;
  the adapter test exercises the shared `kill_process_tree` code on the host OS only.

# VERIFY — OpenCode sidecar integration

This file reports results; it does not restate the requirements (PRD-TRD) or the plan
(IMPL).

## Idle-shutdown delivery (2027-01-01, D-147)

Status: verified by the stack integration gates (2027-01-01). Policy/pool/adapter tests,
full workspace tests, UI checks, modularity, culture, desktop check and the local verify gate
are recorded in the stack integration report; no idle sidecar/surface behavior is claimed
without a matching check.

| Check | Command | Result |
| --- | --- | --- |
| Rust formatting | `cargo fmt --all -- --check` | clean |
| Server lifecycle/open code tests + full workspace tests | `cargo test --workspace -- --test-threads=1` | pass (lifecycle tests included) |
| UI source/dist + tests | `bash ui/build.sh`, `node ui/scripts/check-ui.mjs`, `npm --prefix ui test` | `UI_CHECK_OK (394 source files)`, 310 UI tests pass |
| Modularity ratchet | `bash scripts/check-modularity.sh` | `MODULARITY_OK: scanned 979 files, 57 debt entries` |
| Culture/origin/drift gates | `bash scripts/check-culture.sh` | `CULTURE_OK` |
| Desktop crate + surfaces | `bash scripts/verify-local.sh`, `bash scripts/check-surfaces.sh` | recorded by orchestrator after install |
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
- Existing `opencode.rs` tests updated for the `OpencodeManager { lifecycle: ... }` field,
  v2 config/health/schema and `cleanup_project_removes_scope_temp_dir_and_system_binary_is_reported`.

## System OpenCode v2 correction (2027-01-02, D-163)

Status: implementation complete; orchestrator gates and live system-OpenCode smoke PENDING.

- New/updated tests: v2 handshake/version/auth/url helpers; v2 message snapshot
  normalization (reasoning/text/tool/tokens/finish); v2 event normalization (steps, text,
  reasoning, tool lifecycle, permissions, errors, execution idle, filesystem); `/api/model`
  + `/api/provider` catalog normalization; v2 permission reply endpoint/payload; failed
  spawn temp-directory removal; managed pin directory cleanup; v2 config schema
  (`automations:false`, `permissions`, `mcp.servers`, `providers`); health classifiers for
  `/api/info` and legacy `/global/health`.
- Required orchestrator checks: `cargo fmt --all -- --check`, focused `opencode` server
  tests, full workspace tests, UI build/check/tests, modularity, culture, local verify,
  and a live smoke against the installed system OpenCode 2.7.0 with the configured provider
  plus browser/desktop UI status showing the system path/version and no install action.

## Spill/temp cleanup delivery (2027-01-02, D-165)

Status: author wrote focused tests but did not run cargo/UI/surface commands.

- Added `sidecar_lifecycle_tests::failed_sidecar_spawn_removes_the_scope_temp_directory`
  proving a failed spawn leaves no per-scope temp directory.
- Added `agent/temp_dirs` dead-owner sweep tests for sidecar and engine temp roots; startup
  wiring is in `workspace.rs` through `temp_dirs::startup_sweep`.
- Added `trace::tests::trace_log_rotates_to_backup_before_exceeding_the_cap`.
- Orchestrator gates (`cargo fmt --all -- --check`, workspace tests, UI check/tests,
  `check-modularity.sh`, `check-culture.sh`, surfaces) remain PENDING for this worktree.

### Known limits (do not read as passes)

- The author has not run any Rust test/check, UI build, browser lane or surface install;
  all command rows above are `PENDING`.
- OpenCode itself is not started by the new lifecycle tests (they use stub/fake sidecars
  and a harmless idle child process for the real adapter test), so live OpenCode session
  continuity across an idle respawn still needs the orchestrator's live smoke.
- Windows `.cmd` wrapper termination relies on the existing `taskkill /PID /T /F` path;
  the adapter test exercises the shared `kill_process_tree` code on the host OS only.

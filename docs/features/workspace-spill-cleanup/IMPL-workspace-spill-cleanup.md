# IMPL - workspace spill path containment and temp cleanup

Origin decision: `docs/features/workspace-spill-cleanup/GRILL-workspace-spill-cleanup.txt`;
contract: `docs/contract/rust-api.md` section 77; drift row D-165.

## Phases

### 1. Windows absolute containment

- `crates/fnscope-server/src/agent/tools/filesystem_parts/helpers.rs`: `contained()` treats an
  absolute input as the candidate, canonicalizes existing paths, and compares with
  `strip_verbatim` + `path_starts_with` (Windows case-insensitive component comparison).
- `crates/fnscope-server/src/agent/tools/filesystem_parts/runtime.rs`: new test
  `absolute_project_paths_work_for_read_search_list_and_write`; existing spill tests already pass
  absolute spill paths and now exercise the fixed route on Windows.

### 2. Spill cap, turn cleanup and dead-instance sweep

- Split `crates/fnscope-agent/src/spill.rs` into `spill/mod.rs` (public facade and writes),
  `spill/cleanup.rs` (cap eviction, TTL/stale cleanup, turn cleanup, dead sweep) and
  `spill/tests.rs` to stay under the 450-line cap.
- `spill/mod.rs`: adds `SCOPE_CAP_BYTES`, `TURN_TTL`, `.owner` marker writes, `TurnScopeGuard`,
  and calls `cleanup_expired_at`, `enforce_scope_cap_at` and `enforce_cap_at` under `CAP_LOCK`.
- `spill/cleanup.rs`: adds `enforce_scope_cap_at`, `cleanup_turn`, `cleanup_expired(_at)`,
  `sweep_dead_instances`, `sweep_dead_at`; existing `enforce_cap_at` and `cleanup_stale_at`
  remain and skip ownership markers.
- `crates/fnscope-agent/src/temp_owner.rs`: marker writer/reader, cross-platform `process_alive`
  and recursive `sweep_dead_at`.
- Turn guards are installed in `crates/fnscope-server/src/agent/run/mod.rs` (TurnInput/Result
  moved to `run/types.rs` to stay under the cap), `agent/opencode.rs` and
  `agent/engine_parts/runtime.rs`.

### 3. Sidecar temp cleanup, trace rotation and runner caches

- `crates/fnscope-server/src/agent/temp_dirs.rs`: `DirCleanupGuard`, moved
  `prune_stale`/`prune_stale_in` (re-exported by `opencode.rs` wrappers), dead-owner sweeps for
  `fnscope-opencode` and `fnscope-engines`, and `startup_sweep`.
- `agent/opencode.rs`: sidecar spawn owns a cleanup guard and owner marker, disarms only on
  healthy startup; failure paths drop the entire per-scope directory. Line count tightened in
  `scripts/modularity-debt.txt`.
- `agent/trace.rs`: `TRACE_LOG_CAP_BYTES`, bounded append helper and rotation to `.1`.
- `runner/cache.rs`: `prune_runner_caches(_at)` with stale-age and combined size cap; called from
  `runner::invoke` after Go/Rust and from `startup_sweep`.
- `workspace.rs`: startup calls `agent::temp_dirs::startup_sweep()`; line count tightened in the
  modularity manifest.

### 4. Docs and gates

- Contract section 77, drift row D-165, decision 0020, this origin pack, and notes in
  `opencode-sidecar` and `native-filesystem-workspace` docs.
- Verification owner: orchestrator (`cargo fmt --all -- --check`, scoped/full workspace tests,
  UI build/check, `check-modularity.sh`, `check-culture.sh`, surface installs).

## Tests added

- `filesystem_parts::runtime::tests::absolute_project_paths_work_for_read_search_list_and_write`
- `spill::tests::{cleanup_removes_stale_files_and_keeps_fresh_ones, scope_cap_evicts_the_oldest_files_inside_the_active_scope, write_caps_the_active_scope_while_preserving_the_newest_file, cleanup_turn_removes_the_scope_folder_and_registry_entry, turn_scope_guard_removes_the_spill_folder_on_drop, dead_instance_sweep_removes_dead_owned_scopes_and_keeps_live_ones}`
- `temp_owner::tests::{owner_marker_round_trips_and_self_is_alive, sweep_removes_dead_owned_dirs_and_keeps_live_ones}`
- `agent::temp_dirs::tests::{guard_removes_dir_until_disarmed, dead_owner_sweep_cleans_sidecar_and_engine_temp_dirs}`
- `agent::opencode::sidecar_lifecycle_tests::failed_sidecar_spawn_removes_the_scope_temp_directory`
- `agent::trace::tests::trace_log_rotates_to_backup_before_exceeding_the_cap`
- `runner::cache::tests::prune_caps_size_and_removes_stale_runner_cache_files`

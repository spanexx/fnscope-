# PRD-TRD - workspace spill path containment and temp cleanup

Status: Implemented (issue #183), pending orchestrator gates

## Goals

1. On Windows, the exact absolute `spillPath` returned by fnscope tools can be read, searched
   and deleted by `workspace.read_file`, `workspace.search_file` and
   `workspace.delete_temp_file`; absolute project paths work with `workspace.list_dir`,
   `workspace.read_file`, `workspace.search_file` and `workspace.write_file`.
2. Spill storage stays bounded: the global root cap and a per-scope cap both apply, including to
   the active scope.
3. Turn-owned spill files disappear at turn end or after a short TTL; startup sweeps spill and
   worker temp folders owned by dead processes promptly using ownership markers.
4. Failed OpenCode sidecar startup leaves no per-scope temp directory.
5. Trace logs rotate under a size cap and runner toolchain caches are pruned by age and size.

## Black-box modules

### `filesystem_parts::helpers::contained` (server tool facade)

- Absolute input paths are used directly as the candidate; relative paths join the canonical
  root.
- Existing candidates canonicalize before containment comparison; missing candidates compare
  lexically after stripping Windows verbatim prefixes and comparing components case-insensitively
  on Windows.
- Traversal (`..`), escape attempts and symlink escapes still return `None`.

### `fnscope_agent::spill` (spill facade)

- Existing public API (`write_file`, `scope_dir`, `enforce_cap_at`, `cleanup_stale`, etc.) is
  unchanged.
- `SCOPE_CAP_BYTES = 8 MiB`, `TURN_TTL = 30 min`; `write_file` writes a `.owner` pid marker,
  sweeps expired entries, enforces the per-scope cap (protecting the just-written file) and the
  global cap.
- `TurnScopeGuard` removes a turn scope folder on drop; `cleanup_turn`, `cleanup_expired(_at)` and
  `sweep_dead_instances`/`sweep_dead_at` expose explicit cleanup for tests and callers.

### `temp_owner` (agent ownership primitive)

- `write_owner`, `read_owner_pid`, `process_alive` and `sweep_dead_at` implement marker-based
  dead-instance sweeps shared by spill and server temp state.

### Server temp state (`agent/temp_dirs`, `runner/cache`)

- `DirCleanupGuard` removes a newly created sidecar temp directory unless disarmed after health.
- `startup_sweep` runs dead-owner sweeps, legacy age cleanup and runner-cache pruning once when
  the workspace server starts.
- `Tracer` caps plain trace logs at `TRACE_LOG_CAP_BYTES = 1 MiB` and rotates to `.1`.
- `prune_runner_caches(_at)` removes cache files older than 7 days and evicts oldest files until
  the combined cache fits 512 MiB; it runs at startup and after Go/Rust invocations.

## Acceptance criteria

- Windows/WSL absolute-path tests cover read, search, delete and list plus absolute write.
- Per-scope cap eviction test proves oldest active-scope files are evicted while the newest
  file stays readable.
- Turn guard/cleanup test proves the scope folder and registry entry are removed.
- Dead-instance sweep test proves dead-owner folders are removed and live-owner folders kept.
- Failed sidecar spawn test proves the per-scope temp directory is absent after failure.
- Trace rotation test proves `.1` backup creation and cap adherence; runner-cache prune test
  proves age and size eviction.

## Out of scope

- No changes to the wire JSON schema, tool catalog or locked API type/function names.
- No change to the three installed surfaces beyond rebuilding the changed crates.

# 0019 - Windows absolute spill paths and bounded spill/temp cleanup

Status: accepted 2027-01-02.

## Context

Issue #183 reported that `contained()` canonicalized workspace roots to verbatim `\\?\` drive
paths on Windows but compared them with absolute paths lacking that prefix, so exact spill paths from
tools failed in `workspace.read_file`, `workspace.search_file`, `workspace.delete_temp_file` and
`workspace.list_dir`. Spill/temp state also grew without bound: the active scope was exempt from
the global cap, cleanup only ran at a 24-hour startup sweep or graceful shutdown, failed sidecar
spawns left temp dirs, trace logs appended forever and runner caches lived in temp uncapped.

## Decisions

- `contained()` treats absolute inputs directly as the candidate and compares paths through a
  verbatim-prefix-stripping, Windows-case-insensitive predicate while keeping canonicalization
  and escape checks.
- Spill keeps `ROOT_CAP_BYTES = 64 MiB` and adds `SCOPE_CAP_BYTES = 8 MiB` (active scope evicts
  oldest files except the just-written file) plus `TURN_TTL = 30 min`; `TurnScopeGuard` removes
  turn-owned scope folders on drop for built-in, OpenCode and external turns.
- `fnscope_agent::temp_owner` writes `.owner` pid markers; startup sweeps dead-owner spill,
  sidecar and engine temp directories promptly while keeping age cleanup as a fallback.
- `DirCleanupGuard` removes the whole sidecar temp directory on any failed spawn/health path and
  disarms only after healthy startup.
- `Tracer` rotates plain trace logs to `.1` before crossing 1 MiB; runner caches are pruned by
  7-day staleness and a 512 MiB combined cap at startup and after Go/Rust invocations.

## Why

These fixes close the reported Windows blocker and make temporary storage self-bounding and
self-cleaning without changing tool JSON, schema or locked API names.

## Consequences

- Absolute paths returned by fnscope tools are readable, searchable and deletable on every OS.
- Long sessions stay under the per-scope spill cap and turns leave no owned spill folder behind.
- Dead processes' temp state is reclaimed at the next server start instead of after 24 hours.
- Legacy unmarked temp folders still rely on the existing age-based sweep; cross-process
  simultaneous writes to the same spill scope id (e.g. two servers using `s2`) remain a known
  limitation of the existing scope-id layout.

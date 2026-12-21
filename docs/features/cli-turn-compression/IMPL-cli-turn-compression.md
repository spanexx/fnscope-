# IMPL - CLI turn compression

Pack: `cli-turn-compression`
Route: feature-pipeline
Worktree: `feature/tool-mode-switch` (PR #69)
Contract: no HTTP change

## Phase 1 - Batch dispatcher (fnscope-cli)
- [x] `ToolCommands::Batch` (`--json`, `--file`, scope/server/db).
- [x] `BatchStep` parsing with tool/alias/args validation.
- [x] `$alias.path` interpolation over objects, arrays and array indices; type-preserving
      whole-string refs; literal unknown aliases; actionable missing-path errors.
- [x] Ordered execution over the REST dispatcher, compact per-step lines, stop on first
      failure with a non-zero exit.
- [x] Tests: parsing, interpolation, input sources, live schema -> draft -> edge chain,
      stop-on-error.

## Phase 2 - Snapshot (fnscope-cli)
- [x] `Commands::Snapshot` (`--path`, `--db`, `--json`) and dispatch.
- [x] `snapshot_body` one-read collection; `render_snapshot` terse text; 400-char intent
      preview with INCOMPLETE marker.
- [x] Tests: store-backed goal/schema/draft/plan and truncated intent.

## Phase 3 - Guidance and cookbook
- [x] CLI transport block: snapshot/describe/batch/call fast path, `&&` reads, no get*
      re-verify, `fnscope-cli` only for advanced flows; stays <= 6,800 chars.
- [x] `fnscope-cli` cookbook: advanced framing, batch `$ref` example with real shapes,
      snapshot and paging; stays <= 4,500 chars and names no MCP entry point.

## Phase 4 - Integration
- [x] `cargo fmt --all -- --check`.
- [x] `cargo test --workspace -- --test-threads=1`.
- [x] `bash scripts/check-culture.sh`.
- [x] Surfaces rebuilt/reinstalled and `bash scripts/check-surfaces.sh`.
- [x] Browser CLI arm re-run to measure the step count.
- [x] VERIFY and ledger.

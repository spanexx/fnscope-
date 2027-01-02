# IMPL — durability journal privacy and pruning

Status: Implemented (surgical correction 5, 2027-01-02).
Pack: `durability-journal-privacy`
PRD-TRD: `PRD-TRD-durability-journal-privacy.md`

## Files

- `crates/fnscope-server/src/agent/recovery.rs`: adds public `RecoveryCheckpoint` projection,
  bounded metadata helpers, redacted `checkpoint_request` payload, and `saved_checkpoint` test
  helper. `handle_sidecar_failure` retry flow unchanged.
- `crates/fnscope-server/src/agent/recovery_tests.rs`: adds redaction and completed-turn
  compaction regression tests; updates existing checkpoint shape test and suspended seed.
- `crates/fnscope-server/src/tests/part26.rs`: seeds `RecoveryCheckpoint`; completed sidecar retry
  test asserts journal pruning instead of retained retry rows.
- `crates/fnscope-store/src/store/durability_journal.rs`: new module with bounded terminal
  constants, recursive prompt-only/data-URL redaction, terminal payload bounding/summary,
  terminal journal delete/write helpers, and `prune_durability_journal` /
  `prune_durability_journal_before`.
- `crates/fnscope-store/src/store/durability.rs`: `append_durability_journal` redacts/bounds and
  compacts terminal lifecycle rows in a transaction; `discard_turn` writes a bounded cancelled
  summary after deleting prior rows; doc comments updated.
- `crates/fnscope-store/src/store/turns.rs`: `update_turn_status` compacts terminal-turn journal
  rows to one bounded summary.
- `crates/fnscope-store/src/store/mod.rs` and `src/lib.rs`: wire the new module, export public
  constants/helpers, and call `prune_durability_journal` from `Store::open`.
- `crates/fnscope-store/src/tests/durability_journal_tests.rs` (declared in `tests/mod.rs`):
  redaction, terminal bounding/compaction, prune-by-cutoff (suspended retention, orphan and old
  failed removal) and automatic store-open pruning tests.
- `docs/contract/rust-api.md` §78, `docs/drift.md` D-161, `docs/decisions/0022-durability-journal-privacy.md`,
  `docs/features/assistant-orchestrator-kernel/{PRD-TRD,IMPL}-assistant-orchestrator-kernel.md`.

## Public API adds

- `fnscope_server::agent::recovery::RecoveryCheckpoint` with `RecoveryCheckpoint::from_request`.
- `fnscope_store::{DURABILITY_TERMINAL_SUMMARY_CHARS, DURABILITY_TERMINAL_RETENTION_HOURS}`.
- `Store::prune_durability_journal() -> Result<usize>`,
  `Store::prune_durability_journal_before(&str) -> Result<usize>`.

## Behavior notes

- No schema change; `STORE_SCHEMA_VERSION` remains 42.
- Terminal journal compaction applies to `completed`, `failed`, `cancelled` and `interrupted`;
  `suspended` keeps its redacted recovery checkpoint so explicit Resume/Discard summaries work.
- `subagent_compact` rows (kind `subagent_compact`, status `completed`) are not treated as turn
  terminal events and remain visible during the active turn.

## Verification

Orchestrator-owned: `cargo fmt --all -- --check`, store/server focused tests, full workspace tests,
`bash scripts/check-culture.sh`, `bash scripts/check-modularity.sh`. Source edits only from this
subagent; no cargo or UI commands were run.

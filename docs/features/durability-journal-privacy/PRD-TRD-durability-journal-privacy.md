# PRD-TRD — durability journal privacy and pruning

Pack: `durability-journal-privacy`
Contract: `docs/contract/rust-api.md` §75 (additive; schema stays 42)
GRILL: `GRILL-durability-journal-privacy.txt`

## Problem

`checkpoint_request` serialized the whole `AssistantRequest` into
`durability_journal.checkpoint_json`, including fields documented as prompt-only/never archived:
`image` (base64 viewport), `active_context`, `terminal_digest`, `screen_snapshot`,
`workbench_context`, `quoted_ranges`, `context_refs`, hidden `focus`, and full `history`. Journal
rows were append-only and never compacted or pruned when turns completed, causing unbounded
SQLite growth and a data-retention leak for prompts, screenshots and terminal tails.

## Requirements

- `durability_journal` never contains image data URLs, active context, terminal digests, screen
  snapshots, workbench context, quoted ranges, context refs, hidden focus or full history.
- Active/suspended turns still expose a usable recovery checkpoint/summary.
- Terminal turns retain at most one bounded summary row and old terminal/orphan rows are pruned
  automatically.
- Regression tests cover server checkpoint redaction, store defensive redaction, terminal
  compaction and automatic/prune-by-cutoff cleanup.

## Design

### Server projection (`agent/recovery.rs`)

Public `RecoveryCheckpoint` (`Serialize`/`Deserialize`, camelCase) contains only:

- `question`, `fnId`, `mode`, `access`, `agentLoop`
- `targetSessionId`, `origin`, `replyToSeq`, `replySnippet` (trimmed/bounded 400)
- `command`, `include` (max 64 ids, each bounded 240 chars)
- metadata strings are bounded to 240 chars.

`checkpoint_request` writes `{ "schemaVersion": 1, "request": RecoveryCheckpoint, "origin": ... }`.
The prompt-only fields have no representation in the struct, so serialization cannot include them.
`saved_request` test helper becomes `saved_checkpoint` returning `RecoveryCheckpoint`.

### Store boundary (`store/durability_journal.rs`)

- Public constants: `DURABILITY_TERMINAL_SUMMARY_CHARS = 400`,
  `DURABILITY_TERMINAL_RETENTION_HOURS = 24`.
- `append_durability_journal` recursively removes prompt-only keys in camelCase and snake_case and
  replaces any string containing `data:image/` with `[redacted-image]`. Terminal lifecycle rows
  (`kind` in `status|resume_exhausted|completed|failed|cancelled|interrupted` with terminal
  status) are bounded (`400` char strings, max 16 array entries), gain a `summary` field, and
  replace earlier rows for the same turn.
- `update_turn_status` and `discard_turn` on terminal statuses (`completed`, `failed`,
  `cancelled`, `interrupted`) delete all prior journal rows for the turn and insert one bounded
  `status` summary row; `suspended` keeps its recovery checkpoint intact.
- `Store::prune_durability_journal` (called by `Store::open`) runs in one transaction:
  1. deletes orphan journal rows whose `turn_id` has no `turns` row;
  2. redacts legacy payloads;
  3. compacts every terminal turn to only its newest row, redacted, bounded and with a summary;
  4. deletes terminal turn summaries older than 24 hours.
- `Store::prune_durability_journal_before(cutoff_rfc3339)` is the deterministic cutoff seam.

## Non-goals

- No schema migration or version bump; no changes to unrelated durable payloads such as
  `session_inbox` or session archives.
- Suspended turns are still never auto-resumed.

## Acceptance tests

- `agent::recovery::tests::checkpoint_request_excludes_prompt_only_fields` asserts no sensitive
  marker or field key reaches `checkpoint_json` while safe fields survive.
- `agent::recovery::tests::completed_turn_checkpoint_is_compacted_and_sensitive_fields_are_pruned`
  asserts a completed turn keeps at most one bounded status summary row.
- Store `tests::durability_journal_tests`:
  `durability_journal_redacts_prompt_only_fields_and_bounds_terminal_summary`,
  `prune_durability_journal_keeps_suspended_and_prunes_orphans_and_old_terminal_rows`,
  `opening_store_prunes_legacy_terminal_and_orphan_journal_rows_automatically`.
- Existing part26 sidecar retry test now asserts completed-turn journal pruning instead of
  retained retry rows.

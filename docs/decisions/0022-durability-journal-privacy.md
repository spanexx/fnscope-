# 0022 - Durability journal redaction and terminal pruning

Status: accepted 2027-01-02.

## Context

The durability journal stored the entire `AssistantRequest` for explicit crash recovery, even
though the request contract marks `image`, `active_context`, `terminal_digest`, `screen_snapshot`,
`workbench_context`, `quoted_ranges`, `context_refs`, hidden `focus` and full `history` as
prompt-only and never archived. Journal rows were append-only and never pruned, so completed
turns left unbounded SQLite growth and retained sensitive prompt data.

## Decisions

- Persist only a minimal `RecoveryCheckpoint` projection (`question`, `fnId`, `mode`, `access`,
  `agentLoop`, target session id, origin, reply refs, command and bounded include ids).
- Defensively strip prompt-only keys and inline image data URLs at the store append boundary, and
  redact legacy rows when pruning.
- On terminal turn transitions (`completed`, `failed`, `cancelled`, `interrupted`) delete prior
  journal rows and retain at most one bounded summary row (400-char strings, 24-hour retention).
  Keep redacted checkpoints for `suspended` turns so explicit recovery remains usable.
- Run automatic journal pruning from `Store::open` and expose
  `prune_durability_journal_before(cutoff)` for deterministic tests; no schema bump.

## Why

This closes the privacy/data-retention leak and unbounded journal growth with additive,
store-contained behavior while preserving explicit recovery summaries and the locked no-auto-resume
rule.

## Consequences

- Active and suspended turns expose the same recovery summary shape (question/origin) without
  carrying prompt-only payloads.
- Completed turns contribute one small summary row for at most 24 hours; orphan journal rows are
  removed automatically.
- Older databases are cleaned on open without a migration or schema version change.

# VERIFY — live sync, fnscope-owned change tracking and visual change effects

Pack: `live-sync-change-tracking`
Date: 2026-12-19
Worktree branch: `feature/live-sync-change-tracking` (stacked on `feature/assistant-reply-meta`)
GRILL: `docs/features/live-sync-change-tracking/GRILL-live-sync-change-tracking.txt`
PRD-TRD: `docs/features/live-sync-change-tracking/PRD-TRD-live-sync-change-tracking.md`
Contract: `docs/contract/rust-api.md` §51

## Gates

| Gate | Result |
| --- | --- |
| `cargo fmt --all -- --check` | pass |
| `cargo test --workspace` | pass (`TESTS_EXIT:0`; server 334, parser 185, store 78, CLI 67, agent 59, core 50, model 31, enrich 12, doc 7) |
| `npm --prefix ui test` | pass (183 tests) |
| `npm --prefix ui run check` | `UI_CHECK_OK (176 source files)` |
| `bash ui/build.sh` | pass |
| `node docs/features/live-sync-change-tracking/simulate.mjs` | `SIM_OK` (18 scenarios) |
| `bash scripts/check-culture.sh` | `CULTURE_OK` |

## Store evidence

- Schema 25: `graph_change_events` and `graph_function_changes` with cascade FKs and
  `(project_id, revision)` / `(event_id)` indexes; `forget` removes them.
  `schema_25_has_the_change_ledger_tables_and_indexes` proves the tables and indexes.
- `graph_change_ledger_classifies_every_kind` proves one pass classifies added,
  modified, removed, moved (id swap paired by name + ast hash) and formatted, and
  that a line-only shift adds no ledger row.
- `noop_rescan_keeps_revision_and_reports_unchanged` proves an identical graph is not
  rewritten and keeps its revision.
- `change_ledger_keeps_the_newest_hundred_events` proves retention and cascading rows.
- `changes_list_unreviewed_and_mark_reviewed` proves the unreviewed filter and both
  review forms.
- `changed_step_ids_use_code_hash_and_new_ids` proves step matching by code hash
  records the inserted new step id, never the positional id.

## Server evidence

- `fnscope_core` `walk_source_files` test proves the shared walk prunes
  `node_modules` and filters non-source extensions.
- Every rescan trigger now goes through `RescanCoordinator`; a repeated trigger with
  the same filtered fingerprint returns the previous summary without a scan.

## Live watcher proof (real shell edits, no agent involved)

Server on 4310 from this tree with watching enabled. Creating
`src/live-sync-demo.ts` from a shell script produced:

```
{"changes":[{"addedLines":3,"changeKind":"added",...,"diffText":"--- previous\n+++ current\n+function liveSyncDemo..."}],
 "events":[{"addedCount":1,"changedPaths":["src/live-sync-demo.ts"],"revision":4,"source":"watcher"}]}
```

and the scope stream delivered:

```
event: graph
data: {"revision":4,"source":"watcher","changedPaths":["src/live-sync-demo.ts"],"addedFnIds":["live-sync-demo"],...}
```

Deleting the file produced a `removed` event at revision 5. `POST /changes/review
{"all":true}` returned `{"reviewed":2}` and the unreviewed list became empty.

## Browser evidence

- After reload the Node canvas showed the hydrated badge `New · File watcher`.
- A shell edit while the tab was open updated the badge to `Updated +1/-1 · File
  watcher` (the merge keeps the newest revision) and an 80 ms observer saw
  `.change-pulse` (`max: 1`), proving the transient pulse runs while the persistent
  badge stays.
- Clicking the badge opened the stored unified diff (`+3 -0`, base revision) with
  **Mark reviewed** and **Clear all**; marking reviewed removed the badge.

## Integration defects found and fixed during verification

1. A line-only shift was a no-op, keeping stale line numbers. The classifier now
   reports a `dirty` flag (line or order change) that forces the rewrite without a
   ledger row.
2. A description-only edit was a no-op, so the served graph never invalidated. The
   classifier compares `description` too.
3. The turn-end rescan ran on read-only turns and wiped a test workspace graph. It
   now runs only when the turn actually mutated (`wrote`).
4. The ledger refill let an older row win the badge (the route returns newest
   first). `marksFromChanges` keeps the highest revision.
5. The store ledger fixture used `g`, not a hex character, for an ast hash; fixed.

## Recorded quirks

- The workspace store test binary kept a stale 72-test fingerprint across runs
  until the file was touched; the final run rebuilds it to 78 tests.
- A first full run failed `a_stateful_typescript_sequence_runs_live_when_node_supports_stripping`
  (known-flaky Node runtime test); it passed on isolated rerun.

## Deviations (documented in GRILL)

- `moved` is recorded only for a file-path change; pure line shifts rewrite rows but
  add no badge.
- Step matching LCS runs in the store (both graphs exist there) and the UI consumes
  the recorded new step ids.
- `DraftStory` and call-edge highlights are intentionally not added: draft steps
  have no code hash or graph step id, and the function-level ledger cannot say which
  edge changed.

## Surface delivery

Pending the Desktop workflow for this commit; the browser and WSL CLI surfaces are
verified above.

# PRD-TRD — system store

**Status:** Locked by `GRILL-system-store.txt`
**Version:** 0.2.0

## Problem

Scanning a repository wrote `.fnscope/fn-graph.json` into that repository. A user who inspects
many projects accumulates manifest folders, caches and stale artifacts in every codebase. The
request is one local store for the whole machine.

## Behaviour

1. `fnscope scan <dir>` validates the graph and upserts it into the SQLite store. No `.fnscope`
   directory is created in `<dir>`.
2. `fnscope open <dir>` scans into the store, then serves the graph from the store.
3. `fnscope projects` lists stored projects with counts, scan time and canonical root.
4. `fnscope forget <dir>` removes one project and its child rows, including
   project-scope-keyed agent sessions, watcher state/findings, turns and pending
   sub-agent/REPL rows (snapshots are also deleted per assistant session on reset/delete,
   and snapshots above 512 KiB are rejected); re-opening the same folder starts clean.
5. `fnscope scan --out <dir>` writes `fn-graph.json` and, with `--enrich`, `enrich-cache.json`
   into that directory. This is the portable artifact path; it does not write the store.
6. A workspace config scans each scope into the store; `/api/scopes` lists them and switching
   works exactly as before.
7. The watcher rescans changed roots into the store; the server reloads when the project revision
   changes.
8. `--db <file>` and `FNSCOPE_DB` select the database. Defaults:
   - Windows `%LOCALAPPDATA%\fnscope\fnscope.db`
   - macOS `~/Library/Application Support/fnscope/fnscope.db`
   - Linux `$XDG_DATA_HOME/fnscope/fnscope.db` or `~/.local/share/fnscope/fnscope.db`
9. The enrichment cache lives in `enrich_cache`, keyed by `astHash`.
10. Derived/hidden ledgers are automatically bounded by age and count: `work_receipts`,
    terminal `watcher_claims`, terminal `session_waits`/`ask_user_questions`, delivered
    `subagent_messages`, closed `agent_sessions`, terminal `worker_assignments`, released
    `worker_leases`, `host_capability_audit`, stale unreferenced `enrich_cache` rows, and
    old `agent_traces`/`agent_events` (including bounded old payloads). User-visible
    assistant conversation tables (`assistant_sessions`, `assistant_messages`) are never
    pruned by default.
11. `Store::forget` also clears watcher claims, worker assignments/leases, skill promotions,
    API workbench endpoints/scenarios/auth profiles, session bindings/permission rules and
    both canonical-root and derived `project-<hash>` scope aliases. Server removal clears
    rescan scan/channel maps, terminal sessions owned by the scope, wait tasks, subagent
    workers, REPL workers and watcher wake slots.
12. Deleting one assistant session (watcher reset) cleans every derived row keyed by that
    session/owner tree: messages/bindings/compactions/inbox/scopes, waits/questions, turns
    and journal rows, subagent messages/assignments/leases, REPL snapshots, owner/child work
    receipts, and descendant agent sessions. Main-session rows stay intact.
13. New databases use `PRAGMA auto_vacuum = INCREMENTAL`; `reclaim_pages`/`reclaim_all_pages`
    run bounded incremental vacuum, and `compact_database`/`compact_if_needed` provide a
    one-time safe VACUUM for existing non-incremental databases while preserving rows.
14. Persistent wait tasks are cancellable by wait id, session id, owner or project scope;
    command waits have a bounded timeout and bounded stdout/stderr, and event/file waits
    expire at a bounded lifetime instead of leaking tasks or filesystem watchers.

## Store schema (v1)

`meta(key, value)`, `projects`, `functions`, `parameters`, `steps`, `callers`, `errors`,
`return_fields`, `enrich_cache`. Every child row carries `project_id`; functions carry a stable
`position` for ordering. `projects.revision` increments on every upsert and is the server cache
stamp. Foreign keys are on; WAL and a 5-second busy timeout are enabled.

## Server compatibility

- `ScopeConfig` gains an optional `projectRoot`; `WorkspaceConfig` gains an optional `dbPath`.
  Both default to absent, so existing file configs deserialize unchanged.
- A scope with `projectRoot` loads a normalized graph from the store; a scope with
  `manifestPath` keeps the file path.
- `GET /api/fn-graph.json`, `GET /api/scopes`, scoped graphs and invoke are unchanged.
- `WorkspaceConfig::single_store` builds the implicit default scope for a command-line open.

## Non-goals

- Cross-project call resolution.
- User-visible conversation history retention (requires an explicit separate setting).
- A migration UI.
- A shared database between Windows and WSL; each environment uses its own data directory unless
  `FNSCOPE_DB` points both at the same file.

## Addendum 2027-01-02 — skill reads are filesystem read-only

Project skill listing/reading never writes built-in skill files: `list_skills` and
`get_skill` resolve the 20 code-owned built-ins in memory (`builtin_skill`,
`builtin_skills`, `effective_skills`) and leave `.agents/skills` untouched when absent.
Explicit `Store::materialize_skill(root, skill_id)` writes only the selected skill;
`Store::cleanup_materialized_builtin_skills(root)` removes only fnscope-owned builtin files
whose `.fnscope-owner` digest still matches, preserving user-edited/unowned files. Browser
and test lanes open a scratch copy of `tests/fixtures/sample_app` so the tracked fixture
stays clean.

## Tests

- Store round-trip through normalized tables; revision increments; cache upsert; forget isolation.
- Retention bounds every derived ledger by age/count and keeps assistant history; stale
  enrich cache and old diagnostic payloads are pruned/truncated; caps hold for recent rows.
- Forget clears every listed table and scope alias; watcher-session deletion clears derived
  work and descendant agent sessions while leaving main history intact.
- New DBs use incremental auto-vacuum and reclaim deleted pages; existing DBs compact once
  via `compact_if_needed`/`compact_database` with rows preserved.
- Server store-backed scope serves and invalidates by revision; file-backed tests remain.
- CLI scan writes no project files, `--out` still writes a manifest, workspace scans all scopes
  into the store, and `projects`/`forget` operate on the store.
- Existing workspace/UI/release gates stay green.

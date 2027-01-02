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
- Scan history, pruning policy or a migration UI.
- A shared database between Windows and WSL; each environment uses its own data directory unless
  `FNSCOPE_DB` points both at the same file.

## Tests

- Store round-trip through normalized tables; revision increments; cache upsert; forget isolation.
- Server store-backed scope serves and invalidates by revision; file-backed tests remain.
- CLI scan writes no project files, `--out` still writes a manifest, workspace scans all scopes
  into the store, and `projects`/`forget` operate on the store.
- Existing workspace/UI/release gates stay green.

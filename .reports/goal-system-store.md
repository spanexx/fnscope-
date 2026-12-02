# Goal: system store (2026-12-02 → 2026-12-03)

## Objective

Remove per-repository `.fnscope` writes by moving every scanned project into one local SQLite
database, with normalized tables and the enrichment cache in the same store.

## Locked decisions

- OS data directory: Windows `%LOCALAPPDATA%\fnscope\fnscope.db`; macOS
  `~/Library/Application Support/fnscope/fnscope.db`; Linux
  `$XDG_DATA_HOME/fnscope/fnscope.db` (fallback `~/.local/share/...`); `--db`/`FNSCOPE_DB`.
- Normalized schema: `projects`, `functions`, `parameters`, `steps`, `callers`, `errors`,
  `return_fields`, `enrich_cache`.
- DB default; `scan --out` keeps the file artifact path.
- Cache in the DB.
- File-backed server scopes remain supported through additive `dbPath`/`projectRoot`.

## Implementation

- New `fnscope-store` crate (rusqlite bundled) with canonical roots, upsert, load, revision,
  list, forget and cache.
- Server registry loads store scopes and invalidates by `projects.revision`.
- Enrichment gained an `EnrichCacheStore` trait; CLI uses a store adapter.
- CLI `scan` defaults to the store; `--out`, `--db`, `projects`, `forget`.
- Store watcher rescans changed roots into the DB.
- Smoke/simulate scripts use isolated temporary databases.

## Gates

- `cargo test --workspace` -> 278 passed.
- `bash scripts/test-all.sh` -> `ALL_TESTS_OK` (smoke uses a temp DB).
- `bash scripts/check-culture.sh` -> `CULTURE_OK`.
- `bash docs/features/workspace-ui/simulate.sh` -> `WORKSPACE_SIM_OK`.
- CI `884b4f4` green on Linux, Windows x64, macOS x64 and ARM.
- Release `v0.2.0` published with four archives + `SHA256SUMS`; checksums verified.
- Installed 0.2.0 on Windows and WSL; `fnscope projects` is empty in both default stores.

## Follow-ups

- Pruning/history command, schema migration beyond `meta.schema_version`, batched graph loading.
- Optional bundled fonts and deep links (from the workspace UI pack).

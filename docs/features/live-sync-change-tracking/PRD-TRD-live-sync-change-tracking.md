# PRD-TRD — live sync, fnscope-owned change tracking and visual change effects

Pack: `live-sync-change-tracking`
Route: feature-pipeline
GRILL: `docs/features/live-sync-change-tracking/GRILL-live-sync-change-tracking.txt`
Contract: `docs/contract/rust-api.md` §51

## Outcome

An external edit (shell, editor, agent native tool) reaches SQLite and the UI without a
manual rescan. Every rescan records which functions changed and why, and the five
canvas views show it: a transient pulse, a calm badge until reviewed, a diff popover,
and a jump toast for off-screen changes.

## Behavior

- The server owns one watcher per workspace (desktop, browser and CLI workspace mode),
  disabled by `--no-watch` and in tests. It polls filtered metadata, skips the first
  baseline, settles 300 ms and asks the coordinator with source `watcher`.
- Every rescan trigger goes through one per-scope coordinator: single-flight, one
  coalesced trailing scan, full pipeline, timing metrics, `GraphChanged` broadcast.
- A rescan diffs the old and new graph by stable function id and records one change
  event with per-function rows (`added`, `modified`, `removed`, `moved`, `formatted`),
  line counts, a bounded unified diff and ast hashes.
- A no-op rescan keeps the revision and rewrites nothing.
- The UI subscribes to the scope event stream, hydrates unreviewed changes, pulses
  changed nodes for 3 s, keeps a badge until reviewed, and opens the stored diff.

## Store (schema 25)

```rust
pub const STORE_SCHEMA_VERSION: i64 = 25;

pub struct GraphChangeEvent {
    pub id: String, pub project_id: String, pub revision: i64,
    pub source: String, pub changed_paths_json: String,
    pub added_count: i64, pub modified_count: i64, pub removed_count: i64,
    pub moved_count: i64, pub formatted_count: i64, pub created_at: String,
}

pub struct GraphFunctionChange {
    pub id: String, pub event_id: String, pub project_id: String, pub revision: i64,
    pub function_id: String, pub function_name: String, pub file_path: String,
    pub change_kind: String, pub added_lines: i64, pub removed_lines: i64,
    pub diff_text: Option<String>, pub prev_ast_hash: Option<String>,
    pub next_ast_hash: Option<String>, pub changed_step_ids_json: Option<String>,
    pub reviewed_at: Option<String>, pub created_at: String,
}

pub struct GraphChangeSummary {
    pub project_id: String, pub revision: i64,
    pub function_count: usize, pub file_count: usize,
    pub added: usize, pub modified: usize, pub removed: usize,
    pub moved: usize, pub formatted: usize, pub unchanged: bool,
    pub event_id: Option<String>,
    pub added_ids: Vec<String>, pub modified_ids: Vec<String>,
    pub removed_ids: Vec<String>, pub moved_ids: Vec<String>,
    pub formatted_ids: Vec<String>, pub changed_paths: Vec<String>,
}

pub fn upsert_graph_from(&self, root: &Path, display_root: &str, label: &str,
    note: &str, graph: &FnGraph, source: &str) -> Result<GraphChangeSummary>;
pub fn list_project_changes(&self, root: &Path, unreviewed_only: bool, limit: usize)
    -> Result<(Vec<GraphChangeEvent>, Vec<GraphFunctionChange>)>;
pub fn mark_project_changes_reviewed(&self, root: &Path, function_ids: Option<&[String]>)
    -> Result<usize>;
```

Tables: `graph_change_events(id PK, project_id FK cascade, revision, source,
changed_paths_json, added_count, modified_count, removed_count, moved_count,
formatted_count, created_at)` and `graph_function_changes(id PK, event_id FK cascade,
project_id FK cascade, revision, function_id, function_name, file_path, change_kind,
added_lines, removed_lines, diff_text, prev_ast_hash, next_ast_hash,
changed_step_ids_json, reviewed_at, created_at)`. Both are deleted by `forget`.
Retention: newest 100 events per project.

Diff rules (inside the existing transaction, reading old rows with the same
`&Transaction`): id join; leftover removed/added pairs with equal name and ast hash
become `moved`; `modified` = ast hash changed; `formatted` = same hash, source text
changed; `moved` = same hash and source, file path changed (line-only shifts are not
ledger rows); `added`/`removed` otherwise. No ledger rows and equal counts means no
revision bump and no rewrite. `changed_step_ids_json` is the LCS over old/new step
code hashes (falling back to code) recording the new step ids that were inserted.

## Server

- `crates/fnscope-core/src/scan.rs`: public filtered walker
  `pub fn walk_source_files(root: &Path, options: &ScanOptions, visit: &mut dyn FnMut(&Path, &std::fs::Metadata)) -> std::io::Result<()>`
  reusing `PRUNED_DIRS`, includes/excludes and symlink skipping; `collect_files` uses it.
- `crates/fnscope-server/src/rescan.rs`:
  ```rust
  pub struct RescanCoordinator { /* store, registry, change bus, per-scope locks */ }
  pub struct GraphChanged { pub revision: i64, pub source: String,
      pub changed_paths: Vec<String>, pub added_fn_ids: Vec<String>,
      pub modified_fn_ids: Vec<String>, pub removed_fn_ids: Vec<String>,
      pub moved_fn_ids: Vec<String>, pub formatted_fn_ids: Vec<String> }
  impl RescanCoordinator {
      pub fn new(store: Arc<Store>, registry: Arc<ScopeRegistry>) -> Arc<Self>;
      pub fn subscribe(&self, scope_id: &str) -> tokio::sync::broadcast::Receiver<GraphChanged>;
      pub fn rescan(&self, scope_id: &str, source: &str) -> Result<GraphChangeSummary>;
  }
  ```
  `rescan` blocks on the per-scope lock, compares the filtered fingerprint with the
  last completed scan, runs scan + `upsert_graph_from` + `upsert_scanned_schemas` +
  breadcrumb relink + registry refresh + broadcast, and logs
  `scope=… source=… files=… fns=… scan_ms=… upsert_ms=… +a ~m -r >v =f`.
- `WorkspaceConfig` gains `watch: bool`; `WorkspaceServer::start` creates the
  coordinator (in `AppState.rescan`), and spawns `crates/fnscope-server/src/watcher.rs`
  when `watch` is true. `shutdown` stops it.
- Rescan triggers routed through the coordinator: `POST /api/workspace/refresh`,
  `POST /api/workspace/open`, scope `generate` apply, `workspace.write_file`,
  `workspace.patch_file`, `workspace.scanProject`, `workspace.generateCode`,
  Change Blueprint apply, OpenCode native mutating tool completion,
  `file.edited`/`file.watcher.updated`, and the end of every Built-in / OpenCode /
  external turn (before sealing).
- SSE `GET /api/scopes/{id}/events`: `event: graph`, data `GraphChanged` camelCase;
  heartbeat comment every 15 s; unknown scope 404.
- HTTP changes: `GET /api/scopes/{id}/changes?unreviewed=true&limit=50` ->
  `{ events, changes }`; `POST /api/scopes/{id}/changes/review` body
  `{ functionIds?: string[], all?: boolean }` -> `{ reviewed: usize }`.
- CLI: `--no-watch` now sets `WorkspaceConfig.watch`; `crates/fnscope-cli/src/watch.rs`
  and its spawn calls are removed (the server owns watching).

## UI

- `ui/src/lib/types.ts`: `GraphChanged`, `GraphChangeEventView`,
  `GraphFunctionChangeView`, optional `line/endLine/codeHash` on `Step`.
- `ui/src/api.ts`: `fetchProjectChanges`, `reviewProjectChanges`, `scopeEventsUrl`.
- `ui/src/lib/changeFeed.ts` (pure, tested): merge `GraphChanged` ids into a change
  map, badge label (`New`, `Updated +18/-2`, `Moved`, `Formatted`), step LCS helper
  fallback, file rollup.
- `App.tsx`: subscribe to the scope event stream, hydrate unreviewed changes on scope
  load, keep `recentChanges` (function id -> mark) and `fileChanges`, pulse for 3 s,
  refresh the graph on `GraphChanged`, handle review and jump.
- `NodeView.tsx`: `change` prop per node; badge + `.change-pulse` (reduced-motion
  disabled); distinct from `ring-warn`/`ring-accent`.
- `StoryView`/`StepList`/`DraftStory`: accent bar + wash on changed functions and on
  steps listed in `changedStepIds`.
- Diff popover: stored unified diff in a `<pre>` with added/removed coloring,
  **Mark reviewed** and **Clear all**.
- `ToastProvider.push` gains an optional action; off-screen changes show
  `name updated · source` with **Jump**.

## Simulation contract

`simulate.mjs` over the bundled pure helpers must show:
1. a GraphChanged merge producing added/modified/moved/formatted marks and a file rollup;
2. badge labels and diff line counts;
3. source label mapping and just-updated clearing.

Step matching (LCS over old/new step code hashes, new ids recorded) is covered by the
store's Rust unit tests, where both graphs exist.

## Non-goals

- Git HEAD lens (`execute_bounded`, read-only) stays Phase 4/optional.
- No `git2`/`gix`/`notify`.
- No new canvas view; `ViewId` remains the five locked values.
- No LLM goal watcher and no session-tree/sub-agent work (schema 26 follows).

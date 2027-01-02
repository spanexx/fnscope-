# Filesystem-first workspace

## Why

fnscope's project model grew around SQLite rows and a scanned function graph:
new projects are blueprint metadata plus an empty graph, goals/skills are
mirrored in SQLite, and the explorer was gated on scanned functions. Users
reason in folders/files, so an empty project looked broken and did not feel
like an IDE. The rule is simple: **the folder is the workspace**. SQLite stores
the blueprint and the scanned function index/cache; user-owned project files
(source, goals, skills) live on disk.

## Ownership split

| Thing | Canonical home | SQLite role |
| --- | --- | --- |
| Project folder / root path | filesystem | project identity/root cache |
| Blueprint (name, language, stack, notes) | SQLite | canonical metadata |
| Scanned functions/call graph | SQLite | canonical index built from disk |
| Source/config files | filesystem | none (file inventory read from disk) |
| Goal | `.agents/goals/GOAL.md` on disk | adopt/index/cache + metadata |
| Skills | `.agents/skills/<slug>/SKILL.md` on disk | adopt/index/cache |
| Annotations/plans/schemas/drafts | SQLite (design records) | canonical design data |

## Module boundaries

```
Filesystem API (server)
  list files/dirs, create, rename, delete, read, save, refresh events
        ▲
        │
Workspace UI (Explorer / Project workspace / New Project)
  always shows filesystem tree; functions are overlays/badges; creation in
  every state; folder/workspace copy; no graph-empty gate
        │
        ▼
DiskFirstGoalSkills (store adapter)
  read/adopt disk canonical files, write disk first, cache DB mirror;
  deletions propagate; UI/assistant APIs stay compatible
```

- The UI never invents a file tree from `FnGraph`; it renders real entries and
  attaches function nodes/badges to matching files.
- New Project creates/opens a folder and saves blueprint metadata; it does not
  require schema/draft/code.
- Goals/skills are ordinary files visible to the explorer/editor and coding
  agents; SQLite mirrors exist for queries and must not overwrite disk truth.

## Loopholes and guards

- **Cache overrides file edits** → disk reconciliation on list/read/state
  transitions; disk wins; conflict tests in store and server routes.
- **Deleted file resurrected by UI** → reads prune deleted cache rows and
  explicit deletes remove canonical files; no silent recreate on read.
- **Empty folder hides Extensions/`.agents` files** → explorer lists real
  directories including agent metadata or dedicated visible entries; hidden
  VCS/build dirs remain excluded.
- **Huge folders slow explorer** → bounded inventory/pagination and existing
  5k truncation; functions overlay independent.
- **Path escapes/Windows separators** → existing containment/normalization
  (UTF-8, `\`↔`/`, canonical root) reused; tests on both separators.
- **New project metadata lost** → blueprint in SQLite remains; optional
  disk export can be added later, but not required for folder-first UX.

## Implementation

- **Explorer/status (W1):** `ui/src/explorer/Explorer.tsx`,
  `ExplorerHeader.tsx`, `ModuleTree.tsx` render the server file/directory
  inventory in every status (zero functions included); `CanvasStatus.tsx` puts
  New file/New folder/Open folder first and schema/draft actions second;
  `ui/src/scope/workspaceIdentity.ts` derives the human folder label, path
  tooltip and `<project> — fnscope` title, never leading with `project-...`.
  Create/rename/delete are reachable from empty state, row controls, context
  menu, File menu and shortcuts (Ctrl+N, Alt+N, F2, Delete); the explorer header
  carries no permanent create buttons.
- **Folder-first New Project (W2):** `NewProjectDialog.tsx` +
  `BlueprintDetails.tsx` submit folder path only; `blueprint.ts` derives the
  name from the folder and treats language/framework/database/notes as optional
  metadata. `POST /api/workspace/create` creates a missing folder, derives a
  blank name from the folder, accepts blank language and returns
  `folder: {name, rootDir}`; store creation no longer writes `.agents` files.
- **Disk-first goals/skills (W3):** `crates/fnscope-store/src/store/
  goal_adoption.rs` and `skill_adoption.rs` reconcile disk on every read;
  `goal_file_helpers.rs`, `goals.rs`, `goal_history.rs`, `goal_state.rs`,
  `skills.rs` write/remove canonical files before SQLite cache updates. Disk
  edits update cache fields/revisions, disk deletions prune rows and reset
  active pointers without recreation, and explicit delete removes the
  canonical folder/file. Builtin skills stay code-owned read-only catalog
  entries resolved in memory (list/read never write them to disk; explicit
  `materialize_skill` writes only the selected skill and cleanup removes only
  fnscope-owned builtin files); custom skills are disk-canonical.
  `.agents` is visible in the file inventory while `.fnscope-*` markers are
  hidden from it.

## Future service

The persistent daemon (separate plan) owns filesystem watching, disk-first
sync and native shell events; this module contract stays the same so browser,
CLI and desktop all observe the same folder truth.

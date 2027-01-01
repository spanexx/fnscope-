# PRD-TRD â€” Source Control module

Pack: `source-control`
Date: 2026-12-28
Contract: `docs/contract/rust-api.md` Â§61

## Problem

fnscope already records file-function changes (schema 25) and Change Blueprints,
but the code is scattered across store, server routes and UI helpers. Git only
tracks files, while fnscope projects start from blueprints, schemas, drafts,
goals and skills that exist in SQLite before any file is generated. The Node
View diff popover also clips long diffs and cannot scroll.

## Goal

One black-box Source Control domain that owns fnscope's change history, plus a
status-bar entry and overlay drawer that shows changed blueprints and changed
files with a scrollable diff viewer. Git is an optional future adapter, never
the domain owner.

## Module contract

### Store facade `store::source_control`

Owns:

- Schema 25 graph ledger tables and diff/classify/retention/review behavior.
- Change Blueprint record methods (schema 23).
- Schema 32 `source_control_artifacts` rows: one row per artifact mutation with
  `id`, `project_id`, `kind` (`blueprint|schema|draft|goal|skill|annotation`),
  `artifact_id`, `title`, `change_kind` (`added|modified|removed`),
  `subtitle`, `diff_text`, `source`, `reviewed_at`, `created_at`.

Public facade keeps every existing `Store` method and exported type name:
`upsert_graph`, `upsert_graph_from`, `list_project_changes`,
`mark_project_changes_reviewed`, `create_change_blueprint`,
`list_change_blueprints`, `get_change_blueprint`, `change_blueprint_counts`,
`update_change_blueprint_status`, `link_annotation_change`, `GraphChangeEvent`,
`GraphFunctionChange`, `GraphChangeSummary`.

Additive:

```rust
pub struct SourceControlArtifactChange {
    pub id: String, pub project_id: String, pub kind: String,
    pub artifact_id: String, pub title: String, pub change_kind: String,
    pub subtitle: String, pub diff_text: Option<String>, pub source: String,
    pub reviewed_at: Option<String>, pub created_at: String,
}
pub fn list_source_control_artifacts(&self, root: &Path, limit: usize)
    -> Result<Vec<SourceControlArtifactChange>>;
pub fn mark_source_control_artifacts_reviewed(&self, root: &Path, ids: Option<&[String]>)
    -> Result<usize>;
```

Artifact mutations are recorded inside the store methods for project
blueprints, schemas, drafts, goals, skills, annotations and change blueprints.
Scanned/imported schemas are not user mutations and are not recorded.

### Server facade `source_control`

Owns change-blueprint HTTP routes, the `/changes` graph ledger routes, and the
additive unified route. `rescan.rs` and `watcher.rs` stay separate and reach the
ledger through `Store::upsert_graph_from` (store facade).

Existing routes unchanged:

- `GET /api/scopes/{id}/changes?unreviewed=&limit=`
- `POST /api/scopes/{id}/changes/review`
- `GET/POST /api/scopes/{id}/change-blueprints`
- `GET /api/scopes/{id}/change-blueprints/{change_id}`
- `POST /api/scopes/{id}/change-blueprints/{change_id}/apply|promote|reject`

Additive route:

`GET /api/scopes/{id}/source-control?limit=` returns

```json
{
  "events": [GraphChangeEventView],
  "changes": [GraphFunctionChangeView],
  "artifacts": [{
    "id": "sca_â€¦", "kind": "schema", "artifactId": "â€¦",
    "title": "Schema Â· Order", "changeKind": "modified",
    "subtitle": "field total added", "diffText": "--- previous\n+++ current\nâ€¦",
    "source": "user", "reviewedAt": null, "createdAt": "â€¦"
  }],
  "counts": { "changedFiles": 2, "changedBlueprints": 3, "total": 5 }
}
```

`POST /api/scopes/{id}/source-control/review` takes
`{ artifactIds?: string[], all?: bool }` and returns `{ reviewed }`.

### UI module `ui/src/source-control`

Facade `index.ts` exports:

- Pure change feed (`parseGraphChanged`, `marksFromChanges`,
  `changeMarksFromEvent`, `mergeChangeMarks`, `clearJustUpdated`,
  `changeBadgeLabel`, `changeBadgeTone`, `changeSourceLabel`,
  `fileChangeRollup`) moved from `blueprints/changeFeed.ts`.
- Change Blueprint helpers/types moved from `blueprints/changeBlueprints.ts`.
- `ChangeDiffPopover` (redesigned) and `ChangeBlueprintsPanel` (split under the
  450-line cap).
- `SourceControlDrawer`, `SourceControlTrigger`, and pure `sourceControlModel`
  used to group artifacts and changed files from graph rows.
- Old paths remain as thin compatibility re-exports until callers migrate.

Dependency DAG: UI `source-control` -> types/api/components primitives only.
Views import `source-control` facade; no sibling module reaches private files.

## UI behavior

- `ProvenanceStrip` shows an icon-only `Source Control` trigger (`GitBranch` icon,
  `data-source-control-trigger`); the pending change count is exposed in the accessible
  label/title instead of a visible text label or badge. Clicking opens the overlay drawer.
- Drawer (`data-source-control-drawer`) is a near-full-width right-side overlay over a dim
  backdrop (92vw default, resizable to 98vw); X, Esc and backdrop click close it.
- Tabs `Changes` (active, underlined) and `History`.
- `Changes` left column has a search field (`data-source-control-search`) filtering both
  groups (title/subtitle/path/function/diff text, all-token case-insensitive) and two
  collapsible section headers (`data-source-control-section="blueprints" | "files"`,
  `aria-expanded`) for `CHANGED BLUEPRINTS <N>` (blueprint, schema, draft, goal, skill,
  annotation with M/A badges and subtitles) and `CHANGED FILES <N>` (monospace path, M/A/D
  badge, `+N −M`). Pending goal proposals show an `Awaiting approval` chip and suppress
  `Mark reviewed`.
- Selecting a row shows its header and type chip (`blueprint change` for artifacts, `file
  change` for files), and a diff workspace (`fill`) that uses all remaining width and height
  rather than a compact box.
- Long diff lines scroll horizontally without a native scrollbar: overlay left/right chevron
  buttons (`data-diff-scroll-left`, `data-diff-scroll-right`) appear only when that direction
  is scrollable and scroll by 60% of the visible width. Vertical scrolling and the bottom fade
  stay intact.
- `History` rows are clickable (`data-source-control-history-row`): artifact rows switch to
  `Changes` and select the artifact; file change events resolve and reveal the matching changed
  file row, expanding its section and focusing it.
- The drawer's left edge is a resize separator (`data-source-control-resizer`,
  `role="separator"`); dragging left expands it (and ArrowLeft/ArrowRight nudges it), clamped to
  `min(720px, window width)..min(98vw, window width)` and persisted in `localStorage`.
- The file editor surfaces Source Control for the open file
  (`data-file-source-control-state`): `N unreviewed` or `Accepted`, an accept
  button that marks the file's pending function rows reviewed, and inline
  amber pending / green accepted line decorations on changed function spans.
- Node View popover body has bounded `max-height`, `overflow-y: auto`,
  `overflow-x: auto`, visible slim scrollbar, bottom fade hint when scrollable,
  header `Split | Unified` toggle, footer `Open in Source Control â†’` which opens
  the drawer focused on that item, and `Scrollable Â· N of N hunk`.

## Non-goals

- Running `git`, staging, committing, branches, remotes or network access.
- Changing schema 25 table shapes or existing route JSON.
- Rewriting the existing canvas badge model or page routes.
- Replacing Change Blueprints; they remain the guarded patch flow.

## Acceptance criteria

1. Wave 1 moves ledger/diff/routes/feed/popover/panel into `source_control`
   modules with identical existing API behavior and tests moved with code.
2. Wave 2 proves a schema/draft/annotation/blueprint mutation records an
   artifact row visible at the unified route.
3. Status bar shows an icon-only Source Control trigger whose accessible label/title carries
   the count; drawer opens/closes with keyboard, button and backdrop; both groups render from
   live data.
4. Node View popover scrolls vertically and horizontally without clipping and
   `Open in Source Control` focuses the item in the drawer.
5. All gates pass: fmt, workspace tests, UI tests/check/build, culture,
   modularity, browser lane evidence, critics recorded.

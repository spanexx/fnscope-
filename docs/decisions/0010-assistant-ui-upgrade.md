# 0010 - Assistant UI upgrade and the internal Blueprint inspection model

Status: accepted 2026-12-27.

## Context

The assistant drawer's visual language had grown into stacked bordered cards, green checkmarks
on every routine tool, opaque `Edit applied successfully.`/`Wrote file successfully.` rows, raw
PowerShell `NativeCommandError` dumps and a stuck inline Blueprint findings list. The reference
mockups combine OpenCode's calm, borderless action stream with FN Scope's warm dark graphite and
amber identity, and replace the inline Blueprint dropdown with a centered Blueprint Issues
modal with deterministic checks, auto-fixes and agent-authored annotation triage.

OpenCode's native tools (`read`, `edit`, `write`, `patch`, `grep`, `bash`) also emitted only
plain text into `Observation.output`, so the UI could not build grouped file edit cards,
token-level diffs, match pills or test cards from real data.

## Decisions

- **Palette and locked views stay.** `input.css` tokens and `ViewId`/`ScreenSnapshot` are
  unchanged; the upgrade uses the existing `--bg`..`--err` tokens and container queries.
- **Inspect is a server-owned model.** `BlueprintInspection` / `BlueprintIssue` are additive
  `fnscope-model` types; `fnscope-core::inspect_blueprint` implements exactly the five
  deterministic checks (`schema-empty:*`, `schema-relation-dangling:*`, `draft-edge-dangling:*`,
  `graph-unreviewed`, `annotations-active`) and returns complete PUT patches for the two
  dangling-reference cases. `watchers::run_checks` maps the same builder, so watcher findings
  and modal issues cannot drift. HTTP routes are `POST /api/scopes/{id}/blueprint/inspect`,
  `.../inspect/fix` and `.../inspect/annotations`; the read-only `workspace.inspectBlueprint`
  tool exposes the same payload to agents.
- **Auto-fixes are server-merged.** The fix route recomputes the inspection, applies each
  selected auto-fixable issue by loading the current schema/draft and removing the identified
  edge/relation, and returns the refreshed inspection. The UI then triggers the normal rescan.
- **Agent-authored annotations carry sub-anchors.** `Annotation` gains additive `anchor`
  (`afterStep`, `field`, `lineRange`) and `authorKind`; store schema 30 adds `anchor_json` and
  `author_kind` columns and backfills `author_kind = author`. The Blueprint annotation route
  creates notes through `create_annotation_note` only (`author=agent`), skips active duplicates
  for the same issue, and never resolves, dismisses or edits annotations (D-76). Human Resolve /
  Dismiss and verified Change Blueprint apply keep closure authority.
- **OpenCode native tools are normalized on the server.** `opencode.rs` turns native file
  edits/writes into file-change JSON (path, unified diff, added/removed counts, created flag),
  bash into shell-run JSON (command, output, exit code) and grep into search JSON
  (pattern, scope, matches); labels drop the `Run` prefix for native `read`/`edit`/`write`/`grep`.
  This is additive observation output; event kinds and the `data`-first contract stay intact.
- **The panel is a responsive single column or rail.** Docked/narrow panels use one centered
  column; transcript, `GO DEEPER` and composer share a centered readable column capped near 62%
  of wide containers. Detached/wide panels render a left side rail (Tasks, Watchers, Blueprint
  State) and hide the inline stickers that previously overlapped transcript text. The bottom
  live status strip spans the panel width.
- **Header consolidation keeps every control.** The header has one clickable pill
  (`● OpenCode · Both · 5 ▾`) plus `⋯`, detach `↗` and close `×`; the popover holds ENGINE,
  MODE (real ToolMode save honoring the env override), SESSION (full copyable id + trace log),
  SESSIONS list and the Clear / Export / Dock / Settings footer.

## Why

Inspection, fixes and annotation triage must agree with watcher checks and survive reload; a
client-only guess would drift and could forge authority. Structured observation output is what
lets the UI delete opaque success rows without inventing diffs. Keeping the work additive
preserves all locked views, contracts and the warm FN Scope identity.

## Consequences

- Store schema bumps from 29 to 30 (additive columns on `annotations`); older stores migrate in
  place and existing rows read as `author_kind = author` with no anchor.
- Watcher deterministic findings adopt the shared inspect builder's stable keys and
  error/warn/info severities; `run_checks` output shape is unchanged.
- Native OpenCode file edits now render from `metadata.diff` when present; when OpenCode omits
  a diff the server synthesizes one from the edit/write input, labelled as a normal diff.
- Dismiss in the Blueprint modal is session-local; clearing `graph-unreviewed` still requires
  reviewing changes in the ledger and clearing `annotations-active` requires human triage.

# PRD-TRD — Types/Models, annotations and Change Blueprint

Pack: `annotations-types`
Route: feature-pipeline
Phases: 1) Types/Models schema 21, 2) Annotations schema 22, 3) Change Blueprint schema 23

## Phase 1 — Types / Models (schema 21)

- Model `TypeDefinition { id, name, kind, description?, fields: SchemaField[], definition?, sourceFile?, origin, createdAt, updatedAt }`.
  `type_name_key(name)` normalizes names for cross-linking (`Guest Profile` -> `guestprofile`).
  Types live in their own `type_definitions` table and never overwrite Blueprint schemas;
  UI/context blocks show a matching schema when names normalize equally.
- Store schema bumps to 21: `type_definitions(project_id, id, name, kind, description, fields_json,
  definition, source_file, origin, created_at, updated_at)`, cascade/forget cleanup, CRUD
  (`list_types`, `get_type`, `create_type`, `update_type`, `delete_type`) with case-insensitive
  unique names and ids generated as `type_<hex>`. `steps` gains nullable `line`, `end_line`,
  `code_hash` columns for optional `Step` source spans (TypeScript adapter populates them with
  1-based start/end lines and an `fnv1a:` hash of the step snippet).
- HTTP routes: `GET|POST /api/scopes/{id}/types`, `GET|PUT|DELETE /api/scopes/{id}/types/{type_id}`.
- CLI parity v1 (read-only): `fnscope type list` and `fnscope type show --id <id>`.
- Context refs: canonical kind `type` (input alias `model`) resolves a type block with fields,
  description, raw definition and matching schema; schema blocks mention a matching type.
  UI `@` picker adds a `Types / Models` group; selecting a type attaches `Type / Model · Name`
  and opens the Goal workspace `Types / Models` tab.
- UI: Goal workspace gets a `Types / Models` tab with folded rows (name, kind, summary,
  matching-schema badge), expandable detail, Add type form (name, kind, description, fields
  `name: type` lines, definition) and Edit/Delete actions.

## Phase 2 — Annotations (schema 22)

- Model `Annotation { id, target_kind, target_id, target_name?, title, body, status, author,
  change_id?, resolved_by?, created_at, updated_at }` and `AnnotationReply { id, annotation_id,
  author, body, status ("planned" for agent proposals, "note" for replies), change_id?, created_at }`.
  Statuses: `open`, `stale`, `in_progress`, `resolved`, `dismissed`; `open + stale +
  in_progress` are active. Annotations start as user intent (`author: "user"`). Agents may
  add `planned` proposal replies, create their own open notes (`annotation.note`, fixed
  `author: "agent"`), and move only their own notes between `open` and
  `in_progress` (`annotation.setStatus` / `annotation.markInProgress`), starting from
  one of those two states. Agents can never
  resolve, dismiss or edit annotations, change a user-authored annotation's status, or
  reopen a human-closed note; `resolved`/`dismissed` authority remains only verified
  Change Blueprint apply/rescan or an explicit user click.
- Store schema 22 tables `annotations` and `annotation_replies` with cascade/forget cleanup,
  CRUD/list/filter/count helpers, `set_annotation_status`, `add_annotation_reply`.
- HTTP routes: `GET|POST /api/scopes/{id}/annotations`, `GET|PUT /api/scopes/{id}/annotations/{id}`,
  `POST .../{id}/reply`, `POST .../{id}/resolve|dismiss|reopen` (user clicks).
  `GET` returns `{ annotations, counts: { open, stale, resolved, dismissed, active } }`.
- Context refs kind `annotation`: id `all` renders all-open (`open` + `stale`, excludes
  `resolved`/`dismissed`) grouped by target with exact counts `showing X of Y open, Z stale`
  whenever the list is truncated (and always includes the counts line); id `<id>` renders one
  annotation with replies. `@annotation` attaches `{kind:"annotation",id:"all"}`.
- Agent tools: `annotation.list`, `annotation.get`, `annotation.note` (creates an open
  `agent` note), `annotation.reply` (only planned proposal / reply; tool schema has no
  resolve field), `annotation.setStatus` (`open|in_progress` for the agent's own active
  notes) and `annotation.markInProgress` (same owner-scoped authority). Plan mode
  advertises only `annotation.list`/`annotation.get`; no resolve/dismiss/edit tool exists.
  Annotation turns (context refs contain an annotation or prompt mentions `@annotation`)
  carry a clear policy block; built-in write/shell tools are blocked during such turns,
  while OpenCode native `bash` remains an explicitly documented policy-level guard (not an
  OS hard block) in its prompt/guidance.
- UI: Goal workspace `Annotations` tab with filter chips (Open & stale, Resolved, Dismissed, All),
  counts, create form (target kind/id/name, title, body), folded annotation rows with replies,
  explicit Resolve/Dismiss/Reopen user actions, and "Send to assistant" which attaches a chip and
  fills a review prompt without sending. Resolved/dismissed stay collapsed/filterable history
  and are never auto-deleted.
- Dispatch lifecycle + IDs (follow-up): annotations show their monospace id in the
  popover and overview rows; statuses gain `in_progress` ("In progress") set when an
  annotation context is actually sent with an assistant turn (UI marks on send;
  server auto-marks accepted turns; only open/stale move). Agents can call
  `annotation.markInProgress`/`annotation.setStatus` only on their own agent-authored
  notes between `open` and `in_progress` and can still never resolve/dismiss or move
  human-authored notes. Counts include
  `inProgress`, active filters include it, and inline/overview Send to assistant
  reveals the assistant drawer (closing Goal workspace if open). Top bar exposes a
  `Workspace` dropdown with Goal, Annotations, Skills, Types / Models and Plan by
  patch so sections are no longer nested under a Goal button.
- CLI parity v1: `fnscope annotation list [--status ...]` and `fnscope annotation show --id <id>`.
- In-view annotation UX (follow-up): `AnnotationsProvider` + `AnnotateTargetButton`
  (active count badge, drag-safe) + anchored `AnnotationPopover` (active annotations
  with Send to assistant / Resolve / Dismiss + quick note create + overview link).
  Buttons are placed on elements in every view: Node function/schema/draft cards and
  `ModelsStrip` model chips, Story HeaderCard/SchemaStory/ScopeStory/DraftStory,
  1-Hop current function/schema plus caller/callee/neighbour rows, Split/Raw via
  InspectSwitcher and Raw target, inspector headers and Types rows. Composer picker
  z-index is 70 (below Goal workspace 75 / AppModal 90) and closes on outside
  pointerdown so its empty state never appears above modals. Assistant-authored rows
  carry an `Agent note` badge in the overview and in-view popovers.

## Phase 3 — Change Blueprint (schema 23)

- Model `ChangeBlueprint { id, title, summary, annotation_ids: Vec<String>, status, patches:
  Vec<ChangePatch>, created_by, applied_at?, promoted_at?, created_at, updated_at }` and
  `ChangePatch { id, file_path, base_hash, start_line?, end_line?, replacement, old_text?,
  new_text?, status, applied_at? }`. `proposed_json`/patch payloads carry targeted span/hunk
  replacements only; full-file rewrites are rejected (server validation and apply guard).
- Store schema 23 tables `change_blueprints` and `change_blueprint_patches`; CRUD/list,
  `apply_change_patch` helper guarded by base file hash and exact segment match, promotion
  status updates; cascade/forget cleanup.
- Preview is always explicit: `POST /api/scopes/{id}/change-blueprints` accepts annotation-driven
  edit patches (including compact one-item previews; no minimum-count shortcut) and stores a
  `preview` blueprint. Applying (`POST .../{id}/apply`) is user/browser/API approval only:
  verifies each `base_hash` against the current file and exact old span text, writes only the
  targeted replacement, rescans the scope graph, marks patches/blueprint `applied`, and resolves
  linked annotations with `resolved_by: "apply"` only after verification succeeds. Any mismatch
  marks the blueprint `stale` / rejects without writing. Promotion (`POST .../{id}/promote`)
  records the explicit user promotion of an applied blueprint to `promoted`; rejection marks it
  `rejected`. No agent tool can apply or promote.
- UI: Goal workspace `Annotations` tab gets a Change Blueprint preview panel/flow: select open
  annotation(s) -> build a preview with patches (file path, base hash, start/end lines,
  replacement), compact one-item preview for small edits, Apply/Promote/Reject buttons with
  status and errors. Annotation "Resolve" remains explicit user click or derived from verified
  apply.
- CLI parity v1: `fnscope change list` and `fnscope change show --id <id>`; apply/promote stay
  browser/API approval only.

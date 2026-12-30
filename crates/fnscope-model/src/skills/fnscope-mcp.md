# fnscope MCP Workflow Cookbook

## Multi-step sequencing
1. Inspect the active goal (`goal.get`) and the existing `blueprint.listSchemas`,
   `blueprint.listDrafts` and `plan.list`.
2. Create schemas first and keep the returned `sch_...` ids.
3. Add relations with `targetSchemaId` set to a real `sch_...` id, never a schema name.
4. Create drafts (`name` and `kind` are required), then wire edges with the real
   `dfn_...` and `sch_...` ids.
5. Save one ordered `plan.upsert` referencing the created ids. Before marking a patch
   `done`, attach stored `sch_...` schemaIds and/or `dfn_...` draftIds; after code-first
   work call `workspace.scanProject`, inspect `blueprint.listSchemas`/`blueprint.listDrafts`
   and backfill the scanned ids via `plan.upsert`. Then stop: do not edit source files
   unless the user asked.
6. Verify what you saved (`blueprint.getDraft`, `plan.get`) before answering with the ids.

## Annotation / Change Blueprint
- Triage all open annotations first (`annotation.list` with status open) and ask which to
  handle before proposing.
- Reply with `annotation.reply`; never claim an annotation is resolved or dismissed -
  agents cannot do that.
- Propose changes only; applying a Change Blueprint is a user click in the UI.

## Gotchas
- Use ids, not names. A 400 that hints `sch_...` means retry with that id.
- `blueprint.upsertDraft` requires `kind`; inputs use `fieldType`; steps carry
  title/detail/code.
- A `workspace.generateCode` dry run stays authoritative unless the blueprint changed.
- Read list output before creating duplicates; one upsert per record.

## Oversized output
- `goal.get` and `workspace.read_file` may return an INCOMPLETE warning with an outline.
  Read the remaining offsets before planning.

## UI etiquette
- Use `ui.switchView`, `app.focus` and `app.navigate` only when the user asked to see
  something, and read the snapshot before describing it.

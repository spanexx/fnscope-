---
name: fnscope-code
description: "QuickJS limits, exact return shapes, gotchas and one-script recipe for Code Mode."
---

# fnscope Code Mode QuickJS Cookbook

# fnscope Code Mode QuickJS Cookbook

Use this before multi-step Code Mode work. Aim for 1-3 `code.run` scripts: build the
blueprint, write files, then verify or live-test.

## Runtime and hard limits
- JavaScript only in embedded QuickJS; TypeScript is rejected.
- No OS/Node APIs: `fs`, `process`, `fetch`, `WebSocket`, `EventSource`, `require`,
  `Buffer` and `import('node:*')` are unavailable. Only `fnscope.*` calls and
  `fnscope.log(...)` exist.
- Per script: 100,000-character source; 120 s timeout (clock pauses during approval); 120
  nested calls; 256 MB memory including ArrayBuffers; 1 MB JS stack; 4 MB result/output
  spill cap (larger payloads return truncation metadata plus a spill path).
- Plan mode rejects every `[mut]` call before dispatch. Catch the `FnscopeError`; do not
  retry mutating calls in plan mode.
- Without a live UI, do not call `ui.*` or `app.*`. In limited access, if a call fails with
  `permission_unavailable`, stop and tell the user clearly.

## Exact return shapes and gotchas
- `workspace.read_file` returns `{ path, lines, offset, limit, truncated, text, root }`, not
  a raw string and not `.content`. Read `.text` and check `.truncated`.
- `workspace.list_dir` returns `{ path, entries }` (directory names end in `/`) and
  `await fnscope.list()` returns `[{ name, mutating, summary }]` (plan mode omits mutating
  tools). Check `Array.isArray(...)` before `.map(...)` on those arrays.
- `blueprint.upsertSchema` relations use `kind`, a real `targetSchemaId` (`sch_...`, never a
  name) and `sourceField`. Never send both `field` and `sourceField` on one relation
  (`invalid schema: duplicate field sourceField`).
- `blueprint.upsertDraft` requires `name` and `kind` (for example `command`, `query`,
  `handler` or `helper`). Updating a draft replaces its rows: omitted `edges` are deleted
  (`edgeCount: 0`). Resend existing `edges` or re-wire edges after updating.
- `blueprint.wireEdge`: one target form only - `targetSchemaId`, `targetDraftId`, or
  `targetKind`+`targetId`. `targetKind` with `targetSchemaId` fails: empty `targetId`.
- `workspace.generateCode` defaults `dryRun: true`; a dry-run plan stays authoritative
  unless the blueprint changed. Use `dryRun: false` only when ready to write. If it plans
  or emits skeleton `.txt` notes instead of runnable source, do not loop retrying it; write
  real files with `workspace.write_file`, using valid ESM relative imports (for example
  `./models.ts`) and `import type` where needed; the end-of-script rescan picks them up.
- Trust successful mutations: do not immediately re-read files or re-call `get*`/`list*`
  to confirm a mutation echo unless an error says state changed. Check `edgeCount` when
  `edges` could have been omitted, and read generated files before patching them.

## Canonical one-script workflow
One script per phase; keep ids in locals; return only a tiny JSON summary.

```js
const s = await fnscope.blueprint.upsertSchema({
  schema: { name: 'Room', fields: [{ name: 'id', fieldType: 'string', required: true }] }
});
const d = await fnscope.blueprint.upsertDraft({
  draft: { name: 'checkIn', kind: 'handler', steps: [{ title: 'Check in guest' }] }
});
try {
  await fnscope.blueprint.wireEdge({
    fnId: d.fnId, kind: 'reads', targetSchemaId: s.schemaId
  });
  const plan = await fnscope.plan.upsert({
    title: 'Hotel flow',
    patches: [{ title: 'Room + checkIn', schemaIds: [s.schemaId], draftIds: [d.fnId] }]
  });
  return { schemaId: s.schemaId, fnId: d.fnId, planId: plan.planId };
} catch (err) {
  return { tool: err.tool, kind: err.kind, message: err.message, summary: err.summary, hint: err.hint, data: err.data };
}
```

- Wrap risky or optional calls in `try { ... } catch (err) { ... }`; read `FnscopeError`
  fields `.tool`, `.kind`, `.message`, `.summary`, `.hint` and `.data`.
- `await fnscope.describe('namespace.tool')` returns one compact schema only when a
  signature is unclear or validation fails. Never dump schemas or full lists into chat.
- Use `fnscope.log(...)` sparingly; return a compact summary with IDs, counts and status.

## Rescans and costs
- DB-only mutations (`blueprint.*`, `plan.*`, `goal.proposeEdit`) trigger 0 filesystem
  rescans.
- Filesystem-mutating calls (`workspace.write_file`, `workspace.patch_file`,
  `workspace.generateCode` with `dryRun: false`, `workspace.invokeFn`, `terminal.run` and
  similar) coalesce into exactly 1 final `GraphChanged` rescan at script exit.

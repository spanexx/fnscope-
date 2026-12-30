---
name: fnscope-cli
description: "Canonical fnscope tool loop, safe JSON input and core payloads for CLI mode."
---

# fnscope CLI Workflow Cookbook

# fnscope CLI Workflow Cookbook

Advanced reference for CLI tool mode. The standard path is already in the system
prompt: `fnscope snapshot` -> `fnscope tool describe` -> `fnscope tool batch` ->
`fnscope tool call`.

## Canonical loop
1. Read state: `fnscope snapshot` (goal, schemas, drafts, plans). For the full goal use
   `fnscope goal show --offset 1 --limit 80`.
2. Fetch specs in one call:
   `fnscope tool describe blueprint.upsertSchema blueprint.upsertDraft blueprint.wireEdge plan.upsert`.
3. Mutate with `fnscope tool call <name> --json ...`, or one `fnscope tool batch` when
   later steps need ids returned by earlier ones.
4. Verify only on error: a successful mutation echoes the persisted ids and counts.

## Batch with $ref binding
`fnscope tool batch --file calls.json` (or `--json -`, `--json '<array>'`) runs the
array in order and stops at the first failure. A step's observation data is bound with
`as`, and later arguments interpolate `$alias.path` (whole-string refs keep their JSON
type; array indices work, e.g. `$x.items.0.id`):

```json
[
  {"as":"user","tool":"blueprint.upsertSchema","args":{"schema":{"name":"User","fields":[{"name":"id","fieldType":"string","required":true}]}}},
  {"as":"draft","tool":"blueprint.upsertDraft","args":{"draft":{"name":"loadWallet","kind":"function","steps":[{"title":"Look up wallet"}]}}},
  {"tool":"blueprint.wireEdge","args":{"fnId":"$draft.fnId","kind":"reads","targetSchemaId":"$user.schemaId"}}
]
```

Real paths: `$user.schemaId`, `$draft.fnId`, `$edge.edgeId`, `$plan.planId`.

## Safe JSON input
- Tiny object (POSIX): `fnscope tool call goal.list --json '{}'`.
- Multi-line or quote-heavy payloads: use a file or stdin.
  - `fnscope tool call plan.upsert --file /tmp/plan.json`
  - `fnscope tool call plan.upsert --json @/tmp/plan.json`
  - `fnscope tool call plan.upsert --json -` then paste JSON and send EOF (Ctrl-D);
    on POSIX you can also use a heredoc: `... --json - <<'EOF' ... EOF`.
- cmd/PowerShell: write the payload to a file first and pass `--file`; avoid nested quotes.
- Read the exit code and stderr: the server's validation message is the best hint.

## Core payloads (real shapes; take ids from output)
- Schema: `{"schema":{"name":"User","fields":[{"name":"id","fieldType":"string","required":true}]}}`
- Relation (use the User `sch_...` id):
  `{"schema":{"name":"Wallet","fields":[{"name":"ownerId","fieldType":"string","required":true}],"relations":[{"sourceField":"ownerId","targetSchemaId":"sch_...","kind":"belongsTo","label":"owner"}]}}`
- Draft (`kind` is required; inputs use `fieldType`):
  `{"draft":{"name":"loadWallet","kind":"function","module":"wallet","inputs":[{"name":"walletId","fieldType":"string","required":true}],"steps":[{"title":"Look up wallet","code":"return db.wallet.findUnique({ where: { id: walletId } });"}]}}`
- Edge: `{"fnId":"dfn_...","kind":"reads","targetSchemaId":"sch_..."}`
  (or `targetDraftId`, or `targetKind` + `targetId`)
- Plan: `{"title":"Patch 1","patches":[{"title":"Schemas and draft","schemaIds":["sch_..."],"draftIds":["dfn_..."]}]}`
- Goal edit proposal (the user approves it): `{"title":"...","intent":"...","note":"why"}`
- Annotation reply: `{"annotationId":"ann_...","body":"planned: ..."}`

## Gotchas
- Use `sch_...` / `dfn_...` ids, never names. A 400 that hints an id means retry with that
  id, not re-list everything.
- List before creating: avoid duplicate schemas, drafts and plans.
- Dry-run authority: a `workspace.generateCode` dry run stays authoritative unless the
  blueprint changed.
- Plan mode blocks mutating calls (HTTP 403). Present the plan instead of retrying.
- `ui.*` and `app.*` are unavailable in CLI mode; say so instead of calling them.
- Paging: `fnscope goal show --offset <n> --limit <n>`. If output says INCOMPLETE or
  truncated, read the remaining pages before planning.

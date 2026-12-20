# fnscope CLI Workflow Cookbook

## Canonical loop
1. Read state first: `fnscope goal show --offset 1 --limit 80`, then
   `fnscope tool call goal.list`, `blueprint.listSchemas`, `blueprint.listDrafts`, `plan.list`.
2. Fetch every spec you need in one batched call:
   `fnscope tool describe blueprint.upsertSchema blueprint.upsertDraft blueprint.wireEdge plan.upsert`.
3. Mutate with `fnscope tool call <name> --json ...`, then verify with the matching get/list call.

## Safe JSON input
- Tiny object (POSIX): `fnscope tool call goal.list --json '{}'`.
- Multi-line or quote-heavy payloads: use a file or stdin.
  - `fnscope tool call plan.upsert --file /tmp/plan.json`
  - `fnscope tool call plan.upsert --json @/tmp/plan.json`
  - `fnscope tool call plan.upsert --json -` then paste the JSON and send EOF (Ctrl-D);
    on POSIX you can also use a heredoc: `fnscope tool call plan.upsert --json - <<'EOF' ... EOF`.
- cmd/PowerShell: write the payload to a file first and pass `--file`; avoid nested quotes.
- Read the exit code and stderr: the server's validation message is the best hint.

## Core payloads (real shapes; take ids from output)
- Schema: `{"schema":{"name":"User","fields":[{"name":"id","fieldType":"string","required":true}]}}`
- Relation (use the User `sch_...` id):
  `{"schema":{"name":"Wallet","fields":[{"name":"id","fieldType":"string","required":true},{"name":"ownerId","fieldType":"string","required":true}],"relations":[{"sourceField":"ownerId","targetSchemaId":"sch_...","kind":"belongsTo","label":"owner"}]}}`
- Draft (`kind` is required; inputs use `fieldType`):
  `{"draft":{"name":"loadWallet","kind":"function","module":"wallet","inputs":[{"name":"walletId","fieldType":"string","required":true}],"steps":[{"title":"Look up wallet","code":"return db.wallet.findUnique({ where: { id: walletId } });"}]}}`
- Edge: `{"fnId":"dfn_...","kind":"reads","targetSchemaId":"sch_..."}`
  (or `targetDraftId`, or `targetKind` + `targetId`)
- Plan: `{"title":"Patch 1","patches":[{"title":"Schemas and draft","schemaIds":["sch_..."],"draftIds":["dfn_..."]}]}`
- Goal edit proposal (the user approves it): `{"title":"...","intent":"...","note":"why"}`
- Annotation reply: `{"annotationId":"ann_...","body":"planned: ..."}`

## Gotchas
- Use `sch_...` / `dfn_...` ids, never names. A 400 that hints an id means retry with that id,
  not re-list everything.
- List before creating: avoid duplicate schemas, drafts and plans.
- Dry-run authority: a `workspace.generateCode` dry run stays authoritative unless the blueprint changed.
- Plan mode blocks mutating calls (HTTP 403). Present the plan instead of retrying.
- `ui.*` and `app.*` are unavailable in CLI mode; say so instead of calling them.
- Paging: `fnscope goal show --offset <n> --limit <n>`. If output says INCOMPLETE or truncated,
  read the remaining pages before planning.

## Verify
- Schema / draft / edge: `blueprint.getSchema {"schemaId":"..."}`, `blueprint.getDraft {"draftId":"..."}`
- Plan: `plan.get {"planId":"..."}`

# VERIFY — internal UI action bus (item 1)

## Commands and real output

- `npm --prefix ui test` → `# tests 79`, `# pass 79`, `# fail 0`.
  The eight new tests cover one valid envelope per verb, unknown verb/action, missing arg, wrong
  enum, destructive classification, confirmation gating, handler failure, `dispatchAll` stop
  order, header caps and the long-header drop path.
- `node ui/scripts/check-ui.mjs` → `UI_CHECK_OK (118 source files)`.
- `bash ui/build.sh` → `dist/app.js 723.9kb`, `dist/app.css 47806`, build done.
- `bash scripts/check-culture.sh` → `CULTURE_OK`.

## Behaviour verified

- `validateEnvelope` accepts UI switch/select/open/close/focus/terminal actions, blueprint
  upsert/delete/wire actions, workspace check/fix/generate/scan/invoke actions and terminal
  open/run.
- `terminal.run`, schema/draft deletion and non-dry-run code generation return
  `confirmation-required` until re-dispatched with `allow: true`; an unallowed command handler is
  never called.
- A handler throw becomes `{status: 'failed', error}`; invalid envelopes never reach a handler.
- `dispatchAll` runs in order and stops at the first confirmation.
- The active context header dedupes ids, caps at 24, and serializes as valid JSON under 900
  characters; an over-long header drops ids from the tail rather than corrupting the line.

## Browser note

This item has no server or visual change, so the interactive evidence lands with item 2, where the
assistant actually dispatches envelopes. No console check is claimed for this commit.

## Files

`ui/src/actions/{types,contextHeader,bus,ActionBusProvider,index}.ts`,
`ui/src/App.tsx`, `ui/src/terminal/Terminal.tsx`, `ui/scripts/test-lib.mjs`,
`scripts/check-culture.sh`, `ui/dist/*`.

## 0.15.1 — first-class new-project action

The catalog now includes `ui.newProject` (optional `name`, `path`, `language`, `framework`,
`database`, `notes`). It opens the existing New Project dialog with the stack prefilled; the user
chooses the folder and confirms, so no files are created by the action itself. The server allowlist
and system prompt now tell the model to use it for "create/start a new fnscope project" instead of
scaffolding a sibling through `terminal.run` unless a shell scaffold is explicitly requested.
Contract §23 lists the action. Browser evidence: a mock answer with
`ui.newProject {name:"nest-app",language:"TypeScript",framework:"NestJS",database:"PostgreSQL + Prisma"}`
produced a done `UI.NEWPROJECT` chip, no terminal chip, and a dialog with the exact prefill and an
empty path; zero console errors. The UI catalog test covers empty and prefilled envelopes.

# IMPL — assistant session export

## Phase 1 — pure export builder

- Add `ui/src/assistant/exportSession.ts` with `collectToolCalls`, `buildSessionExport`,
  `renderSessionMarkdown` and `exportSessionFilename`.
- Fold action/observation/permission/failure events by `callId`; include child scopes.
- Keep the JSON envelope versioned and the Markdown free of raw transport JSON.
- Add a pure UI test in `ui/scripts/test-lib.mjs` covering ids, tool calls, child scopes,
  Markdown content and the file name.
- Validate: `npm test` in `ui/`.

## Phase 2 — session id in the runtime

- Add `sessionId` to `AssistantRuntime` and provider state.
- Set it from `fetchAssistantSession(...).session.id`, `response.sessionId` and
  `resetAssistantSession(...).session.id`.
- Reset it on project change; include it in the provider value and dependency list.
- Validate: TypeScript build.

## Phase 3 — header menu and download

- Add the `Download` icon to the assistant header before AI setup.
- Add a local menu with Markdown and JSON items, outside-click/Escape close and a disabled state
  when `turns.length === 0`.
- Build the payload with the current scope, turns, mode, access, focus and session id.
- Refresh the raw archive with the existing session GET, merge it losslessly with live turns,
  then download with a `Blob` and temporary anchor; no new server route.
- Validate: `bash ui/build.sh`, `node ui/scripts/check-ui.mjs`, `npm test`.

## Phase 4 — docs and gates

- Add `GRILL`, `PRD-TRD`, `IMPL`, `VERIFY`, a decision record and a CHANGELOG entry.
- Run `cargo fmt --all -- --check`, `cargo test --workspace`, UI tests, `check-ui`,
  `check-culture.sh`, `check-changelog.sh`, `check-release-notes.sh`.
- Open a PR from `feature/assistant-session-export`; do not merge or tag without approval.

## Acceptance

- The export icon is visible in the assistant header.
- Markdown and JSON downloads both contain `mN` message ids and resolved tool calls.
- The JSON keeps the events and child scopes; the Markdown reads as a transcript.
- No store, API or agent-loop change is required.

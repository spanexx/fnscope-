# VERIFY — assistant session export

## Evidence

- The assistant header has an **Export session** icon next to Clear Working Focus and AI setup.
- The menu offers **Markdown (.md)** and **JSON (.json)**; both download immediately and close
  the menu. Outside click and Escape close it.
- The JSON export uses `fnscope.session.v1` and includes:
  - session id and scope/focus metadata,
  - every message with `mN`/`local-N`, role, content, status, context and reply reference,
  - raw `AgentEventView` rows and child scopes,
  - resolved `toolCalls` with `callId`, tool, args preview, risk, reason, permission, observation,
    duration, output and failure.
- The Markdown export includes the same ids and tool calls in readable form.
- The icon is disabled when the working view has no messages.
- Legacy servers that do not return a session id export `sessionId: null`; message refs still use
  `mN`.

## Automated gates

- `bash ui/build.sh`: passed; rebuilt `dist/app.js`, `dist/app.css`, `dist/index.html`,
  `dist/theme.js`.
- `npm --prefix ui test`: **136 passed, 0 failed**, including the new session-export test.
- `node ui/scripts/check-ui.mjs`: `UI_CHECK_OK (149 source files)`.
- `bash docs/features/assistant-session-export/simulate.sh`: `SESSION_EXPORT_SIM_OK`.
- `cargo fmt --all -- --check`: clean.
- `cargo test --workspace`: 674 passed, 0 failed (no Rust code changed).
- `bash scripts/check-culture.sh`: `CULTURE_OK`.
- `bash scripts/check-changelog.sh --all`: `CHANGELOG.md` valid.
- `bash scripts/check-release-notes.sh --all`: release notes valid.

## Manual check

The pure test uses a two-turn session with a `workspace.traceSymbol` call and a child
`workspace.read_file` call. It asserts the Markdown contains `m1`, `m2`, the tool names, the
observation summaries, the session id and the focus path, and that the JSON filename is
`fnscope-stage1-agent-2026-12-13_10-20-30.json`.

## Notes

This is a UI-only feature. It does not change the store schema, the assistant archive, the SSE
stream or the agent loop, and it does not move the `v0.18.0` tag.

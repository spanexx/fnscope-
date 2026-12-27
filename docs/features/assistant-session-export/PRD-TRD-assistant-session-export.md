# PRD-TRD — assistant session export

## Why this exists

A checked and archived assistant session is only visible inside the dock. The `mN` ids are used
by Reply and `@mN`, and the tool calls are the evidence for the answer, but there is no way to
save either of them. The user asked for an export icon in the assistant header that produces
Markdown or JSON with message ids and tool calls.

## What it does

- The assistant header shows one **Export session** icon next to Clear Working Focus and AI setup.
- Clicking it opens a small menu with **Markdown (.md)** and **JSON (.json)**.
- The icon is disabled while the working view has no messages.
- Choosing a format downloads a file immediately; the menu closes.
- JSON is a lossless `fnscope.session.v1` object. Markdown is a readable transcript.
- Both formats start with the same metadata: session id, scope id/label/root, export time, mode,
  access and the focused function when one is active.
- Every message carries its archive ref (`mN`) or a stable `local-N` fallback, role, content,
  status, origin, context, reply reference and the tool calls resolved from its events.
- Export refreshes the raw archive through the existing session GET before building, so
  focus-hidden rows, empty placeholders and watcher origins are preserved; an optimistic local
  prompt is paired with its archived row instead of exporting twice.
- Tool calls carry the agent scope id, `callId`, tool name, arguments preview, risk, reason,
  permission decision, observation (`ok`, summary, simulated, duration, output, child scope) and
  failure when one exists.

## Simulation contract

The pure export test must show:

1. A user turn renders as `mN · user`, an assistant turn as `mN · assistant · status`.
2. `ActionProposed` and `Observation` with the same `callId` collapse into one tool call with the
   real summary and duration.
3. A child scope call appears in the export with its own scope id.
4. The Markdown contains the ids, tool names, summaries and the session/focus metadata.
5. The JSON keeps the raw events and the resolved `toolCalls` array under the versioned schema.
6. The file name is `fnscope-<scope-slug>-<timestamp>.<md|json>`.

## Technical design

### Pure builder

`ui/src/assistant/exportSession.ts` owns:

- `collectToolCalls(scopeId, events)` — folds `ActionProposed`, `PermissionAsked`,
  `PermissionReplied`, `Observation` and `ActionFailed` by `callId`.
- `buildSessionExport(input)` — maps `Turn[]` into `SessionExport`, including raw events and child
  scopes.
- `renderSessionMarkdown(exportValue)` — human-readable transcript.
- `exportSessionFilename(exportValue, format)` — safe, timestamped name.

The builder imports only types; no React and no DOM, so the UI test can bundle and call it.

### JSON shape

```json
{
  "schema": "fnscope.session.v1",
  "sessionId": "sess-...",
  "scope": { "id": "project-...", "label": "Stage1 Agent", "rootDir": "agent" },
  "focus": { "id": "validate-arguments", "name": "validate_arguments", "filePath": "src/lib.rs" },
  "exportedAt": "2026-12-13T10:20:30.000Z",
  "mode": "build",
  "access": "full",
  "messages": [
    {
      "id": 1,
      "ref": "m1",
      "role": "user",
      "content": "Audit this function.",
      "toolCalls": [],
      "events": [],
      "childScopes": {}
    }
  ],
  "toolCalls": [
    {
      "scopeId": "s2",
      "callId": "call-...",
      "tool": "workspace.traceSymbol",
      "argsPreview": "{\"symbol\":\"validate_arguments\"}",
      "risk": "read",
      "observation": { "ok": true, "summary": "traced ...", "simulated": false, "durationMs": 4 }
    }
  ]
}
```

### Provider

`AssistantProvider` already receives `session.id` from `fetchAssistantSession` and
`response.sessionId` from each ask. Store that as `sessionId` on the runtime so the panel can
label the export. On project change, reset it to `null`; on hydration, reset or clear, replace it
with the server's id.

### UI

- `AssistantPanel` adds a `Download` icon and a small `role="menu"` popover.
- The download uses a `Blob` and a temporary `<a download>`; no new server route.
- The panel refreshes the archive with the existing `GET /api/scopes/{id}/assistant/session`.
- The menu closes on outside click, Escape or choosing a format.
- The icon is disabled with no turns; the menu items are ordinary buttons with visible focus
  rings.

## Non-goals

- No server-side session download endpoint.
- No change to the assistant archive, SQLite schema or SSE events.
- No PDF or ZIP.
- No editing or importing a session file.
- No change to the released `v0.18.0` tag.

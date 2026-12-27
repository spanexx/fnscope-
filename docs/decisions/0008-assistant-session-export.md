# 0008 - Assistant sessions export as versioned JSON or readable Markdown

Status: accepted 2026-12-13.

## Context

The assistant archive is visible only inside the dock. The `mN` ids are referenced by Reply and
`@mN`, and the tool calls are the evidence behind an answer, but there is no way to save either
of them.

## Decisions

- **One header menu, two formats.** The assistant header gets an Export session icon with
  Markdown and JSON choices. It is disabled while no messages are in the working view.
- **JSON is lossless and versioned.** `fnscope.session.v1` carries the session id, scope, focus,
  messages with `mN` refs, raw events, child scopes and a resolved `toolCalls` list.
- **Markdown is for people.** It carries the same ids and tool calls but not the raw event JSON.
- **Browser-controlled lossless download.** At export the panel refreshes the raw archive through
  the existing session GET, overlays live turns/events, then builds a `Blob` and downloads it.
  No new server route, store change or event; hidden rows and `origin` survive.
- **Tool calls are resolved, not guessed.** `ActionProposed` and the matching `Observation`,
  permission and failure events fold by `callId`; child scopes keep their own scope id.

## Why

The archive is the evidence. Exporting it should preserve the identifiers a user can quote and
the tool results a reviewer needs, while keeping the file formats simple enough to open anywhere.

## Consequences

- A legacy server that never returns `sessionId` exports `null`; message refs still use `mN`.
- The JSON can grow with the raw event log; that is intentional for the lossless format.
- The feature uses existing session APIs and does not move the `v0.18.0` tag.

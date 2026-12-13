# 0003 - Stream thoughts, resolve focus, preview approvals and persist replies

Status: accepted 2026-12-13.

## Context

The ReAct trace rendered one thought summary after each model call, approvals
showed raw argument JSON, and the user could not tell the agent to isolate a
function, schema, draft or file. The thread also opened at an arbitrary scroll
position and messages had no copy/reply affordance. These are five separate
surfaces but one trace contract: the event stream must carry enough for the UI
to render live, and the archive must keep what the user pointed at.

## Decisions

- **Streaming thoughts ride the existing event log.** `ThoughtDelta` rows are
  appended per provider fragment and broadcast by the same SSE feed; no second
  WebSocket or side channel is introduced. The completed summary replaces the
  streamed text so history stays bounded.
- **Provider streaming is best effort.** The OpenAI adapter asks for
  `stream: true`, parses SSE frames and falls back to the normal JSON body. A
  backend that cannot stream forwards one delta, so every model call still
  produces a thought row.
- **Focus resolution lives on the server.** `workspace.setFocus` searches the
  scanned graph, blueprint and files in one place, returns the resolved record,
  and the controller emits `FocusChanged`. The event field is `targetKind`
  because the enum's internal tag already uses `kind`; the value set is
  unchanged.
- **Approval previews are written where the call is known.** The controller
  formats the exact command, file operation or tool arguments before asking.
  The UI never has to reconstruct intent from raw JSON.
- **Replies are an additive archive column.** `reply_to_seq` and `reply_snippet`
  are nullable, migrated in place, and the quoted content enters only the hidden
  prompt tail. The typed user text stays byte-identical.
- **Scroll loyalty is a UI rule, not a server concern.** The thread follows new
  rows only within 56 px of the bottom; open, project switch and hydration force
  the bottom once, and a send restores following.
- **The trace is flat and segmentable.** A turn is not one gated card: the scope
  renders as a borderless `Used N ...` group, and `InterimMessage` prose splits
  later steps into another group. One turn can therefore surface information and
  continue working without sealing everything into one box.

## Why

One append-only event stream keeps live and historical traces identical. Server
side focus resolution is the only place that can see graph, blueprint and disk
together. Formatting the preview at the decision point removes a second,
divergent description in the browser. Nullable reply columns avoid rewriting
existing archive rows while preserving the `m<N>` reference contract.

## Consequences

- A chatty provider produces one persisted row per fragment. The UI caps the
  live text at 12K characters and the completed summary replaces it.
- `FocusChanged` consumers must read `targetKind`; `kind` remains the envelope
  tag.
- A gateway that ignores `stream` still works, but its thought text appears in
  one chunk rather than token by token.

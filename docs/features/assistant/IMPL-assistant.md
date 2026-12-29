# IMPL — bounded in-UI assistant (0.3.0)

## Server

- `crates/fnscope-server/src/assistant.rs` (new)
  - `AssistantMessage`, `AssistantRequest`, `AssistantContextSummary`, `AssistantResponse`.
  - `build_context(graph, scope_label, fn_id, include)` returns the rendered prompt plus the
    disclosure summary.
  - `system_prompt`, `normalize_question`.
  - `AssistantBackend` trait and `OpenAiAssistant` OpenAI-compatible adapter using `ureq`.
  - Caps: 12,000 source chars, 12 callers, 12 callees, 40 steps, 3 included neighbours, 12
    history turns, 2,000 question chars.
  - Unit tests cover source inclusion, caller counts, no unrelated source, a requested direct
    neighbour, and source trimming.
- `crates/fnscope-server/src/lib.rs`
  - `pub mod assistant`; `AppState.assistant: Option<Arc<dyn AssistantBackend>>` built from
    `OpenAiAssistant::from_env()`.
  - `POST /api/scopes/{id}/assistant` and `POST /api/assistant`.
  - `answer_in_scope` normalizes the question, loads the scope graph, builds bounded context,
    appends `Question: …`, and runs the blocking backend on `spawn_blocking`.
  - `assistant_error` returns the assistant response shape for 400/502/503.
  - `GET /api/health` adds `assistant.configured`; existing fields remain.
  - Tests use `MockAssistant` and assert source/callers present, unrelated source absent,
    include-neighbour allowed, unknown function/empty question rejected, 503 setup state, and
    health disclosure.
- `crates/fnscope-server/Cargo.toml` adds the workspace `ureq` dependency.

## UI

- `ui/src/lib/types.ts` — assistant request, message, context summary, response and health types.
- `ui/src/api.ts` — `askAssistant(scope, request)` and `fetchHealth()`.
  - Assistant URL follows the compatibility flag: `/api/assistant` or
    `/api/scopes/{id}/assistant`.
  - Non-2xx assistant bodies are parsed so 503 setup guidance is not replaced by a generic HTTP
    error.
- `ui/src/assistant/context.ts` — pure neighbour selection and context disclosure helpers.
- `ui/src/assistant/AssistantPanel.tsx` — floating robot, 380px panel, quick prompts, context
  chips, one-hop neighbour toggles (max 3), setup/error states, answer disclosure.
- `ui/src/assistant/index.ts` — public export.
- `ui/src/App.tsx` — mounts the panel beside the shell when a scope and function are selected.
- `ui/src/input.css` — fixed bottom-right assistant placement and mobile sizing.
- `ui/scripts/test-lib.mjs` — tests direct-neighbour selection and the disclosure line.

## Decisions

- **No automatic widening.** `include` is the only widening mechanism; the server intersects it
  with direct callers/callees before reading source.
- **Blocking backend off the async reactor.** `ureq` runs inside `spawn_blocking`.
- **Setup is a first-class state.** Health reports capability and 503 carries the variable names.
- **Conversation resets on context change.** A new function or scope starts a fresh thread so old
  answers cannot be mistaken for the new selection.
- **Server error shape stays small.** The assistant route uses `{ok,error}` for expected failures;
  scope lookup keeps the existing `{error}` 404 shape.

## Presentation (0.5.2)

- Assistant text renders as Markdown with `react-markdown` plus `remark-gfm`, so `**bold**`,
  inline code, ordered/unordered lists, headings, links, tables and fenced code appear as
  formatting instead of raw markers.
- Only user turns keep a bubble. The assistant turn is a plain block on the panel: the old
  bordered/background wrapper was removed, and the Markdown container has no background, border or
  padding of its own.
- `.assistant-markdown` in `ui/src/input.css` styles prose, lists, code and tables with the existing
  Paper/Graphite tokens.
- The context disclosure line stays below the prose with a thin separator, not a message box.
- The system prompt asks for a direct answer under 120 words, at most three supporting points, and
  one `Follow-up:` line grounded in a real caller, callee or step from the supplied context.

## Release

Version `0.3.0`, additive to the 0.2.0 store and 0.1.0 workspace UI. No schema or existing route
changes. `0.5.2` only changes assistant presentation and stored-scope naming; the bounded context
and API are unchanged.

## Operator actions (2026-12-09, additive)

- `AssistantRequest.fnId` is optional; an empty id builds a scope-level context.
- One `fnscope-actions` fence is stripped, validated and capped at four; `AssistantResponse.actions`
  carries the survivors. Contract §23 records the additive shape.
- `ui/src/assistant/actions.ts` hydrates chips; the panel executes through the item-1 action bus,
  stops at destructive consent, and keeps failures on the chip.
- The chat now resets on a project switch only. An executed action that changes the selection no
  longer erases its own chips; the next request still carries the current `fnId` and context header.
- A vision model may receive one compact viewport image per request; `ui.captureViewport` and the
  camera toggle are gated by `AiSettingsView.vision`. Contract §24.
- An optional Speech Spark proxy adds mic/speaker controls only when a provider resolves; no
  provider means no control and no error. Contract §25.
- Evidence: `docs/features/assistant-actions/`, `docs/features/vision-hook/` and
  `docs/features/voice-adapter/`.

## Click-away, HUD task dropdown and docked stickers (2026-12-29)
Files added:
- `ui/src/assistant/useAssistantClickAway.ts` - outside-pointer close hook with exclusions.
Files changed:
- `ui/src/assistant/AssistantPanel.tsx` - calls the click-away hook while open.
- `ui/src/assistant/LiveOperatorReply.tsx` - Tasks N/M footer toggle + dropdown list.
- `ui/src/assistant/LiveOperatorHud.tsx` - passes ticker tasks/peek state into the reply
  surface and suppresses the tall peek card while an expanded reply is visible.
- `ui/src/assistant/LiveOperatorParts.tsx` - extracted `HudPeekCard`.
- `ui/src/assistant/stickerPlacement.ts`, `stickerDrag.ts` - vertical-only drag; stickers
  always dock to panel edge / viewport right or drawer clearance.
- `ui/scripts/test-lib.mjs` - updated placement tests + click-away/tasks/hud/peek source test.

- HUD markdown preview: added ReactMarkdown/remarkGfm to `LiveOperatorReply.tsx`, raw reply
  content in `LiveOperatorHud.tsx`, and `.assistant-markdown.hud-markdown` compact table/scroll
  styles in `ui/src/input.css`.

- Highlight scrolling: replaced `node.scrollIntoView` in `AssistantPanel.tsx` with
  `scrollElementIntoViewInList` (`scroll.ts`); added `overflow: clip` to the
  `html[data-api-workbench='true'] .ws-assistant-dock[data-open='true']` rule.

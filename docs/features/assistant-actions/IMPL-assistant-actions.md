# IMPL — assistant operator actions (item 2)

## Server

- `crates/fnscope-server/src/assistant.rs`
  - `AssistantRequest.fn_id` gains `#[serde(default)]`; empty means a scope-level turn.
  - `AssistantActionEnvelope` (verb, action, args map, optional reason) and the closed
    `ACTION_ALLOWLIST`.
  - `parse_action_block(answer)` strips one `fnscope-actions` fence, decodes an array or a single
    object, skips invalid/unknown entries and caps at four. A missing fence leaves the answer
    untouched; an unterminated fence leaves it untouched too.
  - `build_scope_context(graph, label)` renders counts plus a bounded function index and returns a
    `scopeOnly` summary with no selected source.
  - `AssistantResponse.actions` (serde default, omitted when empty) and
    `AssistantContextSummary.scope_only`.
  - `system_prompt()` names the fence, the four verbs, the max-four rule and the consent rule.
- `crates/fnscope-server/src/lib.rs` — scope-level branch in `answer_in_scope`; parser applied to
  the backend answer; `actions` added to success and error bodies.
- Tests: fence strip/parse, malformed/unknown drop, four-cap, byte-identical no-block answer,
  scope context, system prompt wording, and a scoped route test with `fnId: ""`.

## UI

- `ui/src/lib/types.ts` — `AssistantAction`, `scopeOnly`, `actions`.
- `ui/src/assistant/actions.ts` — chip hydration (UI catalog re-validation), running/outcome/cancel
  transitions, context-note line, spoken summary helper.
- `ui/src/assistant/AssistantPanel.tsx`
  - `useActionBus()` supplies the dispatcher and the current header.
  - Every request appends `Active context: <compact JSON>` after mentions.
  - The composer is enabled by a loaded scope, not by a selected function; `fnId` is empty when no
    function is selected.
  - Assistant turns keep chips; `runChips` executes in order with `allow=false`, stops at consent
    or failure. Allow re-dispatches that chip and continues; Cancel cancels this and later chips.
  - Reply keys use a monotonic turn id, so chip updates cannot land on the wrong turn.
- `ui/scripts/test-lib.mjs` — chip hydration, outcome mirror, consent path, context note, spoken
  summary.

## Decisions

- **One fence, one parser.** No JSON-in-prose heuristic, so an unrelated code block cannot execute.
- **Server trims, UI re-validates.** The server protects the model contract; the UI owns handler
  authority.
- **Chips are per-turn, not global.** A later answer cannot overwrite an earlier confirmation.
- **A conversation belongs to the project, not the selection.** The old reset on `fn?.id` erased
  action chips the moment a create selected the new block. Reset now happens only on a project
  switch; the next turn still sends the current `fnId` and header, so context cannot silently leak.
- **Scope turns name the project.** The operator sees why no function source was sent.

## Gate

`cargo fmt --all -- --check`, `cargo test --workspace`, `npm --prefix ui test`,
`node ui/scripts/check-ui.mjs`, `bash ui/build.sh`, `bash scripts/check-culture.sh`.

# Live operator — optimized delivery plan

This document replaces the four prompts in `live_operator_assistant_voice_plugin_roadmap.md`
with prompts that name the real fnscope surfaces. It is written from the repository, not from
the roadmap's assumptions. The original roadmap stays as the intent record; this file is the
implementation contract.

## Goal contract

**Outcome.** The in-app assistant can drive the workspace through a small, validated action bus,
shows what it did inline, can see the viewport only when the active model supports vision, and can
optionally speak and listen through Speech Spark without breaking when it is absent.

**Evidence.**
- `npm --prefix ui test` (pure helpers bundled by `ui/scripts/test-lib.mjs`).
- `node ui/scripts/check-ui.mjs`.
- `bash ui/build.sh` (committed `ui/dist`).
- `cargo fmt --all -- --check`, `cargo test --workspace` in WSL Debian.
- `bash scripts/check-culture.sh`.
- Browser facts from a seeded database: an action creates and selects a schema; a delete stops at a
  confirmation card; a text-only model receives no image; the mic is hidden when the voice probe
  fails; console clean.

**Scope.** UI action bus, assistant action envelopes and chips, vision-gated viewport capture,
Speech Spark TTS/STT adapter behind a local server proxy. No new store schema, no MCP tool schemas,
no changes to the function graph model.

**Authority.** Everything inside this plan is delegated. A locked contract change stops the stack.

**Budget.** Two attempts per item, then record the blocker and keep the stack green below it.

## Facts discovered before writing the prompts

- All workspace state lives in `ui/src/App.tsx` (1939 lines). It already owns every operation the
  operator needs: `setView`, `selectFunction`, `selectSchema`, `selectDraft`, `openSchemaEditor`,
  `openDraftEditor`, `openInvoke`, `closeDrawer`, terminal state in `uiState`, `openGenerate`,
  `confirmGenerate`, schema/draft persist handlers, and `refreshGraph`.
- `ui/src/api.ts` already exposes `createSchema`, `updateSchema`, `deleteSchema`, `createDraft`,
  `updateDraft`, `deleteDraft`, `generateCode`, `fetchBlueprintCheck`, `applyBlueprintPatch`,
  `invokeFunction`, and `askAssistant`. The dispatcher must call these, never invent a parallel
  write path.
- Canonical payload builders already exist: `ui/src/lib/schema.ts::buildSchemaPayload` and
  `ui/src/lib/drafts.ts::buildDraftPayload`. New blocks omit ids so the server assigns them.
- Canvas/drawer anchors exist: `#fnscope-canvas`, `#fnscope-drawer`, `#fnscope-assistant-panel`.
- The assistant route is function-scoped today: `AssistantRequest.fn_id` is a required `String` and
  `build_context` rejects an unknown/empty id. A scope-level turn must be added before the operator
  can create the first schema on an empty project.
- `AssistantPanel.tsx` disables the composer when `fn` is null. That gate has to move to "scope is
  loaded" for operator turns.
- The terminal is a self-contained panel; it has no external `run` entry point yet. Add one
  (`pendingCommand` prop) so `terminal.run` is honest.
- CSP is `default-src 'self'`, `connect-src 'self'`. The browser cannot call Speech Spark on
  `:3847` directly. A same-origin Rust proxy is required, not optional.
- Speech Spark STT is `POST /api/stt/transcribe?sessionId=…&sequence=…` with raw `Ogg/Opus` or
  `WAV` as the body. TTS is `POST /api/tts/piper/synthesize` with `{text, voiceID}` returning WAV.
- The browser build has no rasterizer today. `html-to-image` is the smallest safe addition; CSP
  already allows `img-src data:`.
- Rust passes format and tests; UI tests are pure modules bundled by esbuild. Do not add a DOM test
  runner for this work.

## Decisions taken now (with why)

1. **One action envelope, four verbs, no MCP schemas.** The model sees fewer tokens and the UI
   validates every field locally. Rejected: exposing the 35+ MCP tool schemas to the assistant.
2. **The bus is UI-owned, the proxy is server-owned.** Blueprint and workspace actions call the
   existing REST routes; the server only gains the assistant-action parser, vision flag and voice
   proxy. Rejected: a generic server command executor, which would duplicate authorization.
3. **Confirmation is a bus outcome, not a prompt string.** Destructive envelopes return
   `needs-confirmation` with a preview; the chat renders `[Allow]`/`[Cancel]`. Rejected: trusting the
   model to ask nicely.
4. **Operator turns may be scope-level.** `fn_id` becomes optional; scope-level context carries the
   project summary and the active context header. Rejected: forcing a function selection before the
   first schema can be created.
5. **Vision is a server capability flag, checked twice.** `ai_settings` reports `vision` from the
   model name; the assistant route also rejects an image for a non-vision model. Rejected: letting
   the browser decide alone.
6. **Voice talks to the local server, never to a third origin.** The proxy keeps CSP, CORS and token
   handling in one place. Rejected: relaxing `connect-src`.
7. **Speech Spark is optional; the browser is the fallback.** Probe it before showing the mic. If no
   provider is available, render nothing and log no error. Rejected: a permanently visible disabled
   mic.
8. **No new store schema.** Actions and drafts ride existing schemas. Rejected: an action audit
   table.

## Optimized Prompt 1 — Internal UI Action Bus

```
Feature: internal UI action bus and 4-verb dispatcher (stack item 1)

Repo: fnscope. Work only in this worktree. Read AGENTS.md, docs/contract/rust-api.md §10 and the
files below before editing.

Build a pure TypeScript action layer under ui/src/actions/ and wire it into App.tsx. No server
change in this item.

1. Envelope and catalog (ui/src/actions/types.ts)
   - ActionVerb = 'ui' | 'blueprint' | 'workspace' | 'terminal'.
   - ActionEnvelope = { verb, action, args, reason? }.
   - ACTION_CATALOG with exactly these actions:
     ui: switchView {view: story|map|split|raw|node};
         selectBlock {kind:'function'|'schema'|'draft', id, additive?};
         openDrawer {drawer:'schema'|'draft'|'invoke'|'assistant', id?, mode?:'create'|'edit'};
         closeDrawer {}; focusBlock {kind, id}; toggleTerminal {open?};
         captureViewport is reserved for item 3 (do not implement yet).
     blueprint: upsertSchema {schema}, deleteSchema {schemaId}, upsertDraft {draft},
         deleteDraft {draftId}, wireEdge {draftId, targetSchemaId, kind, label?}.
     workspace: checkBlueprint {}, applyFix {patch}, generateCode {dryRun? (default true),
         overwrite? (default false)}, scanProject {path?}, invokeFn {fnId, args?}.
     terminal: open {}, run {command}.
   - Validate verb, action, required arg types and enum members. Reject unknown keys? No: preserve
     forward compatibility, but ignore them. Validation returns {ok, envelope} | {ok:false, error}.
   - isDestructive(envelope): blueprint.deleteSchema, blueprint.deleteDraft,
     workspace.generateCode where dryRun === false, terminal.run. Include a one-line preview.
   - The catalog must be shared by the parser test and the assistant chip renderer.

2. Context header (ui/src/actions/contextHeader.ts)
   - buildContextHeader({scope, view, selected, drawer, visibleBlockIds}) returns
     {activeScope, activeView, selected, openDrawer, visibleBlockIds}.
   - Cap visibleBlockIds at 24 and the serialized header at 900 chars; drop ids, never invalid JSON.
   - serializeContextHeader returns one compact JSON line for the assistant request.

3. Dispatcher (ui/src/actions/bus.ts)
   - createActionBus(handlers) where handlers maps 'verb.action' to async (args) => ActionOutcome.
   - dispatch(envelope): validate -> destructive without allow -> {status:'confirmation-required',
     preview}; destructive with allow -> run; success -> {status:'done', message, data?}; handler
     throw -> {status:'failed', error}. Never throw from dispatch.
   - dispatchAll(envelopes, allow?) runs in order and stops at the first confirmation/failure.
   - Export a human summary per action for chips ("Created schema User", "Switched to Map").

4. App wiring (ui/src/App.tsx, ui/src/api.ts only if an exported call is missing)
   - Build the handler map with the existing callbacks. Blueprint handlers must use
     buildSchemaPayload/buildDraftPayload, then refresh the list (`setSchemaRefreshKey`,
     `setDraftRefreshKey`). update with an existing id, create without one.
   - ui.selectBlock clears competing selections exactly as selectFunction/selectSchema/selectDraft
     already do.
   - ui.focusBlock selects and switches to the view that can show the block (map for schema/draft,
     story for function). Add a `fnscope:focus-block` CustomEvent only if needed; do not fake zoom.
   - terminal.open sets uiState.terminalOpen=true. terminal.run opens the terminal and queues the
     command through a new `pendingCommand` prop on ui/src/terminal/Terminal.tsx
     ({seq, command}); the effect calls the same submit path as Enter.
   - workspace.scanProject: path -> openWorkspace(path), then requestReload; no path ->
     refreshWorkspace, then requestReload.
   - workspace.invokeFn uses invokeFunction and returns the response in `data`.
   - Keep the bus instance stable (useMemo) and expose {dispatch, contextHeader, busy} through a
     small React context (ui/src/actions/ActionBusProvider.tsx) so AssistantPanel can use it in
     item 2. Do not pass it through ten props.

5. Tests (ui/scripts/test-lib.mjs)
   - valid envelope for each verb/action; unknown verb/action; missing/wrong arg; enum rejection.
   - destructive classification and confirmation outcome; handler throw becomes failed;
     dispatchAll stops at confirmation.
   - header serialization caps and valid JSON.
   - one positive parser test per verb.

Gate: npm --prefix ui test; node ui/scripts/check-ui.mjs; bash ui/build.sh; bash
scripts/check-culture.sh. Write docs/features/action-bus/{GRILL,PRD-TRD,IMPL} and a VERIFY with the
command output. Do not run cargo (no Rust change).
```

## Optimized Prompt 2 — Assistant runtime and inline actions (surgical change)

```
Surgical change: connect the assistant to the action bus (stack item 2, base = feat/action-bus).

1. Server parser (crates/fnscope-server/src/assistant.rs, lib.rs)
   - Accept a scope-level turn: AssistantRequest.fn_id becomes #[serde(default)] String; an empty
     id builds a scope-level context (project label, counts, schemas/drafts summary if loaded) and
     marks the summary `scopeOnly: true`. A non-empty unknown id still returns 400.
   - Instruct the model in system_prompt to append at most one fenced block:
       ```fnscope-actions
       [{"verb":"ui","action":"switchView","args":{"view":"map"}}]
       ```
     No prose inside the block; at most 4 envelopes; only the catalog verbs/actions.
   - parse_action_block(answer) -> (answer_without_block, Vec<ActionEnvelope>). Trim whitespace,
     cap 4, ignore malformed entries with a warning-free empty list (never fail the answer).
     AssistantResponse gains `actions: Vec<ActionEnvelope>` (serde default, skip when empty).
   - Unit tests: one valid block is stripped and returned; malformed/unknown is ignored; >4 is
     capped; no block leaves the answer byte-identical; scope-level context works.

2. UI parser and execution (ui/src/assistant/)
   - Reuse the UI ACTION_CATALOG validation on the returned envelopes. Ignore invalid ones.
   - Render one chip per envelope with status queued/running/done/failed/needs-confirmation and the
     human summary. Destructive envelopes render [Allow] [Cancel] inline; Allow re-dispatches with
     allow=true.
   - After a failed chip, show the error on the chip, not as a chat error.
   - Keep all existing read-only behavior (explain, mentions, neighbours, blueprint inspect).
   - Enable the composer whenever a scope is loaded, not only when `fn` is selected; when no
     function is selected the placeholder names the project and operator commands.
   - Append the context header to each request as a short system-like note in the question (the
     server does not need a new field for item 2).

3. Verification
   - Unit tests in ui/scripts/test-lib.mjs for: chip state machine, invalid envelope ignored,
     confirmation path, and summary text.
   - Rust tests above.
   - Browser: with a seeded DB, ask "create a User schema with email string required"; the schema
     appears on the canvas, the chip says created, selection is User. Ask to delete it; the chip
     stops at Allow, and Cancel leaves it. Zero console errors.

Gate: cargo fmt --all -- --check; cargo test --workspace (CARGO_BUILD_JOBS=1); npm --prefix ui test;
node ui/scripts/check-ui.mjs; bash ui/build.sh; bash scripts/check-culture.sh. Update contract §23
(additive: assistant actions + optional fn_id + scope-level summary) and the assistant IMPL/VERIFY.
```

## Optimized Prompt 3 — Vision-gated viewport hook

```
Feature: vision-gated viewport capture (stack item 3, base = feat/assistant-actions).

1. Capability flag (crates/fnscope-server/src/ai_settings.rs)
   - Add `vision: bool` to AiSettingsView. Compute with a pure is_vision_model(model) allowlist:
     gpt-4o, gpt-4.1, gpt-4-turbo, gpt-5, o3/o4, claude-3/4, gemini, llava, llama-3.2-vision,
     qwen-vl, deepseek-vl, glm-4v, pixtral, internvl, minicpm-v. Unknown = false.
   - Rust tests: vision model true, text model false, unknown false, empty false.

2. Request and provider (assistant.rs, lib.rs)
   - AssistantRequest gains `#[serde(default)] image: Option<String>`.
   - Reject an image when the active model is not vision-capable (400 "model does not accept
     images") and when it is not a `data:image/(png|jpeg|webp);base64,` string or exceeds 2 MB
     decoded. Never log the payload.
   - AssistantBackend::answer gains `image: Option<&str>`; OpenAiAssistant sends the user message as
     a content array [text, image_url] only when an image is present. Text-only calls keep the
     string content shape byte-compatible.
   - Tests: text-only request with image rejected; data URL accepted; provider body shape for both
     cases (extract a pure build_messages helper and test it).

3. UI gate and capture (ui/src/vision/)
   - shouldAttachViewport({model, requested, question}) returns true only when settings.vision and
     (requested or question matches /look|layout|clip|overlap|spacing|screenshot|capture|viewport|
     why is this|inspect the canvas/i). Pure, tested.
   - captureViewport(target) uses html-to-image toJpeg on #fnscope-canvas or #fnscope-drawer,
     max width 1024, quality 0.62, background matching the active surface. Return a data URL.
   - Add html-to-image to ui/package.json and package-lock.json. CSP already permits img-src data:.
   - ui.captureViewport enters the catalog now, handler returns {data: dataUrl, target}.
   - Assistant panel: a camera toggle appears only when settings.vision; attaching shows a chip
     "Viewport attached", and the request carries image only when shouldAttachViewport is true.
   - Do not capture when the panel is closed or the target element is missing; return a failed
     outcome with a plain message.

4. Verification
   - UI tests: gate matrix (vision text-only, requested without vision, keyword hit, no hit).
   - Rust tests above; browser: text-only model shows no camera and no image in the request; a
     vision model captures a JPEG, chip appears, answer returns. Zero console errors.

Gate: same six commands as item 2. Contract §24 (additive image field + vision flag). Update
ai-settings and assistant VERIFY.
```

## Optimized Prompt 4 — Pluggable voice adapter

```
Feature: pluggable voice adapter for Speech Spark (stack item 4, base = feat/vision-hook).

1. Server proxy (new crates/fnscope-server/src/voice.rs; route in lib.rs)
   - Why a proxy: CSP connect-src is 'self'; the browser cannot reach :3847.
   - Config: FNSCOPE_SPEECHSPARK_URL (default http://127.0.0.1:3847),
     FNSCOPE_SPEECHSPARK_TOKEN (optional bearer), FNSCOPE_SPEECHSPARK_VOICE (default
     en_US-lessac-medium). Never echo the token.
   - GET /api/voice/status -> {available, provider:"speechspark", tts, stt} by probing
     GET /api/health with a 1.5 s timeout; 401/unreachable = available false, HTTP 200 body still
     healthy. No error text leaks the token.
   - POST /api/voice/tts {text, voiceId?} -> proxy POST /api/tts/piper/synthesize, return the WAV
     bytes with audio/wav. Cap text at 600 chars.
   - POST /api/voice/stt?sessionId=&sequence= with a raw audio/wav body -> proxy
     POST /api/stt/transcribe, return the JSON body. Cap body at 512 KB.
   - Tests: URL composition, text/body caps, status degrades to available:false on connection
     refused (bounded), no token in output. Keep all network tests loopback and short.

2. UI plugin layer (ui/src/voice/)
   - VoicePlugin { id, isAvailable(), startListening(onText, onError), stopListening(), speak(text) }.
   - SpeechSparkPlugin talks only to the fnscope routes above: status probe, WAV TTS via fetch ->
     AudioContext.decodeAudioData -> BufferSource (CSP-safe), WAV recording via MediaRecorder ->
     decode -> encodeWav (pure, tested) -> POST stt. Transcript replaces the composer draft.
   - resolveVoicePlugin({status}) returns SpeechSpark when both directions answer, otherwise null.
     Zero-breakage: null hides the mic; no console error, no thrown promise. The roadmap requires
     the mic hidden when Speech Spark is absent; external OS dictation and text chat remain.
   - Assistant panel: mic button only when a plugin resolves; while listening show a pulsing state
     and a Stop control; a speaker toggle enables auto-speak of the first 240 chars of each answer.

3. Verification
   - UI tests: provider-resolution matrix; encodeWav header/length for 2 samples; transcript
     append helper; speak text cap.
   - Rust tests above.
   - Browser: with Speech Spark stopped, no mic and no console error; with status available mocked
     at the route, mic renders, speak request hits /api/voice/tts, a recorded clip posts to
     /api/voice/stt. Stop the service afterwards and verify the console stays clean.
   - Do not add a browser automation dependency.

Gate: same six commands as item 2. Contract §25 (additive voice routes/config). Update voice
GRILL/PRD-TRD/IMPL/VERIFY.
```

## Stack layout

| Order | Branch | Base | Pack |
|---|---|---|---|
| 1 | `feat/action-bus` | `main` | `docs/features/action-bus` |
| 2 | `feat/assistant-actions` | `feat/action-bus` | `docs/features/assistant-actions` |
| 3 | `feat/vision-hook` | `feat/assistant-actions` | `docs/features/vision-hook` |
| 4 | `feat/voice-adapter` | `feat/vision-hook` | `docs/features/voice-adapter` |

Merge only the whole stack at the human gate. Never merge an intermediate PR. Every item commits
only after its own gate is green.

## Ledger

See `docs/features/live-operator/LEDGER-live-operator.md` for attempt → why → change → next.

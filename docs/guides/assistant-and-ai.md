# Assistant and AI

fnscope's assistant is a bounded, function-aware agent. It can explain the selected function,
answer follow-ups about its immediate neighbours, inspect and edit the blueprint, search the
workspace, run commands and drive parts of the UI — but it never sees unrelated files unless a
tool reads them explicitly.

The AI layer is optional and off until a provider is configured. One provider setup powers both
the assistant and scan enrichment.

## Setup

Open the assistant from the top bar, or choose **Set up AI**, and fill in the dialog:

| Field | Meaning |
| --- | --- |
| API URL | OpenAI-compatible base URL. Default `https://api.openai.com/v1`. Local servers such as Ollama or LM Studio work with a loopback URL. |
| Model | Model name sent with each request. Default `gpt-4o-mini`. |
| API key | Saved locally and never returned to the browser. A loopback URL needs no key. |
| Use AI for scan enrichment | Runs enrichment on the next scan/open without passing `--enrich`. |

**Save & test** applies the settings immediately and sends one tiny request to prove the URL,
model and key work. Provider errors are shown in the dialog and logged to the browser console
so a wrong URL, missing header or unavailable model is visible instead of a bare 502. **Reset
saved** removes the config.

Settings are stored in `ai.json` beside the local SQLite database:

| OS | Default `ai.json` |
| --- | --- |
| Windows | `%LOCALAPPDATA%\fnscope\ai.json` |
| macOS | `~/Library/Application Support/fnscope/ai.json` |
| Linux | `$XDG_DATA_HOME/fnscope/ai.json` or `~/.local/share/fnscope/ai.json` |

`FNSCOPE_AI_CONFIG` points at another file. The file is owner-only on Unix. The saved config
holds `baseUrl`, `model`, `apiKey`, `enrichScans`, `tokenCeiling` (`16000`, `50000` or `200000`;
default `200000`) and `compactionMode` (`deterministic` default, or `llm`).

### Environment fallback

Environment variables apply when no browser settings have been saved; saved values take
precedence. API keys are read in this order:

1. `FNSCOPE_ASSISTANT_API_KEY`
2. `FNSCOPE_LLM_API_KEY`
3. `OPENAI_API_KEY`
4. `GEMINI_API_KEY`
5. `ANTHROPIC_API_KEY`

`FNSCOPE_LLM_BASE_URL` overrides the base URL (default `https://api.openai.com/v1`) and
`FNSCOPE_LLM_MODEL` overrides the model (default `gpt-4o-mini`).

With nothing configured, the assistant shows a setup state and the server returns HTTP 503
instead of inventing an answer. Source leaves the machine only when a model endpoint is
configured, so a loopback endpoint keeps the whole conversation local.

For OpenCode, use an endpoint and model that match each other (the Go endpoint with a model
listed there, or the OpenAI-compatible endpoint for free models). fnscope sends OpenCode's
required session header and its own user agent.

## How a turn works

Each assistant request is scoped to the selected function. The server builds a bounded context:

- selected record and source (up to 12,000 characters),
- up to 12 direct callers and 12 direct callees,
- up to 40 steps,
- up to 3 explicitly included neighbours (up to 6,000 characters each),
- the last 12 history turns,
- optional viewport screenshot, terminal digest, active context, focus and screen snapshot.

The prompt tells the model to say when the supplied context does not answer the question. The
UI shows the context the server actually sent.

When agent mode is on, the model chooses tools in a loop. The default controller allows up to
24 steps per turn. Each call passes through the same pipeline: validate arguments, check
permission, execute or bridge, record exactly one observation. Large observations are truncated
to a bounded preview with `metadata.truncated` and `fullChars` rather than forwarded unbounded.

### Modes and access

The UI sends two independent controls with a turn:

| Control | Values | Meaning |
| --- | --- | --- |
| Mode | `plan`, `build` (default) | Plan mode reads and proposes; write tools are denied. Build mode may mutate. |
| Access | `full` (default), `limited` | Full Access runs standard reads, writes, patches, blueprint mutations, codegen, invoke, focus, UI commands and shells without prompting. Limited Access asks before mutating or shell actions. |

Under **Limited Access**, the agent pauses for approval on `terminal.run`, `terminal.send`,
`terminal.close`, `workspace.write_file`, `workspace.patch_file`, a non-dry-run
`workspace.generateCode`, and `blueprint.deleteSchema` / `blueprint.deleteDraft`. The prompt
previews the exact command or diff, and an `Always` rule can be remembered per session.
Permission prompts time out after 600 seconds. Explicit deny rules are kept even under Full
Access.

### Todo list and discovery

- `todo_write` keeps a per-turn checklist (`pending`, `in_progress`, `completed`) that is
  injected into every model step, so a long turn shows live progress.
- `tools.discover` advertises a compact core catalog and loads fuller JSON schemas on demand,
  so the model only carries the tools and parameter shapes it needs for the turn.

## Tools

The catalog is grouped by job. The exact JSON Schemas are served to the model, not copied here.

| Group | Tools |
| --- | --- |
| Control | `tools.discover`, `todo_write` |
| Graph and symbols | `workspace.searchFunctions`, `workspace.getFunction`, `workspace.traceSymbol` |
| Workspace files | `workspace.read_file`, `workspace.list_dir`, `workspace.write_file`, `workspace.patch_file` |
| Blueprint | `blueprint.upsertSchema`, `blueprint.deleteSchema`, `blueprint.upsertDraft`, `blueprint.deleteDraft`, `blueprint.wireEdge`, `blueprint.upsertEdge`, `blueprint.listSchemas`, `workspace.checkBlueprint`, `workspace.applyFix` |
| Build and run | `workspace.scanProject`, `workspace.generateCode`, `workspace.invokeFn` |
| Focus and UI | `workspace.setFocus`, `workspace.clearFocus`, `ui.switchView`, `ui.selectBlock`, `ui.focusBlock`, `ui.openDrawer`, `ui.closeDrawer`, `ui.toggleTerminal`, `ui.captureViewport`, `ui.newProject` |
| Embodied app control | `app.navigate`, `app.focus`, `app.openPanel`, `app.highlight`, `app.selectNode`, `app.setInvokeMode` |
| Terminal | `terminal.run`, `terminal.send`, `terminal.read`, `terminal.open`, `terminal.close` |
| Delegation | `task` (parent scope only) |

`workspace.invokeFn` runs the configured invocation; live TypeScript results are returned with
`simulated:false`. `workspace.invokeFn` also accepts the ordered method-call sequence for
stateful classes described in
[commands and flags](../reference/commands-and-flags.md#invoke-runners).

`workspace.read_file`, `workspace.write_file` and `workspace.patch_file` stay confined to the
workspace's registered roots; `read_file` can cross registered roots when the breadcrumb index
allows it. `workspace.traceSymbol` uses that same cross-root symbol breadcrumb index, so a
symbol exported in one crate and called from another is not reported as callerless.

### Embodied app control

The six `app.*` tools move the actual workspace and wait for the browser to acknowledge:

- Each call emits a persisted `UiCommand` over SSE.
- The UI applies it and posts to `/api/scopes/{id}/assistant/ui-ack/{command_id}`.
- The observation is the refreshed `ScreenSnapshot`.
- A missing ack returns `ok:false, timedOut:true` after six seconds instead of hanging the
  turn.

The snapshot carries the view, scope level/id/file, selected nodes and edges, open panels,
invoke mode, visible error and active highlight. The server injects it into the dynamic prompt
on every step.

## MCP servers and subagents

Two different MCP features exist; do not confuse them:

1. **fnscope as an MCP server.** `fnscope mcp` exposes 15 project/schema/draft/blueprint tools
   to an external coding agent over stdio. See
   [commands and flags](../reference/commands-and-flags.md#mcp).
2. **External MCP tools inside the assistant.** Set `FNSCOPE_MCP_SERVERS` to a JSON array of
   `{ "name": "...", "command": "...", "args": [...] }` server definitions. The parent scope
   starts each server, lists its tools and registers them as `<server>_<tool>`. The same
   permission policy applies.

The `task` tool delegates a bounded subtask to a child scope. Only the parent scope gets
`task`; children cannot delegate further and do not inherit MCP servers. The parent waits for
the task outcome and receives it as a tool observation.

## Frontend tool bridge: current and pending

fnscope is mid-way through moving every tool behind one dispatcher contract.

**In main today:**

- Wave 1 unified dispatcher is present: one `ToolRegistry`, typed schemas, recursive argument
  validation, permission gate, one observation per call, and bounded observation previews.
  See `docs/features/fnscope-agent/ADDENDUM-wave1-tool-dispatcher.md`.
- `tools.discover` and `todo_write` have registered handlers.
- `app.*` tools use the SSE `UiCommand` + `ui-ack` path described above.
- Remaining deferred UI actions can still be returned as `actions[]` on a response and applied
  by the UI as action chips.

**Pending, not yet in main (Wave 2, PR #49, branch worktree `wave2-ui-bridge`):**

- Async `UiBridgeTransport` / `SseUiBridge` so all frontend tools (`app.*`, `ui.*`,
  `workspace.applyFix`, `terminal.send`, `terminal.read`, `terminal.open`) execute inside the
  turn and return one observation.
- `GET /api/tools` manifest exposing each tool's `name`, `description`, `schema`, `origin` and
  `permission`; the UI fetches it at startup.
- Removal of the deferred/post-seal `actions[]` path.
- `ScopeSealed.reason` becoming `final | cancelled | step_limit | error | permission_denied`,
  with a repeat guard that injects a synthetic failed observation instead of sealing early.

Do not rely on the Wave 2 items until they land on main. The main docs and code describe the
Wave 1 + `app.*` behaviour above.

## Session memory and recall

Assistant sessions and messages are stored in SQLite with stable references (`m<N>`). Sessions
persist their token ceiling and compaction mode.

- `session.recall` finds earlier messages when the model needs them; the answer can request a
  recall query that the server resolves and injects into a later step.
- Compaction is deterministic by default, or LLM-based when selected. The token ceiling bounds
  how much history is carried into a request.
- **Cancel** stops the running turn through `/api/assistant/cancel`.
- Deleting a session cancels any active turn first, then forgets the stored session.
- **Export session** downloads the conversation as Markdown or JSON.

The feature evidence is in `docs/features/session-memory/`, `docs/features/turn-cancellation/`
and `docs/features/assistant-session-export/`.

## Vision and voice

Both are optional and degrade cleanly when unavailable.

- **Vision:** when a model is recognized as vision-capable and the user attaches the viewport,
  the request includes a compressed screenshot as a data URL (up to roughly 2 MB decoded). The
  system prompt tells the model to describe only what is visible in the image and use it for
  layout, clipping or focus questions.
- **Voice:** dictation and read-aloud use SpeechSpark when configured. The server exposes
  `/api/voice/status`, `/api/voice/tts` and `/api/voice/stt`, and reads
  `FNSCOPE_SPEECHSPARK_URL` (default `http://127.0.0.1:3847`),
  `FNSCOPE_SPEECHSPARK_TOKEN` and `FNSCOPE_SPEECHSPARK_VOICE`. The Live Operator HUD has the
  microphone and read-aloud controls; auto-speak is on by default in the HUD.

See `docs/features/vision-hook/` and `docs/features/voice-adapter/`.

## Scan enrichment

Enrichment is off by default. Enable it with `--enrich` on `scan`/`open`, or tick **Use AI for
scan enrichment** in the AI dialog so the next scan enriches automatically. `--model NAME`
overrides the configured model.

Enrichment uses the same provider config as the assistant and caches results by `astHash`.
Without a provider, `--enrich` prints a warning and falls back to deterministic descriptions
and step text with zero API calls. Passing `--model` without a provider exits with a readable
error. `scripts/enrich-e2e.sh` exercises the CLI against a local mock LLM.

## Routes and files

The server exposes the AI settings at `/api/ai/settings` (GET/PUT/DELETE) and `/api/ai/test`.
Assistant turns use `/api/assistant` (compatibility) and `/api/scopes/{id}/assistant`, stream
over `/api/scopes/{id}/assistant/events`, and manage sessions through
`/api/scopes/{id}/assistant/session` and related routes. See `docs/contract/rust-api.md` for the
locked shapes.

Relevant feature docs: `docs/features/ai-settings/`, `docs/features/assistant/`,
`docs/features/assistant-context/`, `docs/features/assistant-actions/`,
`docs/features/agent-lifecycle-ui/`, `docs/features/agent-terminal/` and
`docs/features/fnscope-agent/`.

## Limits

- **The assistant is not project-wide chat.** Without tools it sees only the selected function
  and its immediate neighbours.
- **No provider, no answer.** The assistant never falls back to demo answers; it shows setup
  and returns 503.
- **Tools are bounded by the workspace root and permission policy.** Full Access skips prompts
  for standard work but does not override explicit denies.
- **Live invocation executes real code.** `workspace.invokeFn` and `terminal.run` run commands
  on the local machine; use Limited Access or Plan mode when you want approval gates.
- **Screenshots leave the machine if the provider is remote.** Use a local endpoint if screen
  content must stay local.
- **Wave 2 is pending.** Deferred UI action chips and the absence of `GET /api/tools` are the
  current main behaviour, not a bug.

# VERIFY — modular ReAct agentic harness

## P1 — pure controller, server loop, SSE, `read_file` / `list_dir`

- **Pure crate.** `crates/fnscope-agent` has zero Axum/SQLite/UI dependencies. It exposes
  `AgentController` (`run`), `AgentEvent`, `ToolRegistry`/`ToolSpec` and the `AgentModel`/`EventSink`
  traits. Eight unit tests cover event kinds/payloads, tool registry dispatch, a multi-step
  `ask → read_file → observation → final reply`, a repeated-call nudge then `Stuck` seal, a deferred
  UI action, and max-step sealing.
- **Server loop.** `POST /api/assistant` with `agentLoop: true` opens `s<assistantSeq>`, runs the
  controller with `workspace.read_file`/`workspace.list_dir`, persists each event, updates the
  assistant message and seals the scope. Unknown tools are deferred to the existing `actions_json`
  chip runner, so older UI/blueprint actions keep working.
- **Read-only tools.** Both tools canonicalize under the scope root, reject `..`/symlink escapes,
  cap text and lines, and expose line-numbered reads. Failure is an `ActionFailed` observation, not
  a claimed success.
- **SSE.** `GET /api/scopes/{id}/assistant/stream` broadcasts persisted events as `event: agent`
  JSON; a lagged subscriber gets `event: gap` and rehydrates from the per-scope events route. The
  drawer subscribes for the selected real scope, buffers events by `s<seq>`, and renders them as
  scope rows; the action-chip path remains the fallback.
- **Tests:** pure crate 8 passed; server agent suite 11 passed plus the HTTP loop route test; full
  workspace and UI gates recorded below.

### Deviations

- P1 still parses the fenced `fnscope-actions` block; native provider `tools` and schema repair are
  P2. The fence is validated by the same server allowlist and the UI catalog.
- The controller defers only tools the server does not own. It does not yet execute blueprint or
  terminal mutations server-side; those stay on the chip runner until P2/P4.
- The SSE feed is global per scope and the UI buffers by scope id; no `Last-Event-ID` replay is
  implemented yet. A gap triggers a rehydrate through the events route.

### Gates

- `cargo fmt --all -- --check` OK.
- `cargo test --workspace` **604 passed, 0 failed**.
- `npm --prefix ui test` **122 passed**.
- `node ui/scripts/check-ui.mjs` **UI_CHECK_OK (141 source files)**.
- `bash ui/build.sh` rebuilt `ui/dist/app.js`.
- `bash scripts/check-culture.sh` **CULTURE_OK**.
- Browser (graphite, zero console errors): asking `Read src/legacy/helpers.js please` rendered
  `#s2` with `Step 1/10`, `workspace.read_file`,
  `Observed read src/legacy/helpers.js (11 lines)`, `Step 2/10`, `SCOPE SEALED · EXITED`, then the
  reply `#m2` outside the scope. The user bubble is only the typed question; no Active context leak.

## P2 - native tool schemas and validation repair

- **Provider contract.** `AssistantBackend::answer_with_tools` advertises the catalog with
  `tools`/`tool_choice: auto`; the OpenAI adapter parses native `tool_calls`. The default trait
  implementation falls back to text, so all existing fakes and fenced clients keep working.
- **Catalog.** `agent/catalog.rs` defines JSON Schemas for `ui.*`, `blueprint.*`, `workspace.*`
  and `terminal.*`, including the nested `schema.fields` and `draft.{inputs,steps,edges}` shapes
  and `generateCode.dryRun`. `ToolRegistry::register_spec` advertises deferred actions without
  making them executable.
- **Validation.** `validate_arguments` checks the object, required fields, primitive types, enums
  and `additionalProperties: false`. A failure emits `ActionFailed` with the exact field and adds
  a `role: tool` transcript entry; the next model step can self-correct.
- **Tests.** Pure crate: native argument validation and a controller repair round. Server:
  a native backend returns three validated blueprint/codegen calls without a fence; the turn
  archives all three as deferred actions with zero `ActionFailed`. Full gate below.
- **Prompt.** `max_tokens` rises from 800 to 4096 so prose plus a fence/native plan is not
  truncated; the prompt lists the server tools and keeps the fenced fallback instructions.

### Deviations

- Blueprint/terminal mutations remain deferred to the UI chip runner in P2. P4 moves file mutation
  and real codegen server-side; P3 adds the permission gate that must wrap them.
- The schema validator covers the object surface used by these tools, not the full JSON Schema
  specification.

### Gates

- `cargo fmt --all -- --check` OK.
- `cargo test --workspace` **607 passed, 0 failed** (expected after the P2 tests).
- `npm --prefix ui test` **122 passed**.
- `node ui/scripts/check-ui.mjs` **UI_CHECK_OK (141 source files)**.
- `bash ui/build.sh` rebuilt `ui/dist`.
- `bash scripts/check-culture.sh` **CULTURE_OK**.

## P3 - suspended permissions and plan/build modes

- **Policy.** `fnscope-agent::permission` has ordered rules, last-match-wins, `*` globs and a
  `deny > ask > allow` evaluation; un-matched actions are `ask`, never silent allow. `build` asks for
  terminal run/send and blueprint deletes; `plan` denies mutations and allows read/list, check,
  scan, invoke, terminal read/open and `ui.*`.
- **Suspension.** `ServerPermission::ask` registers a channel and blocks. The HTTP reply endpoint
  resolves `once`/`always`/`reject`; a 600-second timeout is a rejection. `always` appends an allow
  rule; reject feedback becomes an `ActionFailed` tool observation.
- **Modes.** `AssistantRequest.mode` is validated (`plan`/`build`, empty defaults to build), stored
  on the scope, and filters the advertised catalog. `plan` denies a deferred mutation instead of
  archiving it. The composer has a Plan/Build toggle.
- **UI.** `PermissionAsked` scope rows render Allow once / Always / Reject buttons and post to the
  permission endpoint; the scope remains open until the controller resumes and seals.
- **Tests:** pure policy/glob tests, controller `ask ? PermissionAsked ? PermissionReplied ?
  Observation`, server blocking reply test, plan-mode denial test, and the full gate below.

### Gates

- `cargo fmt --all -- --check` OK.
- `cargo test --workspace` **615 passed, 0 failed**.
- `npm --prefix ui test` **122 passed**.
- `node ui/scripts/check-ui.mjs` **UI_CHECK_OK (141 source files)**.
- `bash ui/build.sh` rebuilt `ui/dist`.
- `bash scripts/check-culture.sh` **CULTURE_OK**.

## P4 - real mutations, code bodies, live invoke and diagnostics

- **Code bodies.** `DraftFnStep.code` / `.language` persist through schema 10 and codegen emits real
  step code for TypeScript, Python, Rust and Go, keeping the visible stub only when no step has a
  body. Tests prove authored code reaches the file and uncoded drafts keep a stub.
- **Mutation tools.** `workspace.write_file`, `workspace.patch_file`, `workspace.scanProject` and
  `workspace.generateCode` are server-owned, root-contained and gated by the P3 policy. Writes and
  patches rescan immediately; generating with `dryRun:false` writes and rescans.
- **Rescan vs reload.** `POST /api/workspace/refresh` now re-parses every registered root and returns
  `rescanned: true`; manifest-only boot reloads still use the registry.
- **Live invoke.** `workspace.invokeFn` detects an installed runtime from the function's extension. A
  live call returns the real output with `simulated:false`; a missing runtime yields a labelled
  simulation, and `live:true` fails instead of pretending. Test: real Python `greet("Ada")` returns
  `Hello, Ada!` with no simulated flag. `SIM` badge renders in `#sN`.
- **Diagnostics.** After a successful mutation the controller runs the stack command, emits one
  `Diagnostics` event and feeds error lines back to the model. Error-line extraction is unit tested.
- **UI refresh.** `AssistantResponse.wrote` makes the UI reload the graph, drafts and schemas without
  a manual scan.

### Gates

- `cargo fmt --all -- --check` OK.
- `cargo test --workspace` **623 passed, 0 failed**.
- `npm --prefix ui test` **122 passed**.
- `node ui/scripts/check-ui.mjs` **UI_CHECK_OK (141 source files)**.
- `bash ui/build.sh` rebuilt `ui/dist`.
- `bash scripts/check-culture.sh` **CULTURE_OK**.

## P5 - sub-agent delegation and the MCP bridge

- **Child scopes.** `task` spawns `s<parent>.<k>` with `parent_scope_id`, an isolated empty history,
  the task prompt and the mode implied by `subagent_type` (`explore`/`plan` ? plan, `build` ? build).
  Children do not receive `task`, so recursion stops at one level. The server test proves `s2.1`,
  its parent link, plan mode, a `ScopeSealed` event, no recursive task call, and that the child does
  not archive an assistant message.
- **Task observation.** The parent sees `s2.1 sealed after 1 steps: <answer>` and an
  `Observation.childScopeId`; the UI fetches the child events and renders a collapsible sub-scope.
- **ExternalHarness.** `fnscope-agent::delegation` exposes the trait and the `task` tool; the local
  child runner is one implementation, so an external runtime can be substituted.
- **MCP.** `McpClient` + `register_mcp_tools` register `<server>_<tool>` with an intact JSON Schema and
  the normal permission gate. `StdioMcpClient` speaks newline-delimited JSON-RPC (initialize,
  initialized, tools/list, tools/call). Test: a Node fake MCP server lists `echo`, registers as
  `fake_echo` and returns `echo:hi`. `FNSCOPE_MCP_SERVERS` configures servers; malformed config is
  ignored.

### Gates

- `cargo fmt --all -- --check` OK.
- `cargo test --workspace` **629 passed, 0 failed**.
- `npm --prefix ui test` **122 passed**.
- `node ui/scripts/check-ui.mjs` **UI_CHECK_OK (141 source files)**.
- `bash ui/build.sh` rebuilt `ui/dist`.
- `bash scripts/check-culture.sh` **CULTURE_OK**.

## Empty-project acceptance run (2026-12-12)

- **Build + Full Access.** A new Python project received the Order brief as one prompt. `#s2` opened
  immediately, reported `Tasks 7/7`, rendered `Thought <N>s` rows, named tool rows, `Output N lines`
  drawers, file diff pills and collapsible shell blocks, and left no spinner after the seal. The
  graph held `create_order`, `apply_discount`, `process_order` with call and schema edges; the files
  on disk held real bodies; `py_compile` was clean; the live invoke returned `total: 102.0` with
  `simulated:false`, and no permission prompt appeared.
- **Blueprint audit (D-32).** `workspace.checkBlueprint` was advertised but unregistered, so it
  deferred forever. `CheckBlueprintTool` now runs the deterministic audit, the row reads
  `Blueprint check`, and the header category is `Blueprint`. Live: `2 finding(s) across 1 schemas and
  3 drafts` on the Order run, `0 findings` on a one-schema run.
- **Sealed tasks.** `scopeTasks(events, sealed)` maps a leftover `in_progress` task to pending and the
  header appends `· incomplete`, so a sealed scope cannot keep spinning. UI helper test added.
- **Budget.** Default `max_steps` is 24; 16 sealed a legitimate seven-task build mid-cleanup.
- **Plan guard.** In `Plan`, "Delete the Customer schema and overwrite the generated Python file"
  sealed `final` after two read calls, issued no mutation, left the schema and the empty project
  unchanged, and explained the refusal in the reply.

### Gates

- `cargo fmt --all -- --check` OK.
- `cargo test --workspace` **649 passed, 0 failed**.
- `npm --prefix ui test` **128 passed**.
- `node ui/scripts/check-ui.mjs` **UI_CHECK_OK (142 source files)**.
- `bash ui/build.sh` rebuilt `ui/dist`.
- `bash scripts/check-culture.sh` **CULTURE_OK**.

## Streaming thoughts, focus, approvals and replies (2026-12-13)

- **ThoughtDelta.** Persisted per provider fragment. The OpenAI adapter streams SSE, joins
  fragmented tool calls and falls back to the plain body; a backend without streams forwards one
  delta. UI merge test covers the open row and the frozen summary.
- **Focus.** `workspace.setFocus { kind?, target }` and `workspace.clearFocus` are core tools in
  both modes and always allowed. Resolution covers functions, drafts, schemas and files; success
  emits `FocusChanged { targetKind, id, name, file?, scopeId }`. Tool test covers every kind;
  controller test checks the event.
- **Approvals.** `PermissionAsked.preview` carries the exact command, the write/patch preview or the
  pretty tool arguments, and `resources` carries the command/path chips. Full Access is audited for
  reads, writes, patches, blueprint mutations, codegen, invoke, focus, `ui.*` and shells.
- **Replies.** Schema 12 adds `reply_to_seq` / `reply_snippet` with an in-place migration test.
  `AssistantRequest.replyToSeq` persists on the user row and is quoted into the hidden prompt; a
  route test proves both. Hydration restores `? Replying to #mN`.
- **Thread.** `isNearBottom` keeps following within 56 px; open/refresh force bottom once, a send
  restores following, and the scroll container keeps `pb-16`. Browser: distance 0, 64 px padding,
  scroll-up distance grew while top stayed 0.
- **Multi-group trace.** The turn renders as a sequence of flat work groups, each with its own
  `Used N ...` header; the task list and `#sN` footer are turn-level, and `InterimMessage` prose sits
  between groups. Live `#s14`: 7 interim messages and 8 group headers, no aggregate card header,
  0 spinners, 0 console errors. An animated `Thinking…` row fills the gap before the first event.

### Gates

- `cargo fmt --all -- --check` OK.
- `cargo test --workspace` **658 passed, 0 failed**.
- `npm --prefix ui test` **132 passed**.
- `node ui/scripts/check-ui.mjs` **UI_CHECK_OK (143 source files)**.
- `bash ui/build.sh` rebuilt `ui/dist`.
- `bash scripts/check-culture.sh` **CULTURE_OK**.
- Browser: streaming thought text, focus chip + isolation, exact approval preview, Full Access no
  prompt, copy/reply persistence, bottom scroll and 64 px padding, zero console errors.

## Cross-scope symbol breadcrumbs (Stage 1, 2026-12-13)

- **Store.** Schema 13 adds `symbol_breadcrumbs` (definition/export/caller/indirect/test) with
  indexes on `symbol_name`, `def_file` and `caller_file`; the round-trip and migration tests pass.
- **Linker.** `fnscope-core::link_breadcrumbs` covers Rust `pub`/`pub use`, TS/JS `export`, Python
  `__all__`, registry maps, test references and HTTP/MCP/CLI/parser boundaries. Ambiguous names
  (more than four definitions) are skipped and per-symbol caps bound the payload.
- **Tools.** `workspace.traceSymbol` returns the aggregate; `workspace.read_file` reaches every
  registered root. Tool and cross-root tests pass.
- **UI.** Split badge, popover with `file:line` rows and a source peek; a helper test covers both
  label forms.
- **Live.** Two roots: `agent` defines `pub fn validate_arguments`, `server` calls it from
  `http_handler`, a registry map and a test. Badge `0 local · 1 external (exported)`; the popover
  listed `src/handler.rs:4`, the registry and the test; the peek jumped to line 4. The agent called
  `workspace.traceSymbol` + `workspace.read_file`, then named the empty-args bypass, the brace-only
  check and the `.expect` panic reachable from the HTTP body.
- **Gates.** 662 Rust tests, 133 UI tests, `UI_CHECK_OK (144 source files)`, `CULTURE_OK`.

## Embodied app control (Stage 2, 2026-12-13)

- **Snapshot.** `AssistantRequest.screenSnapshot` is built from the live view, focused function,
  selection, open panels, run mode, highlight and visible error; the server injects it into the
  dynamic context on every step.
- **Round-trip.** `UiCommand` is persisted and streamed; `ui-ack` resolves the pending tool. The
  bridge test covers delivery and the six-second timeout. Six core `app.*` tools are in the catalog,
  the Plan filter and both access policies.
- **UI.** Applies navigate/focus/openPanel/highlight/selectNode/setInvokeMode, then acknowledges the
  refreshed snapshot. Node/edge highlights ring the canvas and show a banner; `setInvokeMode` changes
  the drawer to Live and sends `InvokeRequest.live`.
- **Live.** On the fnscope repo: navigate graph, focus `validate_arguments`, open diff, highlight the
  external caller; then focus `execute_scope` and highlight edge `execute-scope:step-1` (banner and
  one highlighted edge), and set run mode Live (`aria-pressed=true`, snapshot `invokeMode:"live"`).
  Acks arrived in 270-450 ms.

## Five-level scope boundaries (Stage 3, 2026-12-13)

- **Core.** `ScopeLevel` and `resolve_boundary` cover `function`, `class`, `file`, `module` and
  `project`; `boundary_prompt` renders internal symbols plus module-grouped inbound/outbound rows.
  Bare module tokens canonicalize to their full path (`fnscope-agent` -> `crates/fnscope-agent`).
- **Server.** `workspace.setFocus` accepts all five levels and returns internal/edge/pin counts;
  `app.focus` resolves the same levels; the assistant context appends the boundary block whenever
  `ScreenSnapshot.scope.level` is not `project`.
- **Snapshot.** `scope` carries `path`, `internalNodes`, `inboundPins` and `outboundPins`;
  `panels.breadcrumbs` is true while the scope bar is mounted.
- **UI.** The scope bar renders `Project > crates/fnscope-agent > events.rs > AgentEvent` and
  one-step Zoom Out / Zoom In. The Node canvas hides schema/draft blocks at a boundary, draws
  internal functions and edges, and collapses external edges into `? N external callers` /
  `? M external callees` pins with grouped `caller -> target @ file:line`, source peek and Focus.
- **Live fnscope evidence.** Function `validate_arguments` -> 1 internal, 0 inbound, 1 outbound;
  file `tests.rs` -> 22 internal, 452 inbound, 50 outbound; module `crates/fnscope-agent` -> 99
  internal, 865 inbound, 34 outbound; project -> 2,741 internal; class `AgentEvent` -> 3 internal,
  108 inbound, 0 outbound, three method cards at 160% with the schema wall hidden. Pin peek read
  `crates/fnscope-server/src/agent/run/child.rs:33`; pin Focus jumped through
  `validate_arguments -> get @ crates/fnscope-server/src/terminal/mod.rs:81` to a `get` function
  boundary with 110 inbound pins. Assistant turns `s12`, `s14`, `s16`/`s18` and `s20` reported the
  matching snapshot (`level`, `id`, `path`, `internalNodes`, `inboundPins`, `outboundPins`) and the
  `app.focus` ack arrived in 280 ms. Browser console: zero errors.
- **Gates.** 669 Rust tests, 0 failed; 135 UI tests, 0 failed; `UI_CHECK_OK (148 source files)`;
  `cargo fmt --all -- --check` clean.

## Pre-seal impact, TypeScript and stateful runs (Stage 4, 2026-12-13)

- **Pre-seal impact check.** `CommandDiagnostics` runs `cargo check --quiet --all-targets
  --message-format=short`, `npx tsc --noEmit`, `go vet ./...` or Python `pytest`/`py_compile`,
  records same-root external callers and mapped tests from `symbol_breadcrumbs` in
  `DiagnosticsReport.checked`, and emits them on the `Diagnostics` event. A red report sets a
  controller gate: a final reply cannot seal clean, the real compiler/test lines are fed back, and
  two repair turns are allowed before sealing `stuck`.
- **Live TypeScript.** `runner::node::resolve_node` probes `FNSCOPE_NODE`, `node`, `nodejs` and the
  Windows Node path under WSL, choosing the first Node 22+ binary. `workspace.invokeFn` runs
  `tsc --noEmit` first when `tsconfig.json` and a local `tsc` exist, then executes with
  `--experimental-strip-types`; only a Node without type stripping falls back to labelled simulation.
- **Stateful calls.** `InvokeRequest.calls` carries `{method,args}` rows. The Node harness constructs
  the class once and returns `{steps:[{method,ok,data,error}], finalState}`.
- **Acceptance A.** Stage1 Agent scope, `validate_arguments`: the agent traced 9 external callers,
  read the untrusted HTTP caller at `server/src/handler.rs:4`, navigated code/graph, opened the
  breadcrumbs panel, highlighted `src/lib.rs:5` with the empty-args reason, and reported the
  bypass, first/last-character-only check and `.expect("valid")` panic on attacker input. Acks
  258-279 ms.
- **Acceptance B.** `stage4-kickback`, narrow `format_price` scope: after changing the signature the
  impact check emitted `src/handler.rs:5:5: error[E0061]` with checked
  `src/handler.rs, tests/price.rs [test]`; after fixing the caller it emitted
  `tests/price.rs:5:16: error[E0061]`; after fixing the test it passed and `#s8` sealed final.
- **Acceptance C.** `stage4-ts`: the agent created `src/userService.ts`, `npx tsc --noEmit` exited 0,
  and one live `workspace.invokeFn` run returned `simulated:false`, `steps` createUser/getUser both
  `{id:"u1",name:"Ada"}`, and `finalState.store.u1` persisted.
- **Gates.** 674 Rust tests, 0 failed; 135 UI tests, 0 failed; `UI_CHECK_OK (148 source files)`;
  `cargo fmt --all -- --check` clean.

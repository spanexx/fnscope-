# IMPL — fnscope modular ReAct agentic harness

## Phase P0 — event/scope schema and projection

Files: `crates/fnscope-store/src/lib.rs`, `crates/fnscope-server/src/agent/store.rs`,
`crates/fnscope-server/src/lib.rs`, `docs/contract/rust-api.md`, `ui/src/assistant/agentEvents.ts`,
`ui/src/assistant/AssistantProvider.tsx`, `ui/src/assistant/AssistantPanel.tsx`.

- Schema 9 tables and CRUD with monotonic per-scope seq.
- Events route with historical `actions_json` projection.
- UI projection module with fallback; pure tests in `ui/scripts/test-lib.mjs`.

Gate: fmt, workspace tests, UI tests, UI check, UI build, culture.

## Phase P1 — engine and server loop

Files: `crates/fnscope-agent/**`, `crates/fnscope-server/src/agent/**` (mod, store, stream,
context, tools/filesystem), `crates/fnscope-server/src/lib.rs`, `ui/src/assistant/**`.

- Pure `AgentController`, `AgentEvent`, `ToolRegistry`, `ToolSpec`.
- `read_file` / `list_dir` workspace-root contained.
- SSE route and provider subscription; live scope rows.

Gate: multi-step mock-LLM test (`ask → read_file → observation → reply`) and `Stuck` seal;
full gate.

## Phase P2 — native tool schemas

- Tool schemas for `blueprint.*`, `workspace.*`, `terminal.*`, `ui.*`.
- Native `tools` / tool-call messages in the provider adapter.
- Validation repair observation, two retries; fenced fallback through the same validator.

Gate: natural-language schema + draft + generate without pasted JSON; repair test; full gate.

## Phase P3 — permission gate and modes

- Rule evaluator, saved always rules, pending oneshot map, reply endpoint.
- `plan`/`build` mode on request and composer; `plan` write denial.

Gate: once/always/reject/resume, plan denial; full gate.

## Phase P4 — mutation, rescan, invoke, diagnostics

- `DraftFnStep.code`/`language`, codegen emission.
- `write_file`/`patch_file`; `workspace.reload` vs `workspace.rescan`; auto-rescan after writes.
- Runtime detection; explicit simulated observation; diagnostics event and bounded fix loop.

Gate: greet end-to-end with real logic, rescan, typecheck, live invoke; full gate.

## Phase P5 — delegation and MCP

- `task` tool, child scope/session, nested UI, `TaskObservation`.
- `ExternalHarness` trait and MCP stdio/HTTP adapter with `<server>_<tool>` names.

Gate: parent→child delegation, isolated context, MCP schema + permission; full gate.

## Stack

Six branches, each based on the previous: `feat/agent-p0` … `feat/agent-p5`. PRs are opened
bottom-to-top; the stack is registered with `gh stack`; merge is a human gate.

## Delivery note — Wave 1 unified tool contract (2026-12-14)

`crates/fnscope-agent/src/tool.rs` now owns the one `ToolSpec`/`ToolHandler`/
`ToolRegistry`/`ToolDispatcher` contract; nested schema validation is recursive;
the blueprint and todo schemas are schemars-generated; and every backend-executable
call goes through one dispatch lifecycle returning a structured `ToolObservation`.
`tools.discover` and `todo_write` are handlers over the same registry. `ui.*`
bridging, frontend chips and D-34 remain out of scope. Details and evidence:
`ADDENDUM-wave1-tool-dispatcher.md`; drift D-36.

## Delivery note — Wave 2 unified tool bridge (2026-12-14)

`UiBridgeTransport` now executes every frontend tool (`app.*`, `ui.*`,
`workspace.applyFix`, `terminal.send/read/open`) inside the turn through the
same dispatcher: SSR command → browser apply → `ui-ack` snapshot → one
observation, with a clean 6 s `bridge_timeout`. The deferred `actions[]`
queue and post-seal chip runner are removed; archived chips remain display-only.
`GET /api/tools` is the one manifest for frontend chip validation. `todo_write`
no longer blocks or rewrites a final reply, `ScopeSealed` reasons are
`final | cancelled | step_limit | error | permission_denied`, and the repeat
guard injects a synthetic failed observation instead of sealing. Details and
evidence: `ADDENDUM-wave1-tool-dispatcher.md`; drift D-37.

## Delivery note — Wave 3 unified blueprint architecture (2026-12-14)

Contract §41. `ScreenSnapshot` is a typed, closed server contract (`ScreenView`,
`ScreenTheme`, `ScreenPanelMode`, `ScreenTerminalTab`, `ScreenInvokeMode`,
`ScreenScopeLevel`, `deny_unknown_fields`), matching the v2 UI builder with explicit
`selection.edgeIds`/`draftSelectedIds`/`schemaSelectedIds`, `theme`, `terminal` and
panel open/mode data. `blueprint.listDrafts`, `blueprint.getDraft` and
`blueprint.getSchema` join the core catalog and allowlist; schema relations persist
`sourceField` (alias `field`); `workspace.invokeFn` is a typed schema (`args`,
`receiverArgs`, `calls`). D-34 is resolved with `FnSchemaEdge.target_kind`/`target_id`
(store schema 14, legacy aliases accepted and emitted), peer-draft target validation in
store and HTTP routes, peer-aware `blueprint.check`, and draft→draft wires in the Node,
Story and 1-Hop UI. `ui.captureViewport` returns typed image acks that become
`ToolContent::Image` observations and are delivered to the next model step as user
multimodal parts (never `role: "tool"`); terminal verbs return real tail/digest data.
Codegen honors path-like `draft.module` paths and consolidates drafts sharing one module
into a single file. Evidence: `docs/contract/rust-api.md` §41; drift D-34;
`cargo test --workspace` (717 passed), UI 172 tests, `UI_CHECK_OK`, `CULTURE_OK`.

## Delivery note — Wave 4 unified tool architecture sign-off (2026-12-14)

Contract §42. `ui_bridge.rs` now ships `MockBridge` (scripted `MockResponse` snapshots, image/data
payloads, simulated `bridge_timeout` / `bridge_error`, call history) and `TauriIpcBridge`
(`TauriIpcRuntime` event adapter, `fnscope-ui-command` / `fnscope-ui-ack`, timeout and transport
failure paths) beside `SseUiBridge`. `run_turn_with_ui` and `WorkspaceServer::set_ui_bridge` make
the transport a runtime composition choice for parent and child scopes; the Tauri desktop shell
installs `TauriIpcBridge` in setup and `UiBridgeClient` answers native events in the webview while
browser tabs keep the HTTP ack path. Headless contract tests drive a multi-step turn mixing
discovery, `blueprint.upsertSchema`/`upsertDraft`/`wireEdge`, `ui.switchView`/`selectBlock`/
`captureViewport` and `terminal.send`/`read` through `MockBridge`, asserting one observation per
call, image delivery on the next model step and a clean `final` seal.

The server-side fenced `fnscope-actions` parser, `AssistantActionEnvelope`, `ACTION_ALLOWLIST`,
`AssistantResponse.actions` and `session.recall` fence loop are deleted; `FenceModel` treats plain
prose as final and only native `BackendReply::ToolCalls` reach `ToolDispatcher`. The UI action
catalog, hand-written validators and `ActionBus` are deleted; historical `actions_json` chips are
read-only normalized records, and `fetchToolManifest` still reads the one `GET /api/tools` manifest.
The seven locked invariants and D-38/D-39 closure are recorded in contract §42 and `docs/drift.md`.
Gates: `cargo test --workspace`, `cargo fmt --all -- --check`, `npm --prefix ui test`,
`UI_CHECK_OK`, `CULTURE_OK`, `SURFACES_OK`.

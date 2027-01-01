# Changelog

All notable changes to fnscope are recorded here. The project follows semantic
versioning and keeps one committed release note per tag in `docs/releases/`.

## v0.40.0 — native workspace, detached-window routing, and assistant reliability

### Added

- Native filesystem-first projects with folder-first creation, optional blueprint
  metadata, disk-canonical goal/skill files, and real workspace files before a
  blueprint exists. Native desktop menus, dialogs, OS open-path handling, saved
  window state, and a merged title bar.
- Assistant durable turn journal and restart recovery, layered prompts, persistent
  waits and structured questions, session-scoped Code Mode REPL with durable
  subagents, conversation compaction (`/compact`), composer draft persistence,
  provider retry status/backoff, sticky step-group summaries, anchored answered
  questions, OpenCode runtime model catalog, runtime switch sync, inline stop
  reasons/provider failures, and approval/continuation cards.
- Autonomous step-limit watcher continuing on request, coordinated watcher
  auto-continue claims, detachable implementation strategy manifests with bundled
  skills, Source Control drawer redesign with history and pending approvals, and
  goal approval inspector.
- Detached-window shared status bar with Main and other-window route tabs,
  `Mod+Alt+0..4` focus shortcuts, main-status route tabs, Live Operator HUD in
  Assistant/Terminal/Inspector/API workspace, and API workspace assistant parity.

### Fixed

- Detached Assistant no longer docks when clicking routes or links: empty/relative
  and auxiliary link clicks are blocked from navigating the webview, live native
  windows are never docked because focus or window-list lookup failed, and
  pop-out/assistant routes treat existing native windows as reachable.
- Lifecycle and reliability fixes for detached windows, panel recovery, resizable
  inspector/assistant sidebars, detached file-editor SSE starvation, API workspace
  operator/assistant exposure, project-isolated sessions, stale subagent parking,
  idle OpenCode sidecar shutdown, optimistic turn ordering, deduplicated detached
  prompt hydration, and misleading explorer folder counts.
- Header/explorer polish: target-eye brand mark, restored desktop header menus,
  status-bar workspace control, hidden zero folder counts, and empty-project file
  and folder creation.

## v0.30.3 — fix blank detached panel windows

### Fixed

- Detached panel windows (Assistant, Terminal, Inspector, API workspace) load their content
  again: native panel creation uses Tauri's async-safe `plugin:webview|create_webview_window`
  path instead of the custom `create_panel_window` Rust IPC command that produced blank white
  windows in v0.30.2; native decorations remain on for OS window controls and the unified
  single-header chrome fixes remain.

## v0.30.2 — restore function signature layer and flat inline input

### Fixed

- Recursive module tree now expands function-bearing files and the selected function's ancestor
  folders on first scope load, so folder → file → function signatures are visible immediately;
  persisted collapse/scroll state still applies on later visits and returns.
- Function rows inside the module tree show the full fnscope signature (`name(params): return`)
  with line/step subtitle instead of only `name()`.
- Inline create/rename input has a plain line border with no accent glow or focus ring.

## v0.30.1 — IDE explorer tree and single panel chrome

### Changed

- Module tree is a recursive parent-child file tree like a normal IDE: `frontend` is one expandable
  root with nested `e2e`, `public`, `src` subfolders and files indented beneath; folders sort
  before files, empty directories are included, and `(root)`/flat `frontend/...` rows are gone.
- Folder expansion and Explorer scroll state persist per scope across unmount/mode switches;
  returning no longer auto-expands/scrolls back to the focused function unless selection changes.
- Inline creation/rename renders inside the target folder with only the `file-name` /
  `folder-name` placeholder (no header copy/icon); blur commits a non-empty changed name and
  empties/unchanged renames vanish; invalid input stays open with an inline error.
- Removed the duplicate explorer `New file` / `New folder` header buttons (right-click context
  menu, File menu, `Ctrl+N`, `Alt+N` remain).
- Single Explorer search combines function matches with file-content matches under Files; the
  separate `Search in repository` sidebar button was removed; detached file-editor explorer
  hides the Entry points / Module tree switcher.
- Floating DetachablePanel windows have one desktop-style header with Pop out, Minimize to
  dock, Maximize/Restore (saved bounds, 16px margin), drag/resize and Close; duplicate inner
  close/detach/float controls are hidden while toolbars remain.
- Native detached panel windows use Tauri `create_panel_window` (decorated, resizable,
  minimizable, maximizable, closable) with useful titles; App TopBar/sidebar/canvas/provenance
  chrome is omitted in panel windows and detached API workspace hides duplicate brand/close
  chrome while keeping API target/auth/theme/tabs.

## v0.30.0 — stacked workspace polish and IDE corrections

### Added

- Desktop title bar, File/Edit/View/Help menu bar, shortcut help dialog (`Ctrl+/`), shortcut
  tooltips, desktop context-menu and page-reload guards.
- IDE file management (create, rename/move, delete) in the Explorer and detached editors with
  contained `POST /files`, `PATCH /file` and `DELETE /file` routes and rescan updates.
- Inline IDE-style Explorer naming for New File (`Ctrl+N`), New Folder (`Alt+N`) and Rename,
  empty-folder creation via `POST /api/scopes/{id}/folders` and `directories` in the file list,
  a right-click explorer context menu, TypeScript/Python/JavaScript/Rust extension hints, and
  `Ctrl/Cmd+Shift+S` Save As.
- Repository keyword search modal (`Ctrl+Shift+F`) backed by `GET /api/scopes/{id}/search`;
  clicking a file header or line result opens the editor at the match.
- Optional comments on quoted file ranges carried into assistant context and shown on chips.
- Live Operator persisted horizontal width resize (280–760 px, double-click reset, arrow keys).
- Scoped terminal working directory (`scopeId` + `GET /api/terminal/scope-cwd`) so shells start
  in the active project root; explicit `cwd` still overrides.
- Done plan patches require existing `schemaIds`/`draftIds` when schemas or drafts exist, with
  the `patches-no-blueprint-links` WARN backstop and updated planning guidance.

### Changed

- Status bar owns icon-only Live Operator and Source Control controls and the far-right
  `API workspace` icon+text entry; duplicate invoke/Live Operator strip removed from composer.
- Wide/detached assistant side rail bounds Tasks/Watchers/Blueprint State with hidden-scrollbar
  scrolling, animated arrows, always-visible Blueprint and enabled-only watcher rows with an
  enable hint.
- Composer model picker resolves models from the active provider catalog and clears stale
  provider model IDs.
- API workbench sidebar bounds Routes/Scenarios/Variables and opens in a detached native window;
  Load simulation restyled with grouped cards and a full-width amber `Run load simulation`.
- Terminal header simplified to one row, Cards relabeled Commands, suggestion popup removed.
- Detached assistant/terminal windows preserve turn/scrollback state and close cleanly; the
  Live Operator HUD stays out of detached panel windows and API overlays.

### Fixed

- Deleting or renaming an open file no longer fires a stale content reload during server rescan.
- Detached terminal closes cleanly and handles `Ctrl+C`; assistant messages/context survive
  detach and resume.
- Destructive confirmations use danger styling; quote comments are fully visible while editing.

## Unreleased — assistant turn integrity and lossless export

### Fixed

- Export refreshes the raw assistant archive through the existing session GET before building,
  so focus-hidden rows, empty placeholders, watcher `origin` stamps and a just-accepted prompt
  survive in `fnscope.session.v1` JSON and Markdown without duplicating optimistic turns.
- OpenCode SSE status/idle events are filtered to the turn's session, a stale idle is ignored
  until the turn shows activity, and two idle polls with no running tools finish a turn even if
  `session.idle` never arrives.
- A second assistant turn on the same project session returns `409 Conflict` before archiving or
  calling the model, preventing overlapping turns and aborted-idle cross-talk; the UI takes back
  the rejected optimistic prompt and restores the composer.
- Opening a watcher session in the assistant panel now renders the watcher's full archived
  transcript (human chat and watcher-origin turns) with each turn's own `s<seq>` trace instead
  of only the latest raw event list; terminal watcher/sub-agent scopes no longer stay visually
  open or working, and the session events route accepts `?scopeId=s<N>` for earlier turns.

## v0.20.0 - native Code Mode, assistant parity and canvas tools

### Added

- Opt-in `code` tool mode (default stays `mcp`): one `code.run` tool, JavaScript in an
  embedded QuickJS-NG engine with no host filesystem/network/process/module surface, a
  256 MB memory cap, a 1 MB JS stack, a 120 s clock paused during approvals and 120 nested
  calls; a registry-generated typed signature index with compact return hints in the tool
  description; exactly one `GraphChanged` rescan per script with filesystem mutations.
- A read-only built-in `fnscope-code` cookbook skill (code mode only) with the runtime
  limits, exact return shapes and gotchas, and one copy-ready one-script-per-phase recipe;
  Code Mode guidance points at it selectively.
- A persistent `Tasks` sticker with a live dot that replaces the composer task bar, docks
  to the Assistant panel's left edge or the viewport's right edge, and opens the live task
  list; the last real task list survives the agent's final empty update.
- Node canvas Select/Hand tools (`V`/`H`, `S` alias), Space-hold spring pan, middle-click
  pan, Fit (`F`), `Esc`, `Ctrl/Cmd+0`, a tool pill and matching cursors, with shortcuts
  ignored while typing.

### Fixed

- Assistant provider-wire options and diagnostics, streamed usage merging, retry and
  empty-reply handling, thought/step settling, archived-turn sealing and destructive-shell
  hardening.
- Node view header action labels stay on one line instead of wrapping inside each button.

### Docs

- Feature packs for `assistant-tool-ux`, `node-view-tools` and `responsive-views`; the
  responsive pack records that panel layouts use viewport breakpoints and need container
  queries.

https://github.com/spanexx/fnscope-/compare/v0.19.0...v0.20.0

## Unreleased — tool mode switch (MCP | CLI | Both)

### Added

- `toolMode` in `ai.json` (`mcp` default, `cli`, `both`) with a `FNSCOPE_OPENCODE_TOOL_MODE`
  override, an AI Settings Tool mode selector with helper copy, a fresh-session warning,
  the CLI binary status and a mode badge in the assistant metadata/export.
- CLI tool mode omits `mcp.fnscope` from the generated OpenCode config (zero fnscope tool
  schemas, no MCP startup), scopes the sidecar shell with `FNSCOPE_DB`, `FNSCOPE_SCOPE`
  (the bare scope id) and `FNSCOPE_SERVER_URL`, respawns the sidecar when the CLI turn
  policy changes, and teaches the assistant the fnscope CLI from the same shared guidance
  builder; Both keeps MCP enabled and adds the CLI.
- Per-mode OpenCode session isolation (`opencode`, `opencode-cli`, `opencode-both`) so a
  mode switch starts clean while the MCP session stays reusable.
- `fnscope tool list` / `fnscope tool call` over the REST dispatcher, `FNSCOPE_DB` and
  `FNSCOPE_SCOPE` defaults, bounded `goal show` paging with an outline, and native
  `plan get|upsert|delete`, `skill get`, `goal propose`, `draft edge`,
  `annotation reply|progress` verbs; the dispatcher rejects unknown access levels and
  mutating calls in plan mode, and rescans after a successful mutating call.

## Unreleased — token quick wins

### Changed

- `goal.get` keeps normal goals inline but, when the payload is oversized, returns a
  bounded compact payload with goal metadata, a markdown outline (heading, line, char
  offset/length), a short preview, an explicit INCOMPLETE warning and a paging recipe for
  the spilled file instead of a silent head+tail slice; `plan.upsert` echoes only
  `{planId, title, patchCount}`.
- Oversized MCP observations keep a tighter spill preview (4,000 head + 1,000 tail) and
  spill files are removed on server shutdown and project deletion, with the existing
  24 h startup sweep for stale folders.
- `blueprint.upsertSchema`, `upsertDraft` and `wireEdge` return compact chainable echoes
  (`status`, assigned id, name, counts, edge identity) instead of the full saved record;
  a schema/draft name passed where an id is expected fails with the expected `sch_...` /
  `fn_...` format and the matching real id.
- One shared tool-name resolver accepts canonical (`blueprint.upsertSchema`), MCP-prefixed
  (`fnscope_blueprint_upsertSchema`) and underscore forms plus unambiguous short aliases
  (`fnscope_upsertDraft`), used by `tools.discover` and MCP dispatch; `tools/list` still
  advertises only canonical names.
- The assistant reply headline splits `N in · N cached · N out` when cached reads exist
  (output includes reasoning), staying `N in · N out` otherwise, with exact component
  integers in the hover title.

## Unreleased — persistent read-only watchers

### Added

- Store schema 27: global `watcher_profiles`, per-project `watcher_scope_state` and
  compaction-safe `open_findings`, with profile CRUD, enablement, reset and finding
  upsert/resolve.
- Watcher routes (`/api/watchers`, scoped list/enable/run/reset) and a zero-token manual
  check over empty schemas, dangling relations/edges, unreviewed graph changes and active
  annotations that stages its next prompt for review instead of sending it.
- Watcher settings UI (profiles, allowed tools with mutating tools locked, reset session)
  and an assistant supervisor strip with Run check now, verdict/findings and Stage prompt.

## Unreleased — session tree, read-only sub-agent viewer and orchestrator guidance

### Added

- Store schema 26 `agent_sessions` (main/subagent/watcher, parent links, owner key, engine
  and external session ids, event scope, interaction mode, model, status) with register
  (owner upsert), list, get and update methods.
- `GET /api/scopes/{id}/sessions` and `GET /api/scopes/{id}/sessions/{session_id}/events`;
  `AssistantRequest.targetSessionId` is refused with HTTP 403 for read-only sub-agent and
  supervised watcher sessions.
- `EngineCapabilities.subagents` and capability-gated orchestrator guidance in the shared
  native instructions (direct path for tiny jobs, delegation only when supported).
- OpenCode child sessions are registered and forwarded into their own `s<parent>.<k>`
  scope, excluded from the parent answer, and aborted when the parent is cancelled.
- The assistant drawer opens any session with a sticky breadcrumb/sibling header and a
  read-only banner instead of the composer.

## Unreleased — live sync and change tracking

### Added

- Server-owned filesystem watcher for desktop, browser and CLI workspace mode: a filtered
  750 ms metadata poll that feeds a single-flight rescan coordinator, so shell/editor edits
  reach SQLite and the UI without a manual refresh (`--no-watch` disables it).
- Store schema 25 change ledger: `graph_change_events` and `graph_function_changes` record
  each rescan's added/modified/removed/moved/formatted functions with line counts, a bounded
  unified diff, ast hashes and inserted step ids; identical rescans keep their revision, and
  the newest 100 events per project are retained.
- `GET /api/scopes/{id}/events` streams `GraphChanged` frames; `GET .../changes` and
  `POST .../changes/review` expose and acknowledge the ledger.
- Canvas change feedback: transient node pulse, persistent badge with source tag, a stored
  diff popover with Mark reviewed / Clear all, changed-step highlighting and a jump toast.

### Changed

- `fnscope_core::walk_source_files` is the one filtered walk shared by the scanner and watcher.

### Removed

- The CLI's detached polling watcher (`crates/fnscope-cli/src/watch.rs`); the server owns watching.

## Unreleased — assistant reply metadata

### Added

- Assistant replies show their model, duration and token usage on hover or focus next to
  Copy/Reply, with the input/output/reasoning/cached breakdown in the tooltip. Values are
  captured per engine, persisted on the turn (store schema 24:
  `assistant_messages.model`, `usage_json`, `duration_ms`) and exposed by the ask response
  and the session archive as optional `model`, `usage` and `durationMs`.

## v0.19.0 — model picker, tabbed AI settings and a working desktop window

### Added

- `GET /api/agent/catalog` runs `<opencode> models --verbose` (8 s bound, 60 s cache) and merges
  OpenCode-native models ahead of configured provider `/models`; `ModelOption` additively exposes
  `provider`, `source` (`opencode`|`provider`) and `free`, and `CatalogCurrent` adds `source`.
- Advertised thinking variants are sorted canonically (`none, minimal, low, medium, high, xhigh,
  max`, then alphabetical) with `default` as the implicit first choice.
- `ai.json`, `AiSettingsView` and `AiSettingsUpdate` add `modelSource` (`provider`|`opencode`);
  omitted values preserve the saved source and invalid values return HTTP 400.
- OpenCode-native `provider/model` selections skip the `fnscope` provider override and send native
  `providerID`/`modelID` and `variant` in the sidecar prompt body.
- Shared `ModelBrowser` (`ui/src/ai/ModelBrowser.tsx`) with search, Recent + provider groups, Free
  badges, provider sublabels and a variant panel; pure helpers in `ui/src/ai/models.ts`.
- Composer model pill (name + Free badge + chevron) and thinking dropdown persist immediately via
  `PUT /api/ai/settings`.

### Changed

- AI Settings is a compact fixed-header/footer modal with **Model**, **Provider** and **Memory**
  tabs; Model embeds the model browser, runtime selector and engine catalog.
- Built-in hides OpenCode-native entries; external engines display that they own model selection.

### Fixed

- Blank Tauri window: `AssistantPanel.tsx` shadowed the `currentModelOption` import with a
  self-referential `const`, causing a TDZ error before React mounted; renamed to
  `selectedModelOption`.

## Unreleased — Unified tool architecture sign-off (Wave 4)

### Added

- `MockBridge` transports scripted workspace snapshots, image/data payloads, simulated
  `bridge_timeout` and `bridge_error` replies, and exposes call history for headless contract tests.
- `TauriIpcBridge` dispatches `UiCommand` events and resolves `fnscope-ui-ack` acknowledgements over
  native Tauri IPC through a `TauriIpcRuntime` adapter. The desktop shell installs it at runtime via
  `WorkspaceServer::set_ui_bridge`; `UiBridgeClient` handles native Tauri events in the webview and
  keeps the HTTP ack path in browser tabs.
- Headless mixed-tool contract test drives discovery, `blueprint.upsertSchema`,
  `blueprint.upsertDraft`, `blueprint.wireEdge`, `ui.switchView`, `ui.selectBlock`,
  `ui.captureViewport`, `terminal.send` and `terminal.read` through `MockBridge` and seals
  `final` with one observation per call.

### Removed

- Legacy server-side fenced `fnscope-actions` parser, `AssistantActionEnvelope`, `ACTION_ALLOWLIST`,
  `parse_session_recalls` loop and active `AssistantResponse.actions` field.
- `ui/src/actions/*` catalog, hand-written argument validators, `ActionBus` and provider. Historical
  `actions_json` chips remain read-only display records.

### Changed

- `ToolDispatcher` is the only validation/authorization/timeout/record path for both backend and
  frontend tools; `GET /api/tools` remains the one typed manifest while `UiBridgeClient` answers
  runtime bridge requests.
- Contract §42 locks the seven unified-tool invariants; drift D-38 and D-39 are resolved.

## Unreleased — Unified blueprint architecture (Wave 3)

### Added

- `ScreenSnapshot` v2 (`ui/src/assistant/screenSnapshot.ts`, `ui/src/lib/types.ts`) now reports
  `selection.edgeIds`, explicit `draftSelectedIds`/`schemaSelectedIds`, `theme`,
  `terminal { open, tab, sessionId }` and `panels.* { open, mode }`. The server validates it with
  closed typed serde structs; unknown fields, missing blocks, wrong enums and malformed arrays are
  rejected before the assistant handler.
- `blueprint.listDrafts`, `blueprint.getDraft` and `blueprint.getSchema` give the model read parity
  with the writes. Schema relations persist `sourceField` (accepting legacy `field`).
- `ui.captureViewport` acknowledgements carry `{ mime, data }` JPEG bytes; `UiTool` maps them to
  `ToolContent::Image` and the next model step receives them in provider multimodal format attached
  to a `user` message, never inside a `tool` role message. Terminal `open`/`send`/`read`
  acknowledgements return the real session tail/digest in observation data.
- `workspace.generateCode` treats a path-like `draft.module` (for example
  `src/validation/hotelValidation.ts`) as the module file path and groups multiple drafts sharing a
  module into one file without clobbering exports.

### Changed

- Draft edges now carry `target_kind` and `target_id` (store schema **14**) while preserving
  `targetSchemaId`/`targetDraftId` compatibility. `blueprint.wireEdge`/`upsertEdge` accept
  `targetSchemaId`, `targetDraftId` or `{ targetKind, targetId }`; stores and HTTP routes validate
  targets against schemas and peer drafts. `blueprint.check` clears `draft_not_wired` for peer-draft
  calls and the Node/Story/1-Hop views draw and edit draft→draft wires.
- `workspace.invokeFn` uses a typed schema for `args`, `receiverArgs` and `calls`.

### Fixed

- D-34 is resolved: saved draft-to-draft `calls` now round-trip, validate, audit and render instead
  of being rejected against schemas only.

## Unreleased — Unified tool bridge (Wave 2)

### Added

- `UiBridgeTransport`/`SseUiBridge` execute every frontend tool (`app.*`, `ui.*`,
  `workspace.applyFix`, `terminal.send/read/open`) inside the active turn: the server persists a
  `UiCommand`, the browser applies it and acknowledges with its refreshed `ScreenSnapshot`, and the
  tool records exactly one observation. A missing ack times out cleanly after 6 s as
  `bridge_timeout`.
- `GET /api/tools` returns the server-driven tool manifest (`name`, `description`, `schema`,
  `origin`, `permission`) from the catalog; the UI consumes it for chip validation.

### Changed

- `ui.switchView` normalizes `blueprint` to the Node canvas (`node`) and `graph` to `map`; all
  `ui.*` tools are core and callable without discovery.
- `workspace.applyFix` advertises `{ patch }` and `blueprint.wireEdge` advertises `fnId`, matching
  their handlers.
- `todo_write` no longer blocks completion or rewrites final replies; unfinished/deferred nudges
  and the deferred `actions[]` queue are removed, and archived chips are display-only.
- `ScopeSealed.reason` is now `final | cancelled | step_limit | error | permission_denied`.
- The repeat guard from the third identical call injects a synthetic `ok:false` observation
  instead of sealing; continued repetition ends only at `step_limit`.

## Unreleased — Unified tool contract (Wave 1)

### Added

- `fnscope-agent::tool` now owns `ToolOrigin`, `ToolObservation`, `ToolContent`, `ToolHandler`,
  `ToolRegistry` and `ToolDispatcher`; backend tools share one validate → permission → execute →
  normalize → observation lifecycle.
- Recursive input validation covers nested `properties`, `items`, `$ref`, `required`, `enum`,
  `allOf`/`anyOf`/`oneOf` and `additionalProperties`.
- `blueprint.upsertSchema`, `blueprint.upsertDraft` and `todo_write` schemas are generated from
  typed `serde`/`schemars` structs; relation items now require `kind` and `targetSchemaId`.
- `todo_write` and `tools.discover` are registered handlers; discovery filters the same registry
  specs instead of a second execution list.

### Changed

- Every backend-executable call emits exactly one transcript observation, including validation
  errors, permission denials and execution failures. `ui.*` and the frontend `actions[]` path are
  unchanged until Wave 2.

## Unreleased — Blueprint workspace UI

### Fixed

- Canvas pan/marquee gestures no longer start from portaled dialogs, popovers or menus. React still
  bubbles their pointer events through the Node canvas, which captured the pointer and swallowed
  the dialog's Save/Cancel click (`Edit draft edge` could not close).

### Added

- Story view renders a complete authored draft: contract table, return type, declared errors,
  numbered execution steps, clickable connected blocks and inline blueprint findings, with
  `Open in Split`, `Open in Node` and `Generate Code` quick actions.
- 1-Hop view renders the same draft as a neighbourhood: incoming draft callers and inputs on the
  left, the draft card in the centre, and outgoing draft/schema links on the right.
- An empty Story selection lists every draft (entry drafts first) and schema in a clickable
  Blueprint Overview instead of a blank canvas.
- Node view lays authored blocks out in deterministic left-to-right swimlanes: entry/validation
  drafts, service drafts, then schemas, with barycenter row ordering and an `Auto-Arrange` action
  that recomputes and persists the layout.
- Blueprint wires now leave the right port and enter the left port with horizontal Beziers,
  carry kind colours (calls blue, writes amber, reads teal, relations slate), and hide their
  labels until an endpoint is hovered or selected.
- Hovering or selecting a block keeps it and its 1-hop neighbours at full opacity and dims the
  rest; plain drag on empty canvas is a marquee, Shift-click toggles cards, Alt-drag moves a
  card's downstream subtree, and drags paint through `requestAnimationFrame` before committing
  on pointerup.
- The shell, canvas and every flex child now enforce `min-height: 0`/`min-width: 0` inside a
  non-scrolling document, so the terminal can never push the header or footer off-screen; closing
  it clears the maximized flag and a window resize re-clamps the stored height.
- Assistant, Terminal and Inspector share a `DetachablePanel`: docked in their slot, floating as
  a draggable/resizable in-viewport window with persisted bounds, or popped out to a native Tauri
  window on `/?panel=<id>` that syncs scope, selection, view and theme over
  `BroadcastChannel('fnscope-workspace-sync')` and re-docks when it closes.

## Unreleased — Assistant session export

### Added

- Export session icon in the assistant header with Markdown and JSON downloads.
- Versioned `fnscope.session.v1` JSON containing session id, scope/focus metadata, `mN` message
  ids, raw events, child scopes and resolved tool calls.
- Readable Markdown export with message ids, context, replies and tool-call evidence.

### Changed

- The served UI now carries a `fnscope-build` stamp derived from `ui/src` and `ui/index.html`, so
  the browser bundle, the installed CLI and the installed Tauri desktop app can be checked against
  the working tree with `scripts/check-surfaces.sh`.
- Embedded assets are served `no-store, no-cache, must-revalidate` with `Pragma: no-cache`, and
  `/api/health` reports the workspace `version` plus the embedded `ui_hash`. The CLI refuses to
  reuse an active server whose version or `ui_hash` differs, instead of serving an older bundle.
- The Windows `fnscope.exe` is a checked surface: the Desktop workflow publishes a
  `cli-windows-x64` artifact, `scripts/install-windows-cli.sh` installs it, and
  `scripts/check-surfaces.sh` verifies its build stamp.
- The floating Live Operator composer is a multi-line textarea that grows to six rows, widens for
  wrapped prompts and expands on demand; the floating bar and the collapsed circular button show a
  live `#sN` status ticker with a task/event mini-peek, and a sealed turn shows `Done` or
  `Needs attention` before returning to idle.
- The assistant drawer reads at 14.5 px prose and 13 px thoughts/tools, with 11.5-12 px badges, and
  no empty `#mN` message card renders under a working `#sN`.

### Fixed

- Stop, a project switch with a live ask, Clear Working Focus and removing a project now cancel
  the server-side agent turn instead of only closing the browser connection; a cancelled turn
  seals as `interrupted` and a deleted project can no longer be re-registered by its own scan.
- With no project open, the Live Operator card and composer state that a project is required
  instead of greying out with no explanation.
- A turn that stops while its task list is still open no longer seals as a clean finish: the
  controller nudges it to finish (twice at most), then seals with `issues` and a reply naming the
  open tasks. A UI-only turn answers with the actions it ran instead of the
  "Deferred workspace actions." placeholder.
- `app.navigate` and `ui.switchView` share the canonical `story | map | split | raw | node` view set
  (`graph`/`blueprint` map to `map`, `code` to `story`, `diff` to `split`), and the tool
  acknowledgement is built after the state commit, so the returned snapshot shows the new view and
  selection immediately. `inspectorOpen` and `hasBlueprint` are separate fields.
- `todo_write` checklists are carried across the turns of a session, invalid `ui.*` payloads are
  repairable failures inside the turn, and an empty provider reply is retried once before sealing.
- The assistant session export shows an `Exported <filename>` toast and keeps the blob URL alive
  for three seconds; the zero `0 callers · 0 steps` context badge is hidden on project-level
  messages; command shells run PowerShell with `-NoProfile`.

## v0.18.0 — Agent lifecycle, embodied control and release hardening

**2026-12-13**

The agent became a visible, controllable operator instead of a one-shot
explainer.

### Added

- **Event-driven SSE lifecycle.** `ScopeOpened`, streaming `ThoughtDelta`,
  `InterimMessage`, `ActionProposed`, approvals, observations, `UiCommand`,
  `Diagnostics` and `ScopeSealed` are persisted and broadcast as one durable
  event stream. `tools.discover` advertises a compact core catalog and loads
  richer schemas on demand.
- **Access policies.** `Full Access` (default) runs standard reads, writes,
  patches, blueprint mutations, codegen, invoke, focus, UI commands and shells
  without prompts; `Limited Access` pauses on mutations and shells and can
  remember `Always` rules.
- **Task timeline.** `todo_write` keeps a per-turn task list and injects it into
  every model step, so long turns show progress without ending the scope.
- **Cross-scope symbol breadcrumbs.** The linker indexes definitions, exports,
  callers, indirect registrations and test references across every registered
  root; `workspace.traceSymbol`, the header badge/popover and the file peek use
  the same facts, including untrusted HTTP/CLI boundaries.
- **Embodied app control.** Six core `app.*` tools (`navigate`, `focus`,
  `openPanel`, `highlight`, `selectNode`, `setInvokeMode`) emit `UiCommand` over
  SSE, wait for `ui-ack` and return the refreshed `ScreenSnapshot`. Every ask
  carries view, scope, selection, panels, invoke mode, visible error and active
  highlight.
- **Five-level scope boundaries.** `function | class | file | module | project`
  resolve by name, id or path in core and the UI. The workspace header renders a
  clickable trail with Zoom In/Out; the Node canvas keeps internal functions and
  edges and collapses cross-boundary callers/callees into interactive inbound and
  outbound pins with source peek and focus jump.
- **Pre-seal caller impact checks.** After every file mutation the server runs
  the stack checker, records external caller/test files from
  `symbol_breadcrumbs` on the `Diagnostics` event, and blocks a clean seal while
  callers still fail. The real `file:line` compiler/test lines are fed back for
  up to two repair turns.
- **Live TypeScript and stateful classes.** The node runner probes for a Node 22+
  binary (including the Windows install under WSL), runs TypeScript with
  `--experimental-strip-types`, typechecks with `tsc --noEmit` when configured,
  and executes a `calls` sequence against one class instance, returning each
  step's result plus `finalState`.

### Changed

- Store schema is **13**; `symbol_breadcrumbs` and the assistant archive
  additions are additive and migrate in place.
- Early scan pruning skips `target`, `node_modules`, `.git`, `.fnscope`, virtual
  environments, caches and framework build directories before `read_dir`.
- The Node runner now picks the first capable Node instead of trusting the first
  `node` on `PATH`; a Node below 22 falls back to labelled simulation for
  TypeScript.

### Fixed

- A missing UI acknowledgement returns `ok:false, timedOut:true` after six
  seconds instead of hanging the turn.
- A boundary canvas no longer lets schema/draft blocks shrink the internal
  functions into unreadable slivers; the class view fits at 160% with its methods
  visible.
- Highlights are rendered in the workspace header so a call-site highlight stays
  visible in Story, Split and Node views.
- `CommandDiagnostics` now captures compiler stdout/stderr and finds per-user
  toolchains, so pre-seal reports contain real diagnostics rather than only an
  exit code.

### Verification

- `cargo test --workspace`: 674 passed, 0 failed.
- `npm --prefix ui test`: 135 passed, 0 failed.
- `node ui/scripts/check-ui.mjs`: `UI_CHECK_OK (148 source files)`.
- `bash scripts/check-culture.sh`: `CULTURE_OK`.
- Live: cross-scope vulnerability audit with embodied highlighting; narrow
  `format_price` signature change caught twice by the pre-seal check and repaired
  before sealing; live `UserService` TypeScript run with `simulated:false` and
  state persisted across `createUser` → `getUser`.

## Earlier releases

See `docs/releases/` for v0.17.x and earlier.

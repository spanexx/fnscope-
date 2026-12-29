# fnscope — Current state (updated 2026-12-13)

> **Agent terminal control and live visibility (2026-12-29, unreleased).** The assistant's
> shell is now always the shared PTY: `terminal.run` accepts `sessionId`, `background` and
> `cwd`, keeps long-running servers live and visible, and returns section 27 status/tail/
> digest fields. OpenCode native bash is denied in MCP/Both/Code modes so commands route
> through fnscope's terminal tools (CLI mode keeps native bash as its CLI transport). The
> assistant shell row streams a best-effort live tail inline with an explicit Open in
> terminal button, and the dock refreshes its session list every 1.5 s while open without
> changing selection or focus. Evidence: `docs/features/agent-terminal-control/` (GRILL,
> PRD-TRD, IMPL), drift D-106..D-108, contract §62, browser lane screenshots.

> **Unified assistant context assembly (2026-12-28, unreleased).** Every assistant turn is
> assembled once by the typed assembler in `crates/fnscope-server/src/assistant_context`:
> quotes, explicit targets, selected source, scope index, breadcrumbs, screen snapshot,
> boundary, goal pointer, focus, reply excerpt and terminal digest are deduplicated
> line-for-line and nothing is silently clipped. The 40,000-character inline priority budget
> writes the complete deduped context to a capped (64 MiB) temp spill file named in a
> `CONTEXT SPILL` header; `AssistantContextSummary` and the UI "Context sent:" title report
> deduped items, omitted inline sections and the spill. The composer sends typed
> `quotedRanges` and clears stale `include`/`agentFocus`. Evidence:
> `docs/features/context-assembly/` (GRILL, PRD-TRD, IMPL, VERIFY), drift D-105, contract §60.

> **v0.18.0 — Agent lifecycle, embodied control and release hardening (2026-12-13).**
> The agent is now a visible, controllable operator. The turn lifecycle streams over SSE
> (`ThoughtDelta`, `InterimMessage`, `ActionProposed`, observations, `UiCommand`, `Diagnostics`,
> `ScopeSealed`), `tools.discover` loads the core catalog and richer schemas on demand,
> `Full/Limited Access` policies gate mutations and shells, and `todo_write` keeps a live task
> timeline. Cross-scope symbol breadcrumbs link definitions, exports, callers, indirect
> registrations and test references across every root; `workspace.traceSymbol` and the header
> badge/popover expose them. Six embodied `app.*` tools drive the UI over SSE and return the
> refreshed `ScreenSnapshot` (view, scope, selection, panels, invoke mode, error, highlight).
> Five-level scope boundaries (`function | class | file | module | project`) drive a clickable
> header trail, Zoom In/Out, and Node-canvas inbound/outbound pins with source peek and focus jump.
> A pre-seal impact check runs the stack checker after each mutation, records external caller/test
> files on `Diagnostics`, and refuses a clean seal while callers still fail. `workspace.invokeFn`
> runs live TypeScript through a probed Node 22+ binary with `--experimental-strip-types`, checks
> `tsc --noEmit` when configured, and executes a `calls` sequence against one class instance,
> returning per-step results and `finalState`. Evidence: 674 Rust tests, 135 UI tests,
> `UI_CHECK_OK (148 source files)`, `CULTURE_OK`, and three live acceptance tests (vulnerability
> audit with embodied UI, no-kickbacks signature edit, live stateful TypeScript run).


> **Unified runners update (2026-12-06, 0.9.0).** `--invoke` now accepts
> `simulate | node | python | go | rust`. Every live mode goes through one `Runner` contract:
> a private scratch cwd, a stripped environment, hard timeout/pipe caps, and exactly one JSON
> envelope on stdout. Python is implemented with preflight, `async` support, fd-level stdout
> capture and clean fallback wording; Go runs exported free functions with primitive parameters.
> Rust runs public synchronous non-generic functions with simple parameters (Windows stdout
> capture added in 0.10.0).
> This is process containment, not a filesystem/network sandbox. Instance methods accept optional
> `className`/`receiverArgs` (collapsed **Receiver** row in the invoke drawer) so stateful
> receivers can run. Evidence:
> `docs/features/unified-runners/` (GRILL, PRD-TRD, IMPL, VERIFY).

> **Invoke drawer update (2026-12-07, 0.9.0).** The drawer is preview-first: arguments,
> receiver constructor and payload/raw output use compact highlighted JSON previews with one
> Edit/Preview toggle, and the receiver is a single collapsed row. The drawer expands from 320px
> to 560px. A run replays on the canvas: the header rings and pulses, each real step moves from
> pending to active to done, the map centre/callee highlight, and done/failed are shown in the
> same status pill. Evidence: `docs/features/workspace-ui/` IMPL/VERIFY sections.

> **Limits mitigation update (2026-12-07, 0.10.0).** The container sandbox and the
> remaining feasible limits are implemented: Node maps named constructor keys to parameter order,
> the manifest carries `className` and the drawer prefills/resets from it, invoke drafts persist
> per scope+function, Go runs exported methods with JSON receiver state and the wide primitive set,
> Rust accepts 128-bit/usize/char parameters and captures stdout on Windows, Windows children get a
> Job Object memory cap, and the invoke drawer consumes real `loading | preparing | running` NDJSON
> stages. Evidence: `docs/features/container-sandbox/` and
> `docs/features/unified-runners/` VERIFY.
>
> **Tauri desktop wrapper (2026-12-07, unreleased).** `apps/desktop/src-tauri` wraps the existing
> local server in a native Tauri 2 window. It binds `127.0.0.1:0`, points the window at the actual
> port, and gracefully shuts the server down on exit. The browser/CLI lane still uses the same
> server and UI. GitHub Actions has a separate desktop installer workflow for MSI/NSIS, DMG and
> deb/AppImage, plus a Linux desktop-check job. Signing is deferred. Evidence:
> `docs/features/tauri-desktop/`.
>
> **Node view and explicit IDs (2026-12-07, 0.11.1).** The graph now carries stable
> `inputId` values and each step links the inputs it reads; invoke responses and every trace
> entry carry `fnId`/`stepId`/`inputIds`. A fifth **Node** canvas anchors on the selected
> function, shows sharp rectangular blocks and directed SVG edges, defaults to downstream
> reachability, and has a Callers direction. Runs highlight the active block, step and outgoing
> edge. Evidence: `docs/features/node-view/` (GRILL, PRD-TRD, IMPL, VERIFY).
>
> **Container sandbox update (2026-12-07, 0.10.0).** `FNSCOPE_SANDBOX=docker`
> wraps every live runner in `docker run --network=none` with a read-only project mount,
> a bounded `/tmp`, non-root/cap-drop/no-new-privileges and CPU/memory/PID limits. The
> generated Rust image vendors `serde_json`/`libc`; `scripts/sandbox-images.sh` prepares
> all images. Default remains the process runner. Evidence:
> `docs/features/container-sandbox/` (PLAN, IMPL, VERIFY).

> **Project blueprint update (2026-12-08, unreleased).** Feature 1 of the visual
> system-architect direction: a project can be created with a freeform stack before any code
> exists. `ProjectBlueprint` (name, language, framework, database, notes) is stored in SQLite
> schema 4 beside an empty `FnGraph`; an existing scan keeps its graph. `POST
> /api/workspace/create`, `GET /api/env/probe`, `GET /api/scopes/{id}/blueprint` and
> `GET /api/workspace/blueprint?path=` are additive. The CLI adds `fnscope create`,
> `fnscope env` and `fnscope mcp` (JSON-RPC 2.0 over stdio with `create_project`,
> `get_project_blueprint`, `list_projects`, `probe_environment`). A running server writes a
> per-database `server.json`; the CLI and MCP join it instead of binding a second server, and
> the UI polls `/api/scopes` every 3 s so external creates appear live. The New Project dialog
> offers four presets, freeform stack inputs and non-blocking PATH badges; an empty store is a
> welcome state, not an error. Evidence: `docs/features/blueprint-project/` (GRILL, PRD-TRD,
> IMPL, VERIFY, `simulate.sh`). Gates: 405 Rust tests, 27 UI tests,
> `UI_CHECK_OK (89 source files)`, `CULTURE_OK`, `BLUEPRINT_SIM_OK`; D-16 resolved.

> **Schema model update (2026-12-08, unreleased).** Feature 2 of the
> visual system-architect direction: language-neutral data schemas with stable ids.
> `SchemaRecord`, `SchemaField` and `SchemaRelation` are additive; store schema 5 adds
> `schemas`, `schema_fields` and `schema_relations`, and a re-scan preserves them.
> The scoped routes `GET/POST /api/scopes/{id}/schemas` and
> `PUT/DELETE /api/scopes/{id}/schemas/{schemaId}`, the `fnscope schema` CLI group and
> the MCP tools `list_schemas`/`create_schema`/`update_schema`/`delete_schema` are the
> three surfaces. No UI block or code generation is part of this pack. Evidence:
> `docs/features/schema-model/`; contract §18. Gates: 422 Rust tests, 27 UI tests,
> `UI_CHECK_OK (89 source files)`, `CULTURE_OK`, `SCHEMA_SIM_OK`.

> **Visual schema blocks update (2026-12-09, unreleased).** Feature 3 of the visual
> system-architect direction: the Node view renders language-neutral schemas as
> `SCHEMA` cards above function reachability, including schema-only projects with
> zero functions. Cards can be dragged freely and their positions persist per scope.
> The inspector creates and edits names, fields, constraints, order and relations;
> protected delete keeps a `409` referrer list inline. Ports draw relations with live
> duplicate/self/inverse/no-id verdicts, a selected wire can be re-routed or removed,
> and relation writes are optimistic with rollback. A 3-second schema poll picks up
> CLI/MCP writes without resetting zoom, pan or selection. Evidence:
> `docs/features/schema-blocks/`. Gates: 422 Rust tests, 36 UI tests,
> `UI_CHECK_OK (92 source files)`, `CULTURE_OK`, `SCHEMA_BLOCKS_SIM_OK`.

> **Constraint pills and window blocks (2026-12-09, unreleased).** The Schema Inspector now
> shows only active constraints as removable pills with a `+ Rule` menu (`unique`, `min`, `max`,
> `default`, `pattern`, `enum`, Custom; enum/custom use the JSON explorer) and slim field cards
> with drag reorder. Schema Blocks select on one click, open on double-click, resize with a
> persisted per-scope footprint, turn compact below 168×84, reflow their text, and show a
> scrollable collision-aware hover popover. The canvas gained a dot grid and a `→ kind` wire
> pill. Evidence: `docs/features/schema-blocks/` phase 7, D-20/D-21. Gates: 422 Rust tests,
> 38 UI tests, `UI_CHECK_OK`, `CULTURE_OK`, `SCHEMA_BLOCKS_SIM_OK`.

> **Draft functions and schema wires (2026-12-09, unreleased).** Feature 4 of the visual
> system-architect direction: authors can create draft controllers/services/functions with typed
> inputs, ordered steps, returns and error branches, group them in module containers, and wire
> them to Schema Blocks with `reads`/`mutates`/`creates`/`deletes` edges. Drafts persist in
> additive SQLite tables (store schema 6) with stable `dfn_`/`inp_`/`stp_`/`fse_` ids, survive
> re-scans, and a draft edge blocks a schema delete with a `409` listing the draft and edge ids.
> HTTP, CLI (`fnscope draft …`) and MCP (`list_drafts`, `create_draft`, `update_draft`,
> `delete_draft`) share the same store. The canvas mirrors the schema physics and polls external
> writes every 3 seconds. Evidence: `docs/features/draft-functions/`. Gates: 440 Rust tests,
> 47 UI tests, `UI_CHECK_OK (101 source files)`, `CULTURE_OK`, `DRAFT_FUNCTIONS_SIM_OK`.

> **Blueprint gap-checker (2026-12-09, unreleased).** Feature 5 audits the whole blueprint
> with a deterministic rule engine over the same compact snapshot an AI would receive:
> `money_as_float`, `missing_primary_id`, `empty_schema`, `draft_without_steps`,
> `mutation_without_error_branch`, `multi_mutation_transaction`, `draft_not_wired`,
> `unknown_edge_target` and `duplicate_edge`. Findings carry stable target ids and optional
> complete PUT patches. The Assistant panel gains **Inspect Blueprint**, severity badges on
> the matching canvas cards, and **Apply Fix** through the normal schema/draft routes; the
> same audit is exposed as `POST /api/scopes/{id}/blueprint/check`, `fnscope check` and the
> MCP tool `check_blueprint`. The assistant dock now opens on data-only projects so the audit
> is reachable with zero functions. Evidence: `docs/features/blueprint-gap-checker/`.

> **Path-safe code generation (2026-12-09, unreleased).** Feature 6 closes the loop: a
> **Generate Code** dialog shows a dry-run plan with per-file diffs, blocked-file warnings and
> an overwrite consent, then writes only inside the project's canonical root through temp
> files and renames. Generated files carry a `fnscope:generated` marker and a
> `fnscope:fn=<id>` line, so drafts link back to the scanned functions and gain a `GENERATED`
> chip. TypeScript (plain or Prisma), Python, Rust and Go templates cover schema/ORM files
> and one function file per draft; no package manager runs. The same plan is available as
> `POST /api/scopes/{id}/generate`, `fnscope generate` and the MCP tool `generate_code`.
> Evidence: `docs/features/codegen-loop/`. Gates: 474 Rust tests, 57 UI tests,
> `UI_CHECK_OK (104 source files)`, `CULTURE_OK`, `CODEGEN_SIM_OK`.

> **Scanned schemas and function links (2026-12-09, unreleased).** The scanner now extracts
> data models from existing code — Prisma `model`, SQL `CREATE TABLE`/FK, exported
> TypeScript interfaces/types/classes, Python Pydantic/SQLAlchemy/dataclass, exported Go
> structs and Rust `pub struct`s — and merges them beside authored schemas with
> `origin` (`authored`/`scanned`/`synced`) and `sourceFile`. Authored schemas, ids and
> constraint pills are never overwritten by a rescan. Functions get `reads`/`writes`/
> `creates`/`deletes` touchpoints, exposed as `GET /schema-links`, `fnscope schema links`,
> MCP `list_schema_links`, and READ/WRITE chips in One Hop, Split and Node. `FnGraph` stays
> at `schemaVersion: "1.0.0"`. Evidence: `docs/features/schema-scanning/`. Gates: 490 Rust
> tests, 71 UI tests, `UI_CHECK_OK (111 source files)`, `CULTURE_OK`, `SCHEMA_SCANNING_SIM_OK`.

> **Contextual assistant update (2026-12-06).** The assistant is a closed-by-default right dock.
> Function, input, caller and step actions add removable context chips instead of writing a
> question; the user types the question once. Only one right panel is open at a time. The workspace
> header and story surface were compacted, code wraps, and pane scrollbar tracks are hidden.
> Evidence: `docs/features/assistant-context/` (GRILL, PRD-TRD, IMPL, VERIFY). Version 0.8.0 is
> published with four platform archives and `SHA256SUMS`.

> **Scope removal update (2026-12-05).** Every stored scope card in the **Scanned scopes** popover
> has a trash icon. It confirms, deletes the project from SQLite, refreshes the list and never
> deletes source files or the remote cache. Evidence: `docs/features/scope-removal/` (GRILL,
> PRD-TRD, IMPL, VERIFY). Version 0.7.1 is published with four platform archives and `SHA256SUMS`;
> removal uses an in-app confirmation modal, never the browser confirm.

> **GitHub source update (2026-12-04).** `scan` and `open` accept public GitHub repository and
> folder URLs. fnscope clones a shallow/sparse checkout into a private cache, scans it, and labels
> it `owner/repo[/folder]`. File (`blob`) URLs scan the containing folder. No flag, no repository
> code execution, no token storage. The CLI also shows fetching/cloning, a per-second spinner,
> scan and enrichment progress, and the stored result. Evidence:
> `docs/features/github-source/` (GRILL, PRD-TRD, IMPL, VERIFY). Versions 0.6.0–0.6.2 cover the
> feature, file URLs, progress output and resumable enrichment; 0.6.3 is published with four
> platform archives and `SHA256SUMS`.

> **Assistant presentation update (2026-12-03).** Assistant replies render Markdown and sit flat
> on the panel: only user turns keep a bubble. Stored scopes scanned from `.` now use the project
> directory name (for example `fnscope`) instead of `.`. The assistant now answers briefly and ends
> with a grounded `Follow-up:` line. Evidence: `docs/features/assistant/VERIFY-assistant.md` and
> `docs/features/open-stored/VERIFY-open-stored.md`. Versions 0.5.2 and 0.5.3 are published with
> four platform archives and `SHA256SUMS` each.

> **Provider diagnostics update (2026-12-03).** AI setup now keeps the provider's own error message
> instead of hiding it behind a bare 502, logs failures to the browser console, sends the
> `x-opencode-session` header and user agent OpenCode requires, and normalises enrichment URLs to
> `/chat/completions`. This makes wrong models, missing headers and rate limits visible. Evidence:
> `docs/features/ai-settings/VERIFY-ai-settings.md` (0.5.1 section). Version 0.5.1 is published
> with four platform archives and `SHA256SUMS`.

> **Stored-open update (2026-12-03).** Bare `fnscope` / `fnscope open` now serves every project
> already in SQLite, starts a private server and opens the default browser. No scan runs and no
> flag is needed; a target still scans that directory. The server lives only as long as the
> `fnscope` process, so there is no background daemon. Evidence:
> `docs/features/open-stored/` (GRILL, PRD-TRD, IMPL, VERIFY). Version 0.5.0 is published with
> four platform archives and `SHA256SUMS`; the installed Linux and Windows binaries report
> `fnscope 0.5.0`.

> **Browser AI setup update (2026-12-03).** The whole AI system is now configurable in the
> browser: API URL, model, key, and automatic scan enrichment. The top-bar **AI setup** dialog
> saves `ai.json` beside the SQLite store, applies the assistant immediately, and is read by the
> next CLI `scan`/`open` for enrichment. **Save & test** makes one tiny model request. The key is
> never returned to the browser, only a masked hint. Evidence: `docs/features/ai-settings/`
> (GRILL, PRD-TRD, IMPL, VERIFY). Version 0.4.0 is published with four platform archives and
> `SHA256SUMS`; the installed Linux and Windows binaries report `fnscope 0.4.0`.

> **Assistant update (2026-12-03).** A floating, bounded assistant now explains the selected
> function from its record, source, immediate callers and callees, and its steps. Unrelated
> functions never enter the prompt; a direct neighbour's source joins only when the user asks for
> one hop, up to three per turn. "Colors" means callers, and the selected source is always
> included. The UI shows a setup state when no model endpoint is configured; the server returns
> HTTP 503 instead of inventing an answer. Evidence: `docs/features/assistant/` (GRILL, PRD-TRD,
> IMPL, VERIFY). Version 0.3.0 is published with four platform archives and `SHA256SUMS`; the
> Linux and Windows binaries report `fnscope 0.3.0` and their release checksums were verified.

> **System store update (2026-12-03).** Scans now go into one local SQLite database instead of
> writing `.fnscope/` into every repository. The store is normalized (projects, functions,
> parameters, steps, callers, errors, return fields, enrichment cache), the DB is the default,
> `scan --out` remains the portable-file escape hatch, and `projects` / `forget` manage it.
> Evidence: `docs/features/system-store/` (GRILL, PRD-TRD, IMPL, VERIFY). Version 0.2.0 is
> published; all four platform builds and checksums were verified.

> **Workspace UI update (2026-11-27).** The explorer described in the 2026-11-26 baseline below
> has been replaced by the validated workspace UI: isolated project scopes, an entry-point/module
> explorer, Story / 1-Hop / Split / Raw views, a call-path breadcrumb and a real invoke drawer.
> Evidence: `docs/features/workspace-ui/` (GRILL, PRD-TRD, IMPL, `simulate.sh`),
> `.reports/ui-workspace-audit.md` and `.reports/ui-workspace-audit/` screenshots.
> `bash scripts/test-all.sh` prints `ALL_TESTS_OK`, `bash docs/features/workspace-ui/simulate.sh`
> prints `WORKSPACE_SIM_OK`, and `bash scripts/check-culture.sh` prints `CULTURE_OK`.
> Workspace routes are additive: `GET /api/scopes`, `GET /api/scopes/<id>/fn-graph.json`,
> `POST /api/scopes/<id>/invoke`; the legacy routes keep serving the default scope.
> Live Node invoke remains opt-in per scope and is not exercised by the simulate-only fixture;
> deep links (Scenario 13) remain deferred.

This file is the single entry point for a human who wants to know where the build
actually is. Every number and marker below is quoted from a file in this repo,
with the path and (where useful) the line. The 0.4.0 AI-setup gates were
re-run on 2026-12-03; older base and workspace sections remain historical
evidence.

Evidence sources: `README.md`, `AGENTS.md`, `.reports/goal-build-fnscope.md`
(the base and feature ledger), `.reports/goal-workspace-ui.md` (the 11
workspace-UI iterations), `docs/drift.md`,
`docs/features/fnscope-base/{GRILL.txt,PRD-TRD.md,IMPL.md,VERIFY.md}`,
`docs/features/workspace-ui/{GRILL-workspace-ui.txt,PRD-TRD-workspace-ui.md,IMPL-workspace-ui.md,VERIFY-workspace-ui.md,simulate.sh}`,
`docs/features/system-store/{GRILL-system-store.txt,PRD-TRD-system-store.md,IMPL-system-store.md,VERIFY-system-store.md}`,
`docs/features/assistant/{GRILL-assistant.txt,PRD-TRD-assistant.md,IMPL-assistant.md,VERIFY-assistant.md}`,
`docs/features/ai-settings/{GRILL-ai-settings.txt,PRD-TRD-ai-settings.md,IMPL-ai-settings.md,VERIFY-ai-settings.md}`,
`docs/features/open-stored/{GRILL-open-stored.txt,PRD-TRD-open-stored.md,IMPL-open-stored.md,VERIFY-open-stored.md}`,
`.reports/ui-workspace-audit.md`, `docs/concepts/language-adapter.md`,
`docs/contract/{adapter-api,rust-api}.md`, `docs/workflows/reviewer-process.md`,
`docs/ethics/lessons.md`, `.reports/reviews/*.md`, `.reports/ui-browser.md`,
`Cargo.toml`, `crates/fnscope-parser/src/adapter.rs`,
`crates/fnscope-core/src/scan.rs`, and a read-only
`git log --oneline -12` / `git status --short --untracked-files=all` taken in
WSL Debian while writing this file.

## TL;DR

- fnscope is built end to end in Rust: a local-first, single binary with the
  React explorer compiled into it and no account, cloud service or telemetry
  (`README.md:3-5`, `README.md:159-167`). There are seven workspace crates plus
  `ui/` (`Cargo.toml:1-9`), including `fnscope-store` for the SQLite database.
- The work spans the recorded base iterations (2026-11-25 to 2026-11-26,
  `.reports/goal-build-fnscope.md`), 11 workspace-UI iterations
  (2026-11-27, `.reports/goal-workspace-ui.md`) and the 2026-12-03 store,
  assistant and browser-AI-setup upgrades. Failures, pivots and verdicts are
  all still in the ledgers.
- **Coverage, stated precisely.** `README.md:5` and `:18` now say "13 named
  languages … across 16 file suffixes", matching the code. The four numbers
  measure different things: 13 named languages (TypeScript covers `.ts`/`.tsx`
  and JavaScript covers `.js`/`.jsx`), 16 default suffixes
  (`crates/fnscope-parser/src/adapter.rs:128-145`;
  `crates/fnscope-core/src/scan.rs:29-46`), 15 adapter instances registered
  (`adapter.rs:78-94`, with four `TypeScriptAdapter` instances and a C++
  adapter claiming both `.cpp` and `.cc`), and 13 extensions in the mixed
  polyglot *scan that actually ran* — `.ts`, `.js`, `.rs`, `.py`, `.go`,
  `.java`, `.c`, `.cpp`, `.cs`, `.kt`, `.rb`, `.php`, `.swift`
  (`.reports/goal-build-fnscope.md:389`).
- Final gate on the 0.7.0 scope-removal tree: `cargo test --workspace` ->
  **315 passed, 0 failed**, of which 176 are parser tests, 41 CLI, 50 server,
  3 store, 23 core, 12 enrich and 10 model. The base 233-test figure below is the
  2026-11-26 baseline. The 13-extension mixed scan still produced 78 functions,
  159 steps, 33 resolved calls, 38 caller edges, 23 error facts and 0 dangling
  edges (`.reports/goal-build-fnscope.md`;
  `docs/features/fnscope-base/VERIFY.md`).
- **Assistant:** a floating robot explains the selected function from a bounded
  context — selected source always, immediate callers/callees, steps, and at
  most three requested direct-neighbour sources. The model never receives the
  rest of the project graph. With no model key or endpoint the panel shows a
  setup state and the route returns 503; no answer is fabricated
  (`docs/features/assistant/`).
- **Browser AI setup:** one dialog writes `ai.json` beside the store with URL, model, key and an
  `enrichScans` flag. Saving applies the assistant immediately and the next CLI scan uses the same
  provider. `Save & test` calls `/api/ai/test`; the key is write-only from the browser
  (`docs/features/ai-settings/`). Version 0.4.0.
- **Provider diagnostics:** failures keep the provider's own message, appear in the dialog and the
  browser console, and OpenCode endpoints get the required session header and user agent.
  Enrichment URLs are normalised to one `/chat/completions` suffix. Version 0.5.1 is published.
- **Stored open:** bare `fnscope` serves every project already in the store as a scope, without a
  scan, and opens the default browser after binding. `fnscope open <path>` still scans. The server
  is owned by the process and stops with it (`docs/features/open-stored/`). A project scanned from
  `.` is named from its directory, not `.`. Version 0.5.2.
- **Assistant presentation:** replies render Markdown; only user turns have a bubble. The prompt
  asks for a direct answer under 120 words and one grounded `Follow-up:` line naming a real caller,
  callee or step. Versions 0.5.2 and 0.5.3.
- **GitHub sources:** `fnscope scan/open https://github.com/owner/repo[/tree/<ref>/<folder>]` clones
  a shallow (sparse for a folder) checkout into the app cache, scans it and labels the scope
  `owner/repo[/folder]`. A `blob` file URL maps to its containing folder. Cache refreshes on rerun;
  private repos use existing Git credentials. (`docs/features/github-source/`). Versions 0.6.0 and
  0.6.1.
- **Scope removal:** stored scope cards have a trash icon; it asks for confirmation, deletes the
  project from SQLite, refreshes the scope list and leaves source/cache files alone
  (`docs/features/scope-removal/`). Version 0.7.0.
- **Contextual assistant:** function/input/caller/step actions add removable context chips; the
  user writes the question once. The dock is closed by default, one right panel is open at a time,
  and the header/story surface is compact. Version 0.8.0.
- **Unified runners:** Node, Python, Go and Rust execute behind one bounded runner contract;
  `className`/`receiverArgs` build stateful receivers; the invoke drawer is preview-first and
  expandable; runs replay on the canvas. Version 0.9.0.
- **Container sandbox and limit mitigations:** `FNSCOPE_SANDBOX=docker` wraps every live runner
  with network none, read-only mounts, bounded tmpfs, non-root, cap-drop and CPU/memory/PID
  limits. Go runs methods with receiver state, Rust captures stdout on Windows, Windows children
  get a Job Object cap, Node maps named constructor keys, and the drawer persists drafts and
  renders real run stages. Version 0.10.0.
- **Project blueprint:** `fnscope create` / `POST /api/workspace/create` saves a freeform stack
  and an empty graph, `fnscope env` probes PATH, and `fnscope mcp` exposes the same actions over
  stdio. A running server shares `server.json`; the CLI/MCP join it, and the UI polls scopes.
  Version unreleased.
- **Release:** `v0.10.0` is published. GitHub Actions built Windows x64, macOS Intel/ARM and
  Linux x64; the Linux and Windows archive checksums were verified locally and both installed
  binaries report `fnscope 0.10.0`. `v0.9.0` remains the previous release.
- **Storage:** scans default to `%LOCALAPPDATA%\fnscope\fnscope.db` on Windows,
  `~/Library/Application Support/fnscope/fnscope.db` on macOS, and
  `$XDG_DATA_HOME/fnscope/fnscope.db` (or `~/.local/share/...`) on Linux.
  `--db` / `FNSCOPE_DB` override it. `scan --out` keeps the manifest-file
  workflow for CI. No `.fnscope` directory is created by default.
- Drift D-1 through D-12 are all `Resolved` (`docs/drift.md`). D-7 (Preview ->
  Story) and D-9…D-12 (mobile view control, CSP inline script, literal
  `\u00b7`, fixture call edge) closed on 2026-11-27 with the workspace UI. The
  eleven lessons L1–L11 are enforced by
  `scripts/check-culture.sh --self-test`, the reviewer checklist and the
  orchestrator's compile gate (`docs/ethics/lessons.md`).
- Recorded gate markers on the final workspace tree: `ALL_TESTS_OK`,
  `MANIFEST_OK: 9 functions, 8 call edges`, `SERVER_SMOKE_OK`,
  `WORKSPACE_SIM_OK`, `UI_CONTRACT_OK` (2 functions for the workspace fixture),
  `UI_CHECK_OK (59 source files)`, `CULTURE_SELFTEST_OK`, `CULTURE_OK`,
  `ENRICH_E2E_OK` and `ADAPTER_GATE_STATUS=0`
  (`docs/features/workspace-ui/VERIFY-workspace-ui.md`, `README.md`).
- Real workspace browser audit: 12 scenarios PASS/PARTIAL, 1 deferred (deep
  links), with 375/768/1440 measurements and screenshots
  (`.reports/ui-workspace-audit.md`, `.reports/ui-workspace-audit/`). The
  earlier single-scope audit (7 PASS / 1 FAIL / 1 PARTIAL, then 6 PASS / 0 FAIL)
  remains historical evidence in `.reports/ui-browser.md`.
- Committed in discrete logical batches on `main`: the workspace UI (0.1.0),
  the system store and release pipeline (0.2.0), the bounded assistant (0.3.0),
  browser AI setup (0.4.0) and stored-open (0.5.0). `v0.5.0` is tagged and
  published; the visual README and install section are current.

## What the tool does today

fnscope scans a source tree and builds a deterministic function graph:
signatures, ordered execution steps, upstream callers and downstream calls,
purity and permissions, throws, and a content hash per function
(`README.md:3-5`; `docs/features/fnscope-base/PRD-TRD.md:40-47`). Structural
truth comes from tree-sitter AST parsing; an LLM is only an optional,
hash-cached enrichment pass (`PRD-TRD.md:11-19`). The graph is served through a
local web explorer with isolated project scopes and four views — Story, 1-Hop,
Split and Raw — plus a sandbox invoke drawer and a bounded in-UI assistant
(`README.md:5`; `docs/features/workspace-ui/PRD-TRD-workspace-ui.md:21-124`;
`docs/features/assistant/PRD-TRD-assistant.md`).

The store is the default; `scan --out` is the portable-file path.

- `fnscope scan <TARGET_DIR>` validates the graph and upserts it into the local
  SQLite store; no `.fnscope` directory is created.
- `fnscope scan <TARGET_DIR> --out <DIR>` writes `fn-graph.json` (and
  `enrich-cache.json` with `--enrich`) for CI/artifacts.
- `fnscope open <TARGET_DIR>` (or a bare target) scans into the store, serves the
  UI on `127.0.0.1:4310`, and watches for file changes (`README.md`;
  `docs/contract/rust-api.md`).
- `fnscope open --workspace fnscope.workspace.json` scans each configured scope
  into the store and serves `/api/scopes`, `/api/scopes/<id>/fn-graph.json` and
  `/api/scopes/<id>/invoke`.
- `fnscope projects` lists stored projects; `fnscope forget <dir>` removes one.

The base TS/JS feature and the polyglot addendum are both marked `SHIPPED` in
`docs/features/fnscope-base/PRD-TRD.md:3` and `:221-227`. `IMPL.md:3-10` marks
the Rust addendum (J15–J18), the adapter seam (J21) and the polyglot jobs
(J30–J44) as shipped as well.

## Architecture and module boundaries

The workspace has six crates (`Cargo.toml:2-9`), each with one job:

| Crate | Owns | Evidence |
| --- | --- | --- |
| `fnscope-model` | The shared JSON schema (`FnGraph`, `FnRecord`, `Step`, `EnrichCache`, invoke types), camelCase serde renames and `FnGraph::validate` | `README.md:160`; `docs/contract/rust-api.md:7-92` |
| `fnscope-parser` | One grammar-owning adapter per language behind `LanguageAdapter`; returns only contract shapes | `README.md:161`; `crates/fnscope-parser/src/adapter.rs:27-58` |
| `fnscope-core` | File walk, ids, `ast_hash`, name-to-id edges, reverse `called_by`, manifest I/O — no language knowledge | `README.md:162`; `docs/concepts/language-adapter.md:48-65` |
| `fnscope-enrich` | Hash-cached LLM enrichment, mock/HTTP/noop backends, cache read/write | `README.md:163`; `docs/contract/rust-api.md:159-176` |
| `fnscope-server` | axum routes, `include_str!`-embedded UI assets, `/api/invoke` in simulate or node mode | `README.md:164`; `docs/contract/rust-api.md:180-201` |
| `fnscope-cli` | clap `scan` / `open`, 500 ms polling watcher, progress and errors | `README.md:165`; `docs/contract/rust-api.md:203-210` |

`ui/` is the React explorer; its built files in `ui/dist/` are embedded into
the binary at compile time, so there is no runtime Node requirement
(`README.md:166`; `docs/contract/rust-api.md:187-189`).

**The seam.** `LanguageAdapter` is six methods — `id`, `extensions`,
`discover`, `analyze`, `collect_types`, `resolve_return_fields`
(`crates/fnscope-parser/src/adapter.rs:33-58`). `Registry::with_builtin_adapters`
registers 15 adapter instances in stable order, and
`Registry::for_extension` trims a leading dot and lowercases the suffix before
picking the first claimant (`adapter.rs:64-118`). Core does one lookup per file
and calls `collect_types`, `discover`, `resolve_return_fields` and `analyze`;
ids, hashes, edges and manifest assembly are untouched. `scan_with_registry`
is the single injection seam that lets a caller supply a private registry
(`docs/contract/adapter-api.md:78-100`). The old free functions
`discover` / `analyze` / `collect_types` / `resolve_return_fields` remain as
thin delegates for compatibility (`adapter-api.md:47-61`).

There are 12 adapter module directories under
`crates/fnscope-parser/src/`: `typescript`, `rust`, `python`, `golang`, `java`,
`c_lang`, `cpp`, `csharp`, `kotlin`, `php`, `ruby`, `swift`. The four TS-family
registrations are four `TypeScriptAdapter` instances so each suffix keeps its
original grammar (TypeScript vs TSX vs JavaScript)
(`docs/contract/adapter-api.md:37-41`, `:65-69`).

`Lang` still exists in `crates/fnscope-parser/src/types.rs` only so old
callers compile; core no longer imports or matches on it
(`docs/concepts/language-adapter.md:113-117`). The rule for any new language
is: implement the trait, register it, add fixtures/tests — never edit the core
graph builder, schema, enricher or UI (`docs/concepts/language-adapter.md:67-73`,
`:103-111`).

## Language coverage (exact table)

Suffixes, modules and ids are from `crates/fnscope-parser/src/adapter.rs:128-145`
and `:78-94`. Test counts are the current `#[test]` attributes counted
read-only from source on 2026-11-26; the "shared" rows point at the same module
directory, so they must not be added up as separate tests.

| Suffix | Adapter module | Adapter `id()` | `#[test]` in module dir |
| --- | --- | --- | --- |
| `.ts` | `typescript` (`TypeScriptAdapter(Lang::TypeScript)`) | `typescript` | 2 (shared) |
| `.tsx` | `typescript` (`TypeScriptAdapter(Lang::Tsx)`) | `tsx` | 2 (shared) |
| `.js` | `typescript` (`TypeScriptAdapter(Lang::JavaScript)`) | `javascript` | 2 (shared) |
| `.jsx` | `typescript` (`TypeScriptAdapter(Lang::Jsx)`) | `jsx` | 2 (shared) |
| `.rs` | `rust` | `rust` | 2 |
| `.py` | `python` | `python` | 10 |
| `.go` | `golang` | `go` | 16 |
| `.java` | `java` | `java` | 18 |
| `.c` | `c_lang` | `c` | 12 |
| `.cpp`, `.cc` | `cpp` | `cpp` | 14 |
| `.cs` | `csharp` | `csharp` | 13 |
| `.kt` | `kotlin` | `kotlin` | 14 |
| `.rb` | `ruby` | `ruby` | 9 |
| `.php` | `php` | `php` | 16 |
| `.swift` | `swift` | `swift` | 10 |

Totals: 136 tests across the 12 module directories, plus 38 original TS/JS
tests kept byte-for-byte in the compatibility files `discover.rs` (22) and
`body.rs` (16), plus 2 registry tests in `adapter.rs` = 176 parser tests
(`.reports/reviews/J21.md:21-22`, `:65-66`). The workspace total is 233
(`.reports/goal-build-fnscope.md:389`). The independent reviews counted 11 C
tests and 9 Swift tests at review time
(`.reports/reviews/J30-J32.md:42`, `.reports/reviews/J35-J39.md:135`); current
source has 12 and 10, and F1 (the Swift count) was routed back to J39 per
iteration 36 (`.reports/goal-build-fnscope.md:341-345`).

Kotlin uses `tree-sitter-kotlin-ng 1.1`; PHP uses `tree_sitter_php::LANGUAGE_PHP`
rather than `LANGUAGE` (`Cargo.toml:37`; `.reports/reviews/J35-J39.md:120-121`).
The grammar versions pinned in `Cargo.toml:30-43` are `tree-sitter 0.25`, C
0.24.2, C# 0.24, C++ 0.23.4, Go 0.25, Java 0.23.5, JavaScript 0.25,
Kotlin-ng 1.1, PHP 0.25, Python 0.25, Ruby 0.23.1, Rust 0.24, Swift 0.7.4 and
TypeScript 0.23.

## CLI and artifacts

Exact flags from `--help` are reproduced in `README.md:31-98`.

`fnscope scan [OPTIONS] <TARGET_DIR>`:

| Flag | Meaning |
| --- | --- |
| `--out <OUT>` | write `fn-graph.json` into this directory instead of the store |
| `--db <FILE>` | use this SQLite database instead of the per-user default |
| `--enrich` | enrich using an LLM plus the local cache |
| `--model <MODEL>` | model name, defaults to the configured low-cost model |
| `--include <INCLUDE>` | include glob, repeatable |
| `--exclude <EXCLUDE>` | exclude glob, repeatable |

`fnscope open [OPTIONS] [TARGET_DIR]`:

| Flag | Meaning |
| --- | --- |
| `--port <PORT>` | default `4310` |
| `--host <HOST>` | default `127.0.0.1` |
| `--no-watch` | disable the live file watcher |
| `--invoke <INVOKE>` | `simulate` (default) or `node` |
| `--workspace <FILE>` | serve the scopes listed in a `fnscope.workspace.json` |
| `--scope <ID=PATH>` | add or override one scope; repeatable |
| `--default-scope <ID>` | pick the scope used by the compatibility routes |
| `--db <FILE>` | use this SQLite database instead of the per-user default |
| `--enrich`, `--model` | enrichment controls |

`fnscope projects [--db FILE]` lists stored projects; `fnscope forget <DIR>
[--db FILE]` removes one. `fnscope <TARGET>` is shorthand for `fnscope open
<TARGET>`, and top-level flags work in both forms (`README.md`;
`docs/contract/rust-api.md`).

Default includes are 16 globs — `**/*.ts`, `**/*.tsx`, `**/*.js`, `**/*.jsx`,
`**/*.rs`, `**/*.py`, `**/*.go`, `**/*.java`, `**/*.c`, `**/*.cpp`, `**/*.cc`,
`**/*.cs`, `**/*.kt`, `**/*.php`, `**/*.rb`, `**/*.swift`
(`crates/fnscope-core/src/scan.rs:29-46`; `README.md:49`). Default excludes are
10 globs: `node_modules`, `dist`, `**/target/**`, `**/.fnscope/**`,
`**/__pycache__/**`, the `.test.ts` / `.test.tsx` / `.spec.ts` / `.spec.tsx`
patterns and `**/.*/**` (`scan.rs:50-63`).

The default store is one SQLite database per OS user (Windows `%LOCALAPPDATA%`,
macOS `~/Library/Application Support`, Linux `$XDG_DATA_HOME` or
`~/.local/share`), overridable with `--db`/`FNSCOPE_DB`. It contains normalized
`projects`, `functions`, `parameters`, `steps`, `callers`, `errors`,
`return_fields` and `enrich_cache` tables. `fnscope scan --out <dir>` writes the
portable files instead:

- `fn-graph.json` — the full graph: functions, parameters, steps, return
  shapes, errors, call edges and source code.
- `enrich-cache.json` — LLM cache keyed by each function's `astHash` (with
  `--enrich`).

`astHash` is `sha256:<64 hex>` over source with comments and all whitespace
outside string/template literals stripped (`docs/contract/rust-api.md:152-154`;
`README.md:130`).

## Enrichment and caching

Enrichment is off by default; add `--enrich` to `scan` or `open`
(`README.md:131-141`). The first non-empty key among `OPENAI_API_KEY`,
`GEMINI_API_KEY` and `ANTHROPIC_API_KEY` is used; `FNSCOPE_LLM_BASE_URL`
points at a chat-completions endpoint (a plain `http://127.0.0.1:<port>/...`
mock is supported) and `FNSCOPE_LLM_MODEL` overrides the default model, with
`--model NAME` taking precedence (`README.md:135-139`).

Cache behaviour: key = `fn.ast_hash`. A hit overwrites description, step
titles/details and parameter defaults with zero API calls; a miss sends only
the compact AST skeleton and stores the reply under that hash
(`docs/contract/rust-api.md:169-178`; `PRD-TRD.md:140-150`). With no key,
`--enrich` warns and falls back to deterministic text with zero API calls;
`--model NAME` without a key exits with a readable error (`README.md:172`).
`NoopEnricher` is the deterministic zero-call fallback and `MockBackend` counts
calls for tests (`docs/contract/rust-api.md:163-167`).

Recorded proof: `bash scripts/enrich-e2e.sh` -> `ENRICH_E2E_OK` with 9 mock
calls on the first scan, 0 on an unchanged rescan, 0 after a formatting-only
change and a new call after a semantic edit
(`docs/features/fnscope-base/VERIFY.md:14`, `:29-30`;
`.reports/goal-build-fnscope.md:118`, `:162`).

## Invoke semantics — what is real and what is simulated

`POST /api/invoke` takes `{ fnId, args }` and returns
`{ ok, data, error, trace, durationMs }` (`docs/contract/rust-api.md:78-87`,
`:192-201`).

- **`simulate` (default)** builds one `TraceEntry` per step with
  `status: "simulated"` and `output: step.output`, plus
  `data: { simulated: true, function, inputs, expectedReturnType }`. It never
  runs project code (`README.md:174`; `docs/contract/rust-api.md:200`).
- **`node`** writes a temporary runner, imports the target TS/JS module and
  calls the named export (class methods as `Class.method`), passing the module
  path and arguments as argv rather than embedding a `file:///` URL. On any
  failure it falls back to the simulated trace and adds an `error` field; the
  request does not fail (`README.md:143-150`; `docs/contract/rust-api.md:201`;
  `.reports/goal-build-fnscope.md:92-106`).

Real execution was verified with native Node 24 selected through
`FNSCOPE_NODE`: the two tests `node_invocation_runs_a_real_export` and
`node_invocation_passes_a_scalar_parameter_by_name` pass
(`docs/features/fnscope-base/VERIFY.md:17-20`), and the browser captured
`clamp -> 10`, an 8-token array for `tokenize`, `slugify -> hello-world` and a
flat-args `roleId: doer` result, with no post-Run `simulated: true`
(`.reports/ui-browser.md:243-285`, `:287`). The default WSL `node` on PATH was
v20.20.2 and could not import `.ts`; Windows Node was v24.20.0
(`docs/drift.md:27-31`). That environment gap is D-1 and is Resolved.

**Only TypeScript/JavaScript are executed.** For Rust, Python, Go, Java, C,
C++, C#, Kotlin, Ruby, PHP and Swift there is no executor: invoking those
functions returns the deterministic simulated trace (usually with an `error`
field explaining the fallback) (`README.md:170`; `PRD-TRD.md:250-257`;
`docs/features/fnscope-base/VERIFY.md:71-77`). The `runtime` labels `universal`
and `node20` are carried data describing the recorded target environment, not
a promise that Node can run that language (`README.md:172`).

## Local server and UI

The server exposes the compatibility routes plus the additive workspace routes
(`docs/contract/rust-api.md`):

| Route | Result |
| --- | --- |
| `GET /` | `INDEX_HTML` as `text/html` |
| `GET /theme.js` | `THEME_JS` as `text/javascript` |
| `GET /app.js` | `APP_JS` as `text/javascript` |
| `GET /app.css` | `APP_CSS` as `text/css` |
| `GET /api/scopes` | scope descriptors and `defaultScope` |
| `GET /api/scopes/<id>/fn-graph.json` | that scope's validated manifest |
| `POST /api/scopes/<id>/invoke` | scoped `InvokeRequest` -> `InvokeResponse` |
| `POST /api/scopes/<id>/assistant` | scoped bounded assistant request -> answer + context summary |
| `GET /api/fn-graph.json` | default-scope manifest, `404` if missing, never panic |
| `POST /api/invoke` | default-scope invoke |
| `POST /api/assistant` | default-scope assistant; additive compatibility route |
| `GET /api/ai/settings` | effective AI URL/model/source; key masked |
| `PUT /api/ai/settings` | save browser AI setup; applies assistant immediately |
| `DELETE /api/ai/settings` | remove saved setup; env/defaults apply |
| `POST /api/ai/test` | one tiny provider request with no project source |
| `GET /api/health` | `{"ok":true,"tool":"fnscope","assistant":{"configured":bool}}` |

`router(config)` is testable without binding; `serve(config)` binds and runs.
The four UI assets are embedded with `include_str!`. The workspace explorer has
Story, 1-Hop, Split and Raw views, an entry-point/module explorer with search,
a call-path breadcrumb and an invoke drawer that labels the server's mode
honestly (`docs/features/workspace-ui/PRD-TRD-workspace-ui.md:21-124`).

Historical browser evidence below (`.reports/ui-browser.md`) describes the
retired single-scope explorer; the workspace UI evidence is
`.reports/ui-workspace-audit.md` and the screenshots under
`.reports/ui-workspace-audit/`.

Browser evidence (`.reports/ui-browser.md`) used the release binary against the
real served manifest, not the built-in demo data:

- First audit: `PASS 7, FAIL 1, PARTIAL 1 (of 9 checks)` (`:188-190`). The three
  bugs were (1) `.json` raw view omitted `tool` / `schemaVersion` /
  `generatedAt` / `rootDir`, (2) `Jump ↑` truncated the breadcrumb and removed
  `Back`, (3) the sandbox arg contract mismatched for object and scalar
  parameters (`:180-186`).
- Targeted re-audit on a fresh binary: `PASS 6, FAIL 0` for R1–R3d (`:289-290`).
  Real metadata appeared in `.json`, `Back` survived `Jump ↑`, and the default
  invoke sent a repaired nested `input` object (`:198-263`).
- Minor observations left in the audit: duplicate breadcrumb nodes after
  `Jump ↑` then `Back` (cosmetic), an empty `"trace":{}` in Node-mode responses,
  and a pre-Run `simulated: true` placeholder that is not an invoke response
  (`:292-295`). Iteration 14 subsequently merged the deterministic trace into
  Node-mode responses (`.reports/goal-build-fnscope.md:157-163`); no later
  browser capture of the trace field is recorded in the repo.

## Verification evidence (exact commands and markers)

All rows are recorded results quoted from the named files. None of these
commands was re-run for this status file.

| What was checked | Command | Marker / result | Source |
| --- | --- | --- | --- |
| Formatting | `cargo fmt --all -- --check` | `FMT_STATUS=0` | `docs/features/fnscope-base/VERIFY.md:12` |
| Workspace tests (base, with native Node 24) | `cargo test --workspace`, `FNSCOPE_NODE` set | `CARGO_TEST_STATUS=0`; 72 tests, 0 failures | `VERIFY.md:11`, `:17-20` |
| Workspace tests (final polyglot gate) | `cargo test --workspace` | `ADAPTER_GATE_STATUS=0`; 233 tests (parser 176) | `.reports/goal-build-fnscope.md:387-389`; `VERIFY.md:59` |
| Full repo gate | `bash scripts/test-all.sh` | `ALL_TESTS_OK`; `MANIFEST_OK: 9 functions, 8 call edges`; `SERVER_SMOKE_OK`; `OPEN_STORED_SMOKE_OK` | `docs/features/workspace-ui/VERIFY-workspace-ui.md`; `README.md` |
| Workspace simulation | `bash docs/features/workspace-ui/simulate.sh` | `WORKSPACE_SIM_OK`; `UI_CONTRACT_OK (2 functions)` | `docs/features/workspace-ui/VERIFY-workspace-ui.md` |
| Workspace tests | `cargo test --workspace` | 278 passed, 0 failed (parser 176, CLI 30, server 27, store 3) | 0.2.0 tree |
| Workspace tests (assistant) | `cargo test --workspace` | 287 passed, 0 failed (server 36) | `VERIFY-assistant.md` |
| Workspace tests (AI setup) | `cargo test --workspace` | 296 passed, 0 failed (server 45) | `VERIFY-ai-settings.md` |
| Workspace tests (stored open) | `cargo test --workspace` | 299 passed, 0 failed (CLI 33, server 45) | `VERIFY-open-stored.md` |
| Workspace tests (0.5.2) | `cargo test --workspace` | 306 passed, 0 failed (CLI 35, server 48) | `VERIFY-assistant.md`; `VERIFY-open-stored.md` |
| Workspace tests (0.5.3) | `cargo test --workspace` | 307 passed, 0 failed (CLI 35, server 49) | `VERIFY-assistant.md` |
| Workspace tests (0.6.0) | `cargo test --workspace` | 313 passed, 0 failed (CLI 41) | `VERIFY-github-source.md` |
| Workspace tests (0.6.3) | `cargo test --workspace` | 314 passed, 0 failed (enrich 12) | `VERIFY-github-source.md` |
| Workspace tests (0.7.0) | `cargo test --workspace` | 315 passed, 0 failed (server 50) | `VERIFY-scope-removal.md` |
| Workspace tests (0.9.0) | `cargo test --workspace` | **356 passed, 0 failed** (server 90) | `VERIFY-unified-runners.md` |
| Workspace tests (0.10.0) | `cargo test --workspace` | **369 passed, 0 failed** (server 102, store 4) | `VERIFY-unified-runners.md`; `docs/drift.md` D-15 |
| Workspace tests (node view) | `cargo test --workspace` | **370 passed, 0 failed** (server 102, store 4) | `VERIFY-node-view.md` |
| Workspace tests (Tauri wrapper) | `cargo test --workspace` | **372 passed, 0 failed** (server 104, store 4) | `VERIFY-tauri-desktop.md` |
| Tauri config / workflows | `tauri info`; `actionlint` | config parses; CI/desktop/release YAML clean | `VERIFY-tauri-desktop.md` |
| Desktop workflow | GitHub Actions `Desktop` run `47930104702` | Linux deb/AppImage, Windows MSI/NSIS and both macOS DMGs built; publish correctly skipped for manual dispatch | `VERIFY-tauri-desktop.md` |
| Tauri local compile (Linux) | `cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml` | blocked locally: WebKitGTK 4.1 absent; CI installs it | `VERIFY-tauri-desktop.md` |
| Tauri Windows target | `CARGO_BUILD_JOBS=1 CARGO_PROFILE_DEV_DEBUG=0 cargo check ... --target x86_64-pc-windows-gnu` | **green**; full crate compiled | `VERIFY-tauri-desktop.md` |
| Full gate (node view) | `bash scripts/test-all.sh` | `ALL_TESTS_OK`; release build + both smokes green | `VERIFY-node-view.md` |
| Node view browser | rebuilt server on `sample_app` | 5 blocks / 4 edges; full-height canvas 963×695; cards 212×68; wheel 72%→113%, Fit 72%; focusable scrollable hover popover with zero card overlaps and 3–69px from its card; Story button and leaf double-click both open Story | `VERIFY-node-view.md` |
| Node view refinement UI | `npm --prefix ui test` | **16 passed** (fit/zoom + leaf/kind helpers); `UI_CHECK_OK (69 source files)` | `VERIFY-node-view.md` |
| JSON explorer UI | `npm --prefix ui test` | **14 passed**; `UI_CHECK_OK (69 source files)` | `VERIFY-workspace-ui.md`; `VERIFY-node-view.md` |
| Container sandbox (Python) | `FNSCOPE_SANDBOX=docker cargo test -p fnscope-server runner::python -- --test-threads=1` | **17 passed**, including network/read-only probes | `VERIFY-container-sandbox.md` |
| Container sandbox (Node) | `FNSCOPE_SANDBOX=docker cargo test -p fnscope-server runner::node -- --test-threads=1` | **8 passed** | `VERIFY-container-sandbox.md` |
| Container sandbox (Go) | `FNSCOPE_SANDBOX=docker cargo test -p fnscope-server runner::go -- --test-threads=1` | **10 passed** | `VERIFY-container-sandbox.md` |
| Container sandbox (Rust) | `FNSCOPE_SANDBOX=docker cargo test -p fnscope-server runner::rust -- --test-threads=1` | **8 passed** | `VERIFY-container-sandbox.md` |
| Windows cross-check | `cargo check -p fnscope-server --target x86_64-pc-windows-gnu` | finished green; Job Object and stdout FFI compile | `docs/drift.md` D-15 |
| Invoke stream | `workspace::tests::invoke_stream_emits_stages_then_the_response` | NDJSON `loading` -> `done` with the response | `VERIFY-workspace-ui.md` |
| Scope removal | Chrome + two-project temp store | trash icon, remove alpha, API left beta, no console errors | `VERIFY-scope-removal.md` |
| Scope modal | Chrome + `ConfirmDialog` | no browser confirm; in-app modal removes the card | `VERIFY-scope-removal.md` |
| GitHub source URL | real public repo and folder URL | 1377 functions (repo), 47 functions (folder); labels `spanexx/fnscope-` and `spanexx/fnscope-/crates/fnscope-cli` | `VERIFY-github-source.md` |
| GitHub file URL | `spanexx/meridian` blob URL | 5 functions; label `spanexx/meridian/frontend/src/app/shell` | `VERIFY-github-source.md` |
| GitHub progress | pseudo-terminal clone and scan | stage lines plus `cloning... Ns`; no silent gap | `VERIFY-github-source.md` |
| GitHub source safety | parser + local clone/refresh tests | traversal/blob/host rejected; clone refreshed to a new commit | `VERIFY-github-source.md` |
| Assistant presentation | Chrome DOM audit with Markdown mock | `<strong>/<code>/<ol>/<ul>` rendered; assistant turn transparent, 0 border, 0 radius; no raw `**` | `VERIFY-assistant.md` |
| Open-stored smoke | `bash scripts/open-stored-smoke.sh` | `OPEN_STORED_SMOKE_OK`; two scopes and both graphs | `VERIFY-open-stored.md` |
| Browser launch | pseudo-terminal + fake `xdg-open` | `http://127.0.0.1:4317`; port free after stop | `VERIFY-open-stored.md` |
| Store end to end | real `scan`/`open`/`projects`/`forget` with a temp DB | `STORE_E2E_OK`; no project `.fnscope` | `VERIFY-system-store.md` |
| Browser AI setup | Chrome CDP + local OpenAI-compatible mock | saved URL/model, `Save & test` connected, assistant setup gone, 351px mobile dialog, key never returned | `VERIFY-ai-settings.md` |
| Browser AI scan enrichment | `fnscope scan` with saved `enrichScans:true`, no `--enrich` | 9 misses, 9 API calls; request model `mock-ai` | `VERIFY-ai-settings.md` |
| Assistant browser audit | real release binary + Chrome CDP; no-key and local-mock runs | setup state, 380/343px panel, one-hop chip, context disclosure; no console errors | `VERIFY-assistant.md` |
| Release `v0.3.0` | GitHub Actions Release run `47028692955` | four archives + `SHA256SUMS`; all jobs green | GitHub |
| Release `v0.4.0` | GitHub Actions Release run `47039733821` | four archives + `SHA256SUMS`; all jobs green | GitHub |
| Release `v0.5.0` | GitHub Actions Release run `47058339526` | four archives + `SHA256SUMS`; all jobs green | GitHub |
| Release `v0.5.1` | GitHub Actions Release run `47065917637` | four archives + `SHA256SUMS`; all jobs green | GitHub |
| Release `v0.5.2` | GitHub Actions Release run `47074131025` | four archives + `SHA256SUMS`; all jobs green | GitHub |
| Release `v0.5.3` | GitHub Actions Release run `47076588902` | four archives + `SHA256SUMS`; all jobs green | GitHub |
| Release `v0.6.0` | GitHub Actions Release run `47354157971` | four archives + `SHA256SUMS`; all jobs green | GitHub |
| Release `v0.6.1` | GitHub Actions Release run `47392181653` | four archives + `SHA256SUMS`; all jobs green | GitHub |
| Release `v0.6.2` | GitHub Actions Release run `47402427603` | four archives + `SHA256SUMS`; all jobs green | GitHub |
| Release `v0.6.3` | GitHub Actions Release run `47560615034` | four archives + `SHA256SUMS`; all jobs green | GitHub |
| Release `v0.7.0` | GitHub Actions Release run `47563672026` | four archives + `SHA256SUMS`; all jobs green | GitHub |
| Release `v0.7.1` | GitHub Actions Release run `47565988913` | four archives + `SHA256SUMS`; all jobs green | GitHub |
| Release `v0.8.0` | GitHub Actions Release run `47695144885` | four archives + `SHA256SUMS`; all jobs green | GitHub |
| Release `v0.9.0` | GitHub Actions Release run `47739150676` | four archives + `SHA256SUMS`; all jobs green | GitHub |
| Release `v0.10.0` | GitHub Actions Release run `47748959972` | four archives + `SHA256SUMS`; all jobs green | GitHub |
| Release `v0.11.0` | GitHub Actions Release run `47770185822` | four archives + `SHA256SUMS`; all jobs green | GitHub |
| Release `v0.11.1` | GitHub Actions Release run `47770990292` | four archives + `SHA256SUMS`; all jobs green | GitHub |
| Release install (0.11.1) | downloaded Linux and Windows archives; `sha256sum -c` / `Get-FileHash` | `CHECKSUM_OK`; both binaries report `fnscope 0.11.1` | release verification, 2026-12-07 |
| Release install (0.10.0) | downloaded Linux and Windows archives; `sha256sum -c` / `Get-FileHash` | `CHECKSUM_OK`; both binaries report `fnscope 0.10.0` | release verification, 2026-12-07 |
| Release install (0.9.0) | downloaded Linux and Windows archives; `sha256sum -c` / `Get-FileHash` | `CHECKSUM_OK`; both binaries report `fnscope 0.9.0` | release verification, 2026-12-07 |
| Release install (0.8.0) | downloaded Linux and Windows archives; `sha256sum -c` / `Get-FileHash` | `CHECKSUM_OK`; both binaries report `fnscope 0.8.0` | release verification, 2026-12-06 |
| OpenCode diagnostics | browser + `/api/ai/test` against the real provider | provider `400` message shown in the dialog and logged; Go model returns `OK` | `VERIFY-ai-settings.md` |
| Installed stored open | installed Linux and Windows binaries, no target | `project-1` beta, `project-2` alpha, both available | release verification, 2026-12-03 |
| Installed AI settings | `GET/PUT/DELETE /api/ai/settings` on the installed Linux binary | defaults -> saved (`apiKeySet:true`) -> defaults; no key in the response | release verification, 2026-12-03 |
| UI source / dist | `node ui/scripts/check-ui.mjs` | `UI_CHECK_OK (65 source files)` | final HEAD |
| UI helper tests | `npm --prefix ui test` | 10 pass, 0 fail | final HEAD |
| Workspace browser audit | in-app browser + headless Chrome CDP | 12 PASS/PARTIAL, deep links deferred; 375/768/1440 no overflow | `.reports/ui-workspace-audit.md` |
| Enrichment end to end | `bash scripts/enrich-e2e.sh` | `ENRICH_E2E_OK`: 9 first-run calls, 0 unchanged, 0 formatting-only, new call on semantic change | `VERIFY.md:14`; `README.md:156` |
| Culture gate | `bash scripts/check-culture.sh --self-test` then `bash scripts/check-culture.sh` | `CULTURE_SELFTEST_OK`, then eight `[PASS]` lines and `CULTURE_OK` | `.reports/goal-build-fnscope.md:224` |
| Culture gate (final) | `bash scripts/check-culture.sh` | `CULTURE_OK` | `.reports/goal-build-fnscope.md:389`; `VERIFY.md:62` |
| 13-extension mixed scan | real scan of the polyglot fixture | 78 functions, 159 steps, 33 resolved calls, 38 caller edges, 23 error facts, 0 dangling | `.reports/goal-build-fnscope.md:389`; `VERIFY.md:60` |
| Real UI in a browser | release binary served on localhost; audit in `.reports/ui-browser.md` | first 7 PASS / 1 FAIL / 1 PARTIAL, 3 bugs; re-audit 6 PASS / 0 FAIL | `.reports/ui-browser.md:188-190`, `:289-290` |
| Drift closure | `docs/drift.md` | D-1 through D-12 `Resolved` | `docs/drift.md` |
| This file's line endings | `tr -cd '\r' < docs/STATUS.md \| wc -c` | `CR_COUNT=0` (checked 2026-11-26 with a single-quoted script) | this document |

Intermediate gate failures are also recorded, not hidden: `CARGO_CHECK_STATUS=101`
with 7 errors (iteration 3), `ADAPTER_GATE_STATUS=101` at iterations 23, 27,
28, 33, 34, 37, 38, 39, 40 and 41, and `RUST_GATE_STATUS=101` at iteration 18.
The final green at iteration 42 is the current verdict
(`.reports/goal-build-fnscope.md:68-74`, `:198-204`, `:238-245`, `:270-293`,
`:317-385`, `:387-393`).

## Commits so far (from git log)

The branch has 44 commits over `main` at `69998d2` (`docs:`). The base build's
first nine commits are history; the workspace-UI wave on top is listed after
them. The latest code commit is `cefc072`; this status refresh sits on top of
it.

Base history (2026-11-25/26), quoted from the base ledger:

```text
d6b02cf feat:
5408cad feat:
01062af feat:
a6f5cde refactor:
ec2e8b0 docs:
a961c53 feat:
fa5419e docs:
ff793af docs:
8835585 initial commit
```

Workspace-UI wave (2026-11-27), newest first:

```text
cefc072 docs(workspace-ui): record the final integration review
8eb6a11 fix(ui): let Escape close only the mobile view menu
89a858e docs(workspace-ui): record the audit, verify and drift closure
8c4f1d4 test(cli): prove two-scope call edges stay isolated
d3cf48a fix(ui): keep palette bootstrap in the CSP and finish mobile polish
7f8e057 fix(cli): waive test-only absolute path
47f22ca feat(ui): wire explorer, views and drawer into the shell
f6dcb08 feat(cli): add workspace scope configuration
c4f97f4 feat(ui): add invoke drawer with real trace
f2c0bb0 fix(ui): remove duplicate callee parentheses
8cdff1c feat(ui): add story, 1-hop, split and raw views
a893f92 feat(ui): add entry-point and module explorer
19a089c chore(guardrails): cover scope routes and waive test path
86f9a09 fix(server): kill timed-out node process tree
b0334ae feat(server): add workspace scope registry and scoped routes
...
```

The working tree is clean. Unlike the 2026-11-26 baseline, there is no
uncommitted docs batch; the human PR/merge gate is the only remaining step.

| Commit | Date | Shortstat | What the batch added |
| --- | --- | --- | --- |
| `8835585` | 2026-11-25 | 2 files, +2053 | Initial spec and UI contract: `fnscope_architecture_agent_build_spec.md` (234 lines) and `fnscope_ui.tsx` (1819 lines) — from the `git show --stat` output for `8835585` |
| `ff793af` | 2026-11-26 | 17 files, +1810 | Recorded the verified base build and the Rust addendum plan (ledger iteration 17) |
| `fa5419e` | 2026-11-26 | 15 files, +1032 / -209 | Turned build mistakes into enforceable ethics/concepts/workflows (J19); iteration 17 cites `4c26063` for this batch, but that hash is absent from current history |
| `a961c53` | 2026-11-26 | 62 files, +15238 | Engine, CLI, server, embedded UI and Rust backend (J01–J18); ledger iteration 20 |
| `ec2e8b0` | 2026-11-26 | 13 files, +817 / -216 | Enforced the reviewed-workflow culture and proved the culture gate (J20); iteration 21 |
| `a6f5cde` | 2026-11-26 | 21 files, +4264 / -2266 | Pluggable language-adapter registry and `scan_with_registry` (J21/J22); iteration 24 |
| `01062af` | 2026-11-26 | 29 files, +4184 / -38 | Python and Go adapters, registration and fixes (J23/J24/J26/J27); iteration 30 |
| `5408cad` | 2026-11-26 | 26 files, +6568 / -6 | Java, C and C++ adapters (J30–J34); iteration 35 |
| `d6b02cf` | 2026-11-26 | 39 files, +11404 / -1 | Kotlin, C#, Ruby, PHP and Swift adapters, Kotlin grammar replacement and registration (J35–J43); iteration 42 |

Two honest notes about this history. First, the actual commit subjects are only
the conventional prefixes (`feat:`, `docs:`, `refactor:`); the fuller subjects
in `.reports/goal-build-fnscope.md` describe the batches, not the git subject
lines. Second, the **base** history has eight conventional commits after the
initial commit, not six, and the ledger's `4c26063` is no longer present — the
culture batch now appears as `fa5419e`. The workspace-UI wave uses descriptive
subjects and is listed separately above.

The base table above describes the 2026-11-26 history; its commit subjects are
minimal because the descriptive subjects live in the base ledger. The
workspace-UI wave uses descriptive conventional subjects and is fully committed.
`git status --short --untracked-files=all` is empty on this status refresh.

## Decisions and drift (D-1..D-12, L1..L11 summary)

Founding decisions, all made under delegated authority ("ask me no questions
make all decisions yourself") and recorded at `.reports/goal-build-fnscope.md:19-25`:

- **D1** Rust instead of Node/TypeScript; tree-sitter replaces the spec's
  ts-morph.
- **D2** Build lane is WSL Debian (Rust 1.99.1, gcc 14.2.0); Windows is the same
  files at the WSL mount.
- **D3** UI stays React, compiled at build time and embedded in the binary.
- **D4** Real functions via Node runner when available, else a deterministic
  simulated trace.
- **D5** Watcher polls a directory fingerprint every 500 ms instead of using a
  native watcher crate.

Drift entries (all `Resolved`; full text and `Verified by:` notes in
`docs/drift.md`):

| ID | Gap | Resolution evidence (short) |
| --- | --- | --- |
| D-1 | Fixture needs Node 24 type stripping; WSL PATH had Node v20.20.2 while Windows had v24.20.0 | `FNSCOPE_NODE` override plus a version-aware test skip; native Node 24 verified with two real-invoke tests and the browser audit (`drift.md:27-31`) |
| D-2 | `evaluate-grammar-role.returns.fields == []` because discovery resolved aliases only in the same file | Project-wide type index in core; real scan now shows `roleId`, `label`, `confidence`, `intuition` from `src/types.ts` (`drift.md:33-37`) |
| D-3 | Ledger's `CR_COUNT=0` was a false green from `$"\r"` (literal backslash-r) while six ethics files still had CR bytes | Corrected with `grep -rlU $'\r' … \| wc -l` and `sed -i 's/\r$//'`; then `tr -cd '\r' … \| wc -c` = 0 for all ten files (`drift.md:39-43`) |
| D-4 | A CR-normalization command treated `\r$` as a literal trailing `r`, truncating identifiers; `rustfmt --check` and a reviewer PASS were both false | Re-merged 13 files with `cp` only, 0 CR bytes, `ADAPTER_GATE_STATUS=0` with 101 tests, and a documented re-review PASS (`drift.md:45-49`; `.reports/reviews/J21.md:38-79`) |
| D-5 | Go adapter doc mapped `short_var_declaration` to Transform even when the initializer calls a function | `step_kind()` returns Call when `has_call()` is true, doc corrected, gate green at 127 tests (`drift.md:51-55`) |
| D-6 | `tree-sitter-kotlin` 0.3.8 pins tree-sitter <0.23 and cannot coexist with workspace 0.25 under `links = "tree-sitter"`, despite a sound pointer bridge | Replaced with `tree-sitter-kotlin-ng 1.1`, removed all unsafe bridge code, 14 Kotlin tests preserved, 233-test gate green (`drift.md:57-61`) |
| D-7 | README/base PRD promised a Preview view; the validated design calls the primary view Story | Story rendered and audited; README, base PRD and Rust PRD renamed; dead `FunctionExplorer.tsx` removed (`drift.md`) |
| D-8 | Server comment promised graph validation before serving | `FnGraph::validate()` called before serving; corrupt-manifest test proves the 500 + `available:false` behavior |
| D-9 | PRD requires the view switcher to stay reachable at narrow widths | Compact mobile view menu below 640px; CDP measured all header controls inside 375px with no overflow |
| D-10 | `script-src 'self'` forbade the inline palette bootstrap | External `/theme.js` served from an embedded asset; console clean, theme still persists |
| D-11 | `\u00b7` in JSX text rendered literally in two components | Both use `{'\u00b7'}`; browser footer and scope card read correctly |
| D-12 | Fixture claimed a call edge the TypeScript parser never records for `return` statements | Fixtures call the helper in a declaration; `shared_call_edge_stays_inside_its_scope` and `WORKSPACE_SIM_OK` prove it |

Lessons L1–L11, one line each from `docs/ethics/lessons.md:13-27`:

- **L1** Iteration 3 — seven compiler errors from parallel writes; bound write windows and follow with a compile window; agents never run cargo while peers write.
- **L2** Iterations 4/5/11 — three bad assertions and one missing field; triage CODE vs TEST against the locked contract before editing.
- **L3** Iterations 6–8 — WSL/Windows Node path translation; use shared reachable paths, argv instead of embedded strings, and a native runtime.
- **L4** Iteration 10 — sandbox arg contract mismatch; audit the payload at every boundary with captured requests.
- **L5** Iteration 10 — breadcrumb and `.json` view passed source review but failed the browser; rendered behavior needs a real browser check.
- **L6** Iteration 13 — a drift status cell said `Open` while its note said `Resolved`; machine-readable status fields are the gate.
- **L7** Iteration 12 — a concern was raised after the fix landed; verify against current code and cite the line before escalating.
- **L8** Iterations 13–14 — empty `trace` in Node responses; a response field the UI renders is part of the API contract.
- **L9** Iteration 16 — polyglot expansion; a new language is a plugin, not a branch in the graph builder.
- **L10** Iteration 17 — `CR_COUNT=0` from `$"\r"`, a false green; prove a check against known positive and negative controls, and put byte checks in a script.
- **L11** Iteration 23 — `ALL_OWNED_RS_FMT_OK` from `rustfmt --check`, then 12 `E0425` errors; a format check is not a correctness check, and byte normalization must use `tr -d '\r'`, never `sed 's/\r$//'`.

The loop that enforces these is `docs/workflows/reviewer-process.md`: every
implementation brief names owned paths, carries the verbatim independent-review
notice and the 12-item checklist, and forbids cargo and commits. Reviewers write
`.reports/reviews/<job>.md` with PASS or FAIL and do not run gates
(`reviewer-process.md:26-56`, `:66-97`). A false PASS is kept as evidence, not
deleted (`:89-97`).

Independent review reports present: `.reports/reviews/J21.md` (false PASS, then
re-review PASS with 0 findings), `J23-J24.md` (FAIL, 10 findings, Go clean),
`J30-J32.md` (PASS, 0 findings), `J35-J39.md` (FAIL, 3 findings; Kotlin pointer
bridge judged sound), and `lang-batch-triage.md` (CODE 7, TEST 1, BOTH 1).

## Known limits and honest caveats

- **Store limits.** One database per OS user; Windows and WSL are separate unless
  `FNSCOPE_DB` points both at one file, which is not recommended over `/mnt/c`. No
  scan history, pruning policy or cloud sync yet. Graph loading is N+1 by child
  table; fine at current sizes, a future optimization.
- **Workspace UI limits.** IBM Plex fonts are not bundled yet, so the UI falls
  back to system fonts while staying fully offline (no CDN). Deep links
  (`#/scope/<id>/fn/<fnId>/<view>`) are deferred by PRD Scenario 13. The
  two-scope fixture is simulate-only, so live Node invoke is covered by server
  tests and the earlier single-scope audit, not by the workspace browser audit.
  A zero-function scope was not produced for a screenshot; the shared empty
  state is source-reviewed. The caller-jump breadcrumb keeps the validated
  prototype behavior (prepend the caller, last crumb stays the previous
  function).
- **Assistant limits.** It is off until an OpenAI-compatible endpoint is
  configured, and it only sees the selected function plus direct neighbours.
  Project-wide questions that need unrelated files are outside its context by
  design. No real cloud model key was available during verification; the HTTP
  path was exercised with a local mock, and the no-key UI state is covered by
  the browser audit (`docs/features/assistant/VERIFY-assistant.md`).
- **AI setup limits.** One per-user provider record, not per scope and not
  multiple profiles. The saved `ai.json` is plaintext local user data (owner-only
  on Unix); the browser never reads the key back. Scan enrichment applies to the
  next `scan`/`open`, not to already-scanned graphs.
- **Only TS/JS are executed.** `--invoke node` is a TypeScript/JavaScript
  runner. The other languages are inspected and navigated but invoking one
  returns the simulated trace (`README.md:170`; `PRD-TRD.md:250-257`).
- **Node invocation is best effort.** An incompatible Node falls back to a
  simulated trace with an `error` field instead of failing the request
  (`README.md:150`, `:143`).
- **Constructors are listed as functions** alongside regular methods
  (`README.md:174`; `docs/features/fnscope-base/VERIFY.md:78-80`).
- **Cross-file type resolution is best effort.** Return fields are unpacked
  only from aliases, interfaces, structs and enums declared inside the scanned
  set; imported or external types fall back to their written names
  (`README.md:173`; `VERIFY.md:81-84`).
- **Kotlin uses `tree-sitter-kotlin-ng`**, not the older `tree-sitter-kotlin`
  that pins an incompatible tree-sitter (`README.md:171`; `drift.md:57-61`).
  The Swift (0.7.4), PHP (0.25) and Kotlin-ng (1.1) grammar crates are older
  pins but were compiled and tested in the final gate (`Cargo.toml:37-42`;
  `.reports/goal-build-fnscope.md:387-389`).
- **Runtime labels are data, not executors.** `universal` and `node20` are
  recorded environment labels for every language (`README.md:172`).
- **Counting conventions, not a discrepancy.** `README.md:5` and `:18` now state
  16 default suffixes, agreeing with `scan.rs:29-46` and `adapter.rs:128-145`;
  the old "15 file suffixes (plus `.cc` …)" wording is gone. The figures still
  refer to different things: 13 named languages (TypeScript and JavaScript each
  cover two suffixes), 16 suffixes, 15 registered adapter instances, and 13
  extensions in the mixed scan that actually ran. No `docs/drift.md` entry was
  needed because the README and the code now agree.
- **Commit subjects are minimal.** `git log --oneline` shows only `feat:` /
  `docs:` / `refactor:`; the descriptive subjects live in the ledger.
- **No pending commit after the release notes.** The 0.6.0 feature and docs are
  committed on `main`; the tree is clean after this status refresh.
- **Gate results on this HEAD were re-run**, not only quoted: 315 workspace
  tests, `ALL_TESTS_OK`, `OPEN_STORED_SMOKE_OK`, `UI_CHECK_OK (59 source files)`,
  `WORKSPACE_SIM_OK` and `CULTURE_OK`. Older rows in the table above remain
  quoted base evidence.
- **Browser evidence is current for the workspace UI.** The trace field is
  covered by the 2026-11-27 audit (simulate run with a real trace and duration);
  the older empty-`trace` observation remains historical.

## What remains / next steps

1. **0.11.1 is published from `main`.** It carries the Node view, explicit input/trace IDs, the
   row JSON explorer, full-height zoom/pan canvas, compact cards, focusable hover details and the
   near-card placement fix. `v0.11.0` was the initial feature release; `v0.11.1` is the hover
   patch. Release runs `47770185822` / `47770990292` are green and both installed binaries report
   `fnscope 0.11.1`. `v0.10.0` remains the previous line.
2. **Container sandbox is opt-in.** `FNSCOPE_SANDBOX=docker` wraps every live runner with network
   none, read-only mounts, tmpfs, non-root, cap-drop and CPU/memory/PID limits.
   `scripts/sandbox-images.sh` prepares the four images. Default `off` keeps the process lane;
   Docker shares the host kernel, so this is not VM-grade isolation.
3. **Tauri desktop wrapper is on `feature/tauri-desktop`.** It uses the same server/UI with an
   ephemeral loopback port. Installers are built by `desktop.yml` on tags/manual dispatch; the
   CLI release remains the primary browser binary. Signing is still deferred.
4. **Use bare `fnscope`.** Scan a project once with `fnscope scan <path>`, then run `fnscope` with
   no target to open every stored project. Add a target when you want to scan and serve just that
   directory. Press Ctrl-C to stop the private server.
5. **Use the browser AI dialog.** Open **AI setup** in the top bar, enter the URL, model and key,
   then **Save & test**. Tick **Use AI for scan enrichment** if the next scan should enrich
   automatically. With no provider, the assistant still shows the setup state.
6. Optional polish: bundle IBM Plex (OFL) as local WOFF2 assets and record the
   built-size/offline check; add a simulate/live two-scope fixture pair.
5. Optional Scenario 13: hash deep links (`#/scope/<id>/fn/<fnId>/<view>`) with
   browser Back, only if the core stays green.
6. Optional capability work: add another adapter by implementing
   `LanguageAdapter`, registering it and adding fixtures/tests; no core/UI
   changes (`docs/concepts/language-adapter.md`,
   `docs/contract/adapter-api.md`).
7. Store follow-ups: a pruning/history command, a schema migration path beyond
   `meta.schema_version`, and batched graph loading if very large projects make
   the N+1 child queries visible.

## How to run it yourself

From the repository root in WSL Debian (build in WSL; the built binary can also
be run from PowerShell):

```bash
cargo build --release -p fnscope
./target/release/fnscope scan ./tests/fixtures/sample_app/src
./target/release/fnscope ./tests/fixtures/sample_app/src
./target/release/fnscope ./tests/fixtures/rust_app/src
./target/release/fnscope open --workspace tests/fixtures/workspace/fnscope.workspace.json
```

Then open <http://localhost:4310> and press Ctrl-C to stop the server. The
second and third commands are the bare-target form of `open`: scan once, serve
the UI and watch for changes. The fourth serves the two-scope Alpha/Beta
fixture so the scope switcher and the scoped invoke routes are visible
(`README.md`).

From PowerShell, the same steps are (`cargo` is not on the Windows PATH here):

```powershell
wsl.exe -d Debian --exec bash -lc 'cargo build --release -p fnscope'
.\target\release\fnscope.exe scan .\tests\fixtures\sample_app\src
.\target\release\fnscope.exe .\tests\fixtures\sample_app\src
.\target\release\fnscope.exe .\tests\fixtures\rust_app\src
```

(`README.md:20-29`)

For real TS/JS invocation rather than the simulated trace, set `FNSCOPE_NODE`
to a Node 24 executable and serve with `--invoke node`
(`README.md:143-150`; `docs/drift.md:29-31`).

Verification harnesses, run in WSL and not while agents are writing crate
files (`README.md:151-158`):

```bash
bash scripts/test-all.sh
bash scripts/enrich-e2e.sh
bash scripts/check-culture.sh --self-test
bash scripts/check-culture.sh
```

> **Live Operator HUD and 50K session memory (2026-12-10, unreleased).** The assistant gains a persisted floating Live Operator HUD that shares the drawer runtime, draggable/clamped placement, clean floating replies and the same consent chips. Every turn is archived per scope in additive store schema 8 with monotonic m<N> ids; the prompt is built in cache order (2K static + 3K culture / 20K hot / 15K recall / dynamic tail) under 16K/50K/100K ceilings, with deterministic Memory Hints and an internal two-round session.recall. The drawer hydrates on reload, restores pending confirmations, offers @m<N> insertion, Clear Working Focus and session settings; the HUD + opens the drawer at the active turn. Evidence: 578 Rust tests, 113 UI tests, UI_CHECK_OK (136), CULTURE_OK, browser hydration/consent/@m/settings/reset with zero console errors. Stack #28, PRs #23-#27. No version bump.

> **Assistant project action and HUD handoff (2026-12-10, 0.15.1).** The assistant can open the New Project dialog with a prefilled stack through the first-class ui.newProject action; it no longer has to scaffold a sibling through the terminal. The floating Live Operator hides while the full assistant drawer is open without turning the preference off, and returns as a collapsed icon when the drawer closes. Evidence: 579 Rust tests, 114 UI tests, UI_CHECK_OK (136), CULTURE_OK, browser project prefill and HUD handoff with zero console errors.

> **Assistant project action and UI redesign (2026-12-10, 0.16.0).** The assistant gains a first-class `ui.newProject` action that opens the New Project dialog with a prefilled stack, and the floating Live Operator now hides behind the full drawer without changing its preference. The AI settings modal, composer and drawer were redesigned around a single header/status pill, two-column provider layout, segmented memory controls, a unified auto-growing composer and an editorial message thread with slim action rows. Evidence: 579 Rust tests, 117 UI tests, `UI_CHECK_OK (138)`, `CULTURE_OK`, graphite browser walk of the modal, hydrated thread, done chip, pending approval and composer with zero console errors.

> **Supplied assistant / Live Operator mark (2026-12-10, 0.16.1).** The generic bot glyph is replaced by the supplied route-and-node mark across the top bar, assistant drawer and message headers, AI Settings header and floating HUD. The uploaded raster was background-keyed to a transparent PNG (no black square). Evidence: 117 UI tests, `UI_CHECK_OK (139)`, `CULTURE_OK`, graphite and paper browser checks at 12-18px with zero console errors.

> **Assistant context, identity and sealed Execution Scopes (2026-12-11, 0.16.2).** User turns now persist and render only the typed text; mention focus and Active context ride in hidden `activeContext` / `focus` request fields and the prompt tail, and legacy archives are sanitized on hydrate. The drawer drops the `fnscope assistant` header and the per-reply `Assistant` label, and every tool batch becomes a numbered `Execution Scope` (`#sN`) above the reply with step rows and a `Scope sealed · Exited` footer once all steps settle. Evidence: 581 Rust workspace tests, 119 UI tests, `UI_CHECK_OK (140)`, `CULTURE_OK`, graphite and paper browser walks with sealed, pending-approval and cancelled scopes, long-token wrapping and zero console errors.

> **Collapsible Execution Scopes (2026-12-11, 0.16.3).** Each `Execution Scope` header is now a dropdown button with chevron, `aria-expanded` / `aria-controls` and the same title, step count and `#sN`; closing it hides the step rows and any approval card while the seal footer and the reply outside stay in place. Collapse state is per turn (`toggleCollapsedScope`) and survives chip updates and hydration. Evidence: 120 UI tests, `UI_CHECK_OK (140)`, `CULTURE_OK`, graphite browser walk with `#s1` 102->52 px and `#s2` approval 180->64 px, card hidden/restored, Cancel sealed, zero console errors.

> **Durable Execution Scope ids (2026-12-11, 0.16.4).** Every scope is now identified by `s<assistantSeq>` (`#s2` for reply `#m2`, `#s4` for `#m4`), derived from the archived seq so Clear Working Focus, reload and later batches never renumber it; `data-scope-id` and the step-list id carry the same value. Evidence: 120 UI tests, `UI_CHECK_OK (140)`, `CULTURE_OK`, graphite browser walk of `#s2`/`#m2` and `#s4`/`#m4`, collapse/reopen and reload with stable ids, zero console errors.

> **Modular ReAct agentic harness P0 (2026-12-11, unreleased stack).** Schema 9 adds `agent_scopes` and `agent_events`; `GET /api/scopes/{id}/assistant/scopes/{scope_id}/events` returns live rows or projects historical `actions_json` into the same event view. The drawer renders projected event rows and keeps the action-chip fallback. Evidence: 121 UI tests, `UI_CHECK_OK (141)`, `CULTURE_OK`, full Rust workspace gate; P1-P5 remain queued as stacked branches.

> **Modular ReAct agentic harness P1 (2026-12-11, unreleased stack).** `crates/fnscope-agent` runs a bounded server-owned loop with typed events and a validated tool registry. `agentLoop: true` opens `s<assistantSeq>`, executes root-contained `workspace.read_file`/`workspace.list_dir`, feeds observations back to the model, and streams persisted events over `/api/scopes/{id}/assistant/stream`. Unknown actions still defer to the UI chip runner. Evidence: 8 pure-agent tests, 12 server agent/route tests, UI build/check; full gate in the ledger.

> **Native tool schemas and validation repair (2026-12-11, unreleased stack P2).** The assistant advertises the full action catalog as JSON Schema, uses provider-native `tool_calls` when available, and validates every argument at the controller boundary. Invalid arguments become an exact `ActionFailed` observation and a repair round; deferred UI actions are archived only after validation. Evidence: native three-call schema/draft/codegen test and validation-repair test; full gate in the ledger.

> **Suspended permissions and plan/build modes (2026-12-11, unreleased stack P3).** Scopes now evaluate ordered allow/ask/deny rules, suspend a tool on `ask`, and resume it from the permission endpoint (`once`/`always`/`reject` + feedback). `plan` advertises and permits read-only tools only; `build` is the default. The composer has a Plan/Build toggle and pending event rows have Allow once/Always/Reject. Evidence: policy/glob, pause-resume, plan-denial tests; full gate in the ledger.

> **Real edits, code bodies, live invoke and diagnostics (2026-12-11, unreleased stack P4).** Draft steps can carry real code that codegen emits, `write_file`/`patch_file`/`generateCode` mutate the workspace from inside `#sN` and rescan automatically, `/api/workspace/refresh` re-parses disk, and `workspace.invokeFn` runs real Python/Node/Go/Rust when installed (labelled simulation otherwise). Post-edit `Diagnostics` feeds compiler errors back to the model, and a writing turn makes the UI reload the graph. Schema version is 10. Evidence: codegen body test, generated-code-on-disk test, real Python invoke test, diagnostics unit tests.

> **Sub-agent delegation and MCP tools (2026-12-11, unreleased stack P5).** The agent can delegate one `task` to a child scope `s<parent>.<k>` with isolated history and a plan/build policy, and sees a concise summary plus a collapsible child scope in `#sN`. `ExternalHarness` keeps the runtime replaceable. MCP servers configured through `FNSCOPE_MCP_SERVERS` register as `<server>_<tool>` under the same permission rules, with a stdio JSON-RPC client proven against a fake server. Evidence: nested-scope test, harness/MCP registration tests, UI tests and full gate.

> **v0.17.0 released (2026-12-12).** The P0-P5 ReAct agent harness stack merged to `main` (PRs #29, #30, #32, #33, #34, #35) and shipped as `v0.17.0`: server-owned scopes, typed tools, suspended permissions with plan/build modes, real file edits and codegen bodies, live invoke with diagnostics, sub-agent delegation and an MCP bridge. Store schema 10. CLI archives published; desktop installers from this tag carried a blank-canvas startup crash.

> **v0.17.1 hotfix (2026-12-12).** The workspace-change subscription in `App.tsx` referenced the selected scope before initialization, crashing the bundle on startup. Moved the effect below the scope resolution, rebuilt the UI, and verified a clean load plus project/schema/draft creation in the browser with zero console errors. Install v0.17.1 or later for the desktop app.

> **Live trace, tasks, server shell and progressive tools (2026-12-12, unreleased).** Scopes hydrate from durable event rows before first paint and show `Thought <N>s` rows, a live `Tasks n/m` checklist, named tool rows with `Output N lines` drawers, file diff pills and collapsible `Shell <id>` blocks. `tools.discover` keeps the first prompt lean; blueprint/graph/search tools execute on the server. `terminal.run` runs in the shared PTY registry, so the panel and terminal dock show the same shell. The loop guard counts deferred/rejected calls, the mode rules ride in the model prompt, and diagnostics fall back to `py_compile` with real error lines. The controller and turn runner are split into one-job modules (decision 0002). Evidence: 649 Rust tests, 128 UI tests, live Customer/signup and shell acceptance runs.

> **Access levels and terminal hand-off (2026-12-12, unreleased).** The composer now has a `Full Access` (default) / `Limited Access` toggle. Limited pauses on writes, non-dry codegen, blueprint deletes and shells; **Always** persists a session rule, with shell rules matched on a normalized command prefix. Shell rows carry the real PTY session id and a button that opens that shell in the terminal dock. Store schema 11 adds `agent_permission_rules`. Evidence: full-access shell ran without a prompt, limited paused, Always allowed the next matching command, and the terminal dock listed the same shell id with its output.

> **Empty-project acceptance fixes (2026-12-12, unreleased).** A brand-new Python project (`Order E2E 2`) built the `Order` module end to end under `Build` + `Full Access` with zero prompts: schema, three drafts, edges, real `.py` files, `py_compile` clean, and a live `process_order` returning `total: 102.0`. The run exposed two defects, both fixed: `workspace.checkBlueprint` was never registered on the server, so each call was deferred and the scope sealed with "Deferred workspace actions." (D-32) - it now runs the deterministic audit and renders as a `Blueprint check` row; and a sealed scope kept an unfinished task spinning, so `scopeTasks(events, sealed)` now shows it as pending with `Tasks n/m · incomplete`. The default step budget is 24 because a 7-task build sealed at the old 16 in the middle of correct work. Evidence: 649 Rust tests, 128 UI tests, `UI_CHECK_OK`, `CULTURE_OK`, live `#s2`/`#s4` traces with zero spinners.

> **Streaming thoughts, focus, approval previews and replies (2026-12-13, unreleased).** `ThoughtDelta` rows now stream from a real `stream: true` provider adapter into the open `Thought` row (132 deltas over 5.95 s in the live run) and freeze on `ThoughtCompleted`. `workspace.setFocus` / `workspace.clearFocus` resolve functions, drafts, schemas and files, emit `FocusChanged`, isolate the target and pin `<name> · selected` in the composer. Approval cards show the exact `$ command`, write/patch diff or tool arguments plus resource chips, while Full Access is audited across the whole standard tool surface. The thread opens and refreshes at the bottom with 64 px breathing room, preserves an intentional scroll-up, and every completed bubble has Copy/Reply; replies persist in schema 12 (`reply_to_seq`, `reply_snippet`) and are quoted to the model. Evidence: 658 Rust tests, 132 UI tests, `UI_CHECK_OK (143)`, `CULTURE_OK`, live focus/stream/approval/copy/reply/refresh walk with zero console errors.

> **Flat multi-group trace and idle feedback (2026-12-13, unreleased).** The Execution Scope no longer renders as a card: the header is a flat `Used N <categories>` row with a chevron, rows sit directly on the thread background, and file/shell/output drawers are subtle indented blocks. While the first event is in flight the thread shows an animated `Thinking…` indicator. `InterimMessage` carries the model's prose between tool batches, so a turn can surface an assistant message and open a new `Used N ...` group instead of sealing all work inside one rigid box. UI helper tests cover thought deltas, focus and interim segmentation.

> **Cross-scope symbol breadcrumbs, Stage 1 (2026-12-13, unreleased).** Store schema 13 adds `symbol_breadcrumbs` with indexes on the symbol, definition file and caller file. After every scan/refresh/generation a workspace-wide pass indexes exports/re-exports, external callers, registry/test references and untrusted HTTP/MCP/CLI/parser boundaries. `workspace.traceSymbol` is a core tool; `workspace.read_file` can now read any registered root. The function header badge is split (`0 local � 1 external (exported)`), opens a file:line popover and a source peek. Evidence: core scanner tests for Rust/TS/Python/registry/boundary cases, store round-trip, tool and cross-root tests, live two-root fixture where the agent traced the HTTP caller and named the empty-argument loophole.

> **Early scan pruning (2026-12-13, unreleased).** The scanner now prunes `target`, `node_modules`, `.git`, `.fnscope`, `.venv`, `__pycache__`, `dist`, `build`, `.next` and `.turbo` before reading directory entries, and applies custom exclude globs to directories. A lock-the-directory test proves no descent. Full-repo refresh on fnscope itself fell from a >5 min timeout to 2m20 (2741 functions, 305 authored files); the remaining cost is parser/store work, not ignored traversal.

> **Embodied app control, Stage 2 (2026-12-13, unreleased).** Every ask now carries a compact `screenSnapshot` (view, scope focus, selection, panels, invoke mode, visible error, highlight) which the server injects into the dynamic context on every step. Six core `app.*` tools emit `UiCommand` over SSE, wait for `POST /api/scopes/{id}/assistant/ui-ack/{command_id}`, and return the refreshed snapshot as their observation; the UI applies navigate/focus/openPanel/highlight/selectNode/setInvokeMode before acknowledging. Highlights ring canvas nodes and edges with a visible banner. `app.setInvokeMode` sets a per-run override, and `InvokeRequest.live` selects a live runner by target extension (or forces simulation). Evidence: bridge round-trip/timeout tests, live turns where the agent switched to the Node canvas, focused `execute_scope`, highlighted edge `execute-scope:step-1` (banner + one highlighted edge), opened the diff panel, and set the run mode to Live, reporting each snapshot.

> **Five-level scope boundaries, Stage 3 (2026-12-13, unreleased).** The workspace now has an explicit `function | class | file | module | project` scope model resolved in `fnscope-core` and mirrored in the UI. The header scope trail (`Project > crates/fnscope-agent > controller.rs > Controller > validate_arguments`) and one-step Zoom Out / Zoom In controls change the active boundary; the Node canvas keeps internal functions and edges in full detail and collapses cross-boundary callers/callees into interactive `? N external callers` / `? M external callees` pins with grouped edge rows, source peek and Focus jump. `workspace.setFocus` and `app.focus` accept all five levels, the assistant prompt receives a compact boundary block, and `ScreenSnapshot.scope` reports the level, path, internal node count and inbound/outbound pin counts. Evidence: core/tool/UI tests for all levels and zoom order, plus a live browser pass on fnscope.

> **Pre-seal impact checks, live TypeScript and stateful class runs, Stage 4 (2026-12-13, unreleased).** Every file mutation now runs a bounded stack check and records the external caller/test files from `symbol_breadcrumbs` in a `Diagnostics` event. A red check blocks `#sN` from sealing clean, feeds the real `file:line` compiler/test lines back, and gives the agent two repair turns. `workspace.invokeFn` runs TypeScript through a probed Node 22+ binary with `--experimental-strip-types`, runs `tsc --noEmit` first when a local `tsc` and `tsconfig.json` exist, and accepts a `calls` sequence so one class instance can run several methods with per-step results and a `finalState`. Evidence: 3 live acceptance tests (cross-scope vulnerability audit with embodied UI, narrow-scope signature edit caught by the kickback check, and a live stateful TypeScript `UserService` run with `simulated:false`).

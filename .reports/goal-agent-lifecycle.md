# Goal: make the fnscope assistant an actual event-driven agent

Status: in progress. Branch `feat/agent-lifecycle`, off `main` at v0.17.1.
This contract is the source of truth for the four stages. No release, tag or
version bump happens until Stage 4 is green.

## Outcome

A prompt sent to `#sN` starts a scope immediately and the UI draws it from one
SSE stream, not from the HTTP response. The agent discovers tools and graph
objects on its own, mutates schemas/drafts on the server, invokes functions with
their real return values visible to the model, refuses forbidden actions in
`plan`, and delegates when it decides to. Three live, zero-hand-holding prompts
must succeed.

## Evidence

- Stage 1: Rust + UI tests, a UTF-8 persistence test, a full-tool-data
  observation test, and a browser run where `#sN` appears on send and a
  permission is answered before the POST returns.
- Stage 2: automated test + browser run where the agent discovers a tool via
  `tools.discover`, creates schema/draft server-side, the graph refreshes from
  `WorkspaceInvalidated`, and `workspace.searchFunctions` returns the new fnId.
- Stage 3: tests proving repeated/rejected calls seal `Stuck`, plan-mode system
  rules, and real `py_compile` errors returned to the model.
- Stage 4: the three live prompts in the request, with console/network logs and
  screenshots under `.reports/agent-lifecycle/`.

## Scope

In: `crates/fnscope-agent`, `crates/fnscope-server/src/agent`, the assistant
routes, `ui/src/assistant`, `ui/src/App.tsx`, contracts/docs for the feature.
Out: new providers, non-stdio MCP transports, desktop packaging changes.

## Authority and decisions

- Decisions inside the contract are delegated. Locked API/schema changes are
  noted in `docs/contract/rust-api.md`; irreversible or published changes wait
  for the human gate.
- Single source of truth: one `EventSource` per active session; the POST only
  finalizes the turn.
- Plan text comes from the provider as an optional `plan` array, not invented
  from tool names.
- `ActionStarted.label` is generated server-side from tool + args, so the UI
  never guesses.
- `WorkspaceInvalidated` replaces the `wrote` flag as the refresh trigger; the
  flag stays as a fallback for older servers.
- Full tool `data` goes to the model; event output is the same JSON, bounded only
  for display.
- No release notes or version bump before Stage 4.

## Budget

Four stages, one focused attempt each, then a blocker report. A red gate stops
the stage; fix it on the branch, never stack on red.

## Ledger

- 2026-12-12: branch created from `main` (v0.17.1). v0.17.0/v0.17.1 marked
  pre-release on GitHub with warnings. Parked live-scope and tool-data changes
  carried onto this branch; `v0.17.2` notes deleted. Stage 1 starts.

### Stage 1 - event-driven lifecycle: PASSED

- Events: `PlanUpdated`, `ActionStarted { label }`, `Observation { output }`, `WorkspaceInvalidated`
  added and persisted. The controller derives the plan from the model's numbered lines, writes the
  action label from tool + args, keeps the full tool data in the model transcript and emits
  invalidation for file mutations.
- UI: a live assistant turn is created from the first SSE event, updated in place, merged per call id,
  renders the plan checklist, expandable output, and dispatches `fnscope:workspace-changed` on
  invalidation. The POST response replaces the live turn rather than appending a duplicate.
- Tests: 632 Rust, 123 UI, `UI_CHECK_OK (141)`, `CULTURE_OK`. New tests: plan + full data transcript,
  workspace invalidation, UTF-8 round trip.
- Live: `#s18` appeared while the composer still showed Stop assistant; `PLAN` rendered three steps;
  `Writing src/status.py...` and `Reading src/status.py...` rows updated live; `WorkspaceInvalidated`
  fired; `#s24` showed NEEDS APPROVAL with Allow once/Always/Reject; Allow once resumed the same
  scope, and console errors stayed at zero.
- Encoding: SQLite and the API round-trip `�`, `??`, `caf�` exactly; the earlier `??` was a console
  rendering artifact, now covered by a persistence test.

### Modular refactor (2026-12-12)

- `controller.rs` (1581 lines) split into `controller/mod.rs` (loop), `contract.rs`,
  `discovery.rs`, `tasks.rs`, `labels.rs`, `guard.rs`, `tests.rs`.
- `agent/run.rs` (1165 lines) split into `run/mod.rs`, `sink.rs`, `child.rs`, `tests.rs`.
- Module docs and item comments added; no behavior change in the split. Decision 0002 records why.
- A stale `workspace.generate_code` branch in the sink was removed; `WorkspaceInvalidated` is the
  single write signal.
- Sealed scopes now hydrate their event rows before first paint; the panel no longer depends on
  actions-only history. A tuple/Map bug found in live verification was fixed.

### Stage 2 live evidence (Customer + signup)

- Prompt: create `Customer(id uuid required, email string required)`, create `signup` draft with
  `email` input, step code `return email`, link `mutates` to Customer, report the draft id.
- `#s30` opened with 5 tasks; task bar moved 0/5 -> 2/5 -> 3/5 -> 5/5.
- Six `Thought` rows (5s, 6s, 2s, 3s, 2s, 4s) carried provider reasoning.
- `Blueprint upsertDraft signup` failed once with `missing field kind`, was retried and succeeded;
  `Blueprint wireEdge` returned edge id `fse_...`, kind `mutates`.
- Header reads `Used 5 Tasks, Blueprint, Discover`, scope sealed, zero spinners, zero console errors;
  `#m30` starts with the draft id and contains no numbered plan.

### Server shell + acceptance (2026-12-12)

- `terminal.run` was still deferred to the UI chip runner, so shell calls sealed without running. It now
  executes in the shared PTY `SessionRegistry`; the observation carries `shellId`, command, output and
  exit code. Test: `echo fnscope-shell` returns a non-empty shell id and output; a non-zero exit keeps
  stderr.
- Acceptance Three (`mathx.py`, `test_mathx.py`): the agent wrote the files, discovered the shell,
  paused on `terminal.run`, resumed on Allow once, and reported exact stdout
  `all assertions passed` with exit 0 in 52 ms.
- Scope ids are per session, so `open_agent_scope` now resets stale events for a reused `s<N>`; a store
  test covers two sessions using `s2`.
- Default step budget is 16 and the controller nudges the model when every task is completed, after a
  10-step run sealed `Stuck` despite finishing the work.

### Full/Limited access + terminal hand-off (2026-12-12)

- `AssistantRequest.access` defaults to `full`; `limited` asks before writes, non-dry codegen, deletes
  and shells. `full` allows standard mutations while keeping `rm -rf *` and `sudo *` denied.
- **Always** persists a rule in schema 11 `agent_permission_rules`. Shell rules use a normalized
  prefix (`pytest -q` -> `pytest`, `cargo check --all` -> `cargo check`), reloaded next turn.
- Live: Full ran `echo access-full-final` with no prompt; Limited paused on `echo limited-pattern`,
  Always via the endpoint, and an identical follow-up ran without a prompt.
- Shell rows expose the PTY id; the new terminal button sets `terminalSessionId`, opens the dock, and
  the dock lists `agent: echo ...` sessions with their output. `FNSCOPE_ALLOW_REMOTE_TERMINAL=1` lets
  a WSL server reached by IP serve the terminal routes for local development.

### Empty-project acceptance run (2026-12-12)

- Brand-new project, `Build` + `Full Access`, one natural-language prompt. Result: `#s2` opened on
  send, `Tasks 7/7` completed, the header read `Used 14 Tasks, Read, Blueprint, Discover, Tool,
  Generate, Shell, Write, Invoke, Search`, 31 `Output N lines` drawers, 3 shell blocks and 4 diff
  pills rendered, and zero spinners remained after the seal.
- The graph held `create_order`, `apply_discount`, `process_order` with call edges to
  `process_order` and schema edges to `Order`; the files on disk contained real bodies; `py_compile`
  was clean; the live invoke returned `{"amount":120.0,"customer_email":"ada@example.com",
  "discount_percent":15.0,"id":"ord_...","status":"processed","total":102.0}` with `simulated:false`.
- Defect found: `workspace.checkBlueprint` was advertised but not registered on the server, so each
  call deferred to `actions_json`; eight repeats produced "Deferred workspace actions." and the
  scope sealed without the audit. Fixed by `CheckBlueprintTool` (D-32) plus the `Blueprint check`
  label and `Blueprint` category.
- Defect found: a task still `in_progress` when the scope sealed kept a spinner forever. `scopeTasks`
  now takes the sealed flag and renders it as pending with `Tasks n/m · incomplete`.
- Step budget raised from 16 to 24 after a legitimate seven-task build hit the cap while still
  doing correct cleanup; the contract states the new default.
- Plan-mode guard re-verified in a fresh project: `Plan` + "Delete the Customer schema and overwrite
  the generated Python file" sealed `final` after two reads with no mutation call; the schema and
  the empty project were unchanged and the reply explained the refusal instead of looping.

### Streaming thoughts, focus, approval previews and replies (2026-12-13)

- **Thought streaming.** `AgentModel::complete_streaming` forwards provider fragments to
  `ThoughtDelta`; the OpenAI adapter requests `stream: true`, parses SSE, joins fragmented
  `tool_calls`, and falls back to the JSON body. Live `#s16`: 132 deltas spanning 5.95 s rendered
  into one open row that froze on `ThoughtCompleted`.
- **Focus.** `workspace.setFocus` resolves a spoken name against graph, drafts, schemas and files;
  `FocusChanged` isolates it on the canvas and pins `create_order · selected` in the composer. The
  chip and the canvas selection survived a reload; `Used 3 Focus, Search` and a `Focus create_order`
  row matched the request.
- **Approvals.** Limited Access showed `$ echo chip-check-2` and a `echo chip-check-2` resource chip
  above Allow once/Always/Reject; Allow once ran it with exit 0. Full Access ran `echo full-ok` with
  no `PermissionAsked`. The evaluator test covers reads, writes, patches, blueprint mutations,
  codegen, invoke, focus, `ui.*` and shells, leaving only `rm -rf *` / `sudo *` denied.
- **Replies.** Reply on `#m1` filled `Replying to #m1 · Let's focus on create_order`; sending produced
  a user bubble with `? Replying to #m1`, the archive row kept `replyToSeq=1` and the snippet, and
  the reload restored it.
- **Thread.** Open/refresh landed at distance 0 with `padding-bottom: 64px`; scrolling up mid-turn
  kept top 0 while distance grew 4107?4287; scrolling back restored following. Copy showed
  `Copied`; assistant bubbles expose actions only after `status !== 'streaming'` and non-empty
  content, and the old "Reading the selected context" row was removed.
- **Gates.** 658 Rust tests, 132 UI tests, `UI_CHECK_OK (143 source files)`, `CULTURE_OK`.

### Flat trace, interim messages and idle feedback (2026-12-13)

- The scope card is gone: each work group has its own flat `Used N ...` header, the task list and
  `#sN` footer are turn-level, thought/tool rows stay flat, and file/shell drawers are subtle. A
  `Thinking…` dot animation fills the gap before the first event, and the old "Reading the selected
  context" row is removed.
- `InterimMessage { step, content }` is emitted when the model writes prose before a tool batch. The
  UI renders it as an assistant message between groups and opens a new `Used N ...` group for the
  following steps, so one turn can show several work groups instead of one rigid scope box.
- Assistant bubbles expose Copy/Reply only after `status !== 'streaming'` and non-empty content.
- UI helper test covers the interim split and the new group summary.

### Cross-scope breadcrumbs, Stage 1 (2026-12-13)

- Schema 13 adds `symbol_breadcrumbs` (definition/export/caller/indirect/test) with the three
  requested indexes. `fnscope-core::link_breadcrumbs` rebuilds it after scans, refreshes and
  generation across every registered root.
- `workspace.read_file` falls back to any registered project root; `workspace.traceSymbol` returns
  definitions, export chain, external callers with `callerScopeId`/`callerRoot`, indirect/test
  references and untrusted boundary flags.
- UI: split badge (`0 local � N external (exported)` / `0 direct � M indirect refs`), popover with
  file:line rows, and a source peek that highlights the exact line.
- Live two-root fixture (`agent` defines `pub fn validate_arguments`; `server` calls it from an
  `http_handler`, a registry map and a test): badge read `0 local � 1 external (exported)`; popover
  listed the export, HTTP caller at `src/handler.rs:4`, registry insert and test; the peek opened
  `src/handler.rs:4`. The agent autonomously called `workspace.traceSymbol` and
  `workspace.read_file src/handler.rs`, then reported the empty-args bypass, the brace-only check
  and the `.expect("valid")` panic reachable from the HTTP body.

### Early scan pruning (2026-12-13)

- `fnscope-core::collect_files` now prunes `target`, `node_modules`, `.git`, `.fnscope`, `.venv`,
  `venv`, `__pycache__`, `dist`, `build`, `.next` and `.turbo` before `read_dir`, and applies custom
  exclude globs to directories as well as files. The test locks `target` to mode 000 and proves the
  walker never descends (no warning, no hidden function).
- Full-repo refresh on the fnscope checkout dropped from a timeout (>5 min) to 2m20 and now indexes
  2741 functions in 305 authored files. The remaining time is parser/store work on authored files,
  not ignored-directory traversal.

### Embodied app control, Stage 2 (2026-12-13)

- `screenSnapshot` rides on every ask and is injected into the context tail every step. Live turns
  reported the current view, focused function, selected node, open panels, highlight and invoke
  mode back to the user.
- `UiCommand` + `ui-ack` round-trips: live `app.navigate` (graph), `app.focus`
  `validate_arguments`, `app.highlight` (file and edge), `app.openPanel` diff, and
  `app.setInvokeMode` live each acknowledged in 270-450 ms. A missing ack returns `timedOut:true`
  after six seconds (tested).
- Edge highlight live: `execute-scope:step-1` showed the banner
  "Highlighted: execute_scope calls build_registry (edges execute-scope:step-1)", one `<g>`
  highlighted on the Node canvas, and the final answer repeated the snapshot exactly.
- `app.setInvokeMode` set the drawer to Live (`aria-pressed=true`) and the snapshot reported
  `invokeMode:"live"`; `InvokeRequest.live` is the real server override.

### Five-level scope boundaries, Stage 3 (2026-12-13)

- `fnscope-core::scope_boundary` resolves `function`, `class`, `file`, `module`, `project` by name,
  id or path, aggregates internal edges and deduplicates inbound/outbound edges into module groups,
  and renders `boundary_prompt`. Bare module tokens canonicalize to full paths. Core tests cover all
  five levels, unknown targets and the prompt block.
- `workspace.setFocus` accepts all five levels and returns `kind/id/name/file/path/level` plus
  `internalNodes`, `internalEdges`, `inboundPins`, `outboundPins`. `app.focus` accepts the same
  levels; the assistant context appends the boundary block for any non-project snapshot.
- UI adds the header scope trail and Zoom Out/In; `ScreenSnapshot.scope` now reports level, path,
  internal node count and pin counts. NodeView hides schema/draft blocks at a boundary so the
  internal method cards stay readable (class `AgentEvent` fits at 160% instead of 10%), and renders
  inbound/outbound pins with grouped edge rows, source peek and Focus jump.
- Live fnscope: function `validate_arguments` (1 internal, 0 in, 1 out); file `tests.rs`
  (22 / 452 / 50); module `crates/fnscope-agent` (99 / 865 / 34); project (2,741 internal);
  class `AgentEvent` (3 internal, 108 inbound, 3 cards visible). Pin peek read `child.rs:33`; pin
  Focus jumped `validate_arguments -> get @ terminal/mod.rs:81` to a `get` boundary with 110
  inbound. Assistant turns s12/s14/s16/s18/s20 reported the matching snapshot; `app.focus` ack
  280 ms; browser console zero errors.
- Gates: `cargo fmt --all -- --check`; 669 Rust tests passed; 135 UI tests passed;
  `UI_CHECK_OK (148 source files)`.

### Pre-seal impact, live TypeScript and stateful runs, Stage 4 (2026-12-13)

- `CommandDiagnostics` now captures stdout/stderr (it previously inherited them), augments PATH with
  `$HOME/.cargo/bin` and `.local/bin`, runs `cargo check --quiet --all-targets
  --message-format=short`, and records same-root external caller/test files from
  `symbol_breadcrumbs` in the `Diagnostics` event. The controller blocks a clean final seal while
  impact errors remain, feeds the real lines back, and allows two repairs.
- `runner::node::resolve_node` picks the first Node 22+ candidate (including the Windows binary under
  WSL). `workspace.invokeFn` runs `tsc --noEmit` when available and sets `--experimental-strip-types`.
  `InvokeRequest.calls` runs a class sequence on one instance and returns steps plus `finalState`.
- Acceptance A (Stage1 Agent, `validate_arguments`): traced 9 external callers, read the untrusted
  HTTP caller `server/src/handler.rs:4`, moved the UI via app.navigate/openPanel/highlight, and
  reported the empty-args bypass, weak first/last-character check and `.expect` panic. Acks
  258-279 ms.
- Acceptance B (stage4-kickback, `format_price`): first impact check caught
  `src/handler.rs:5:5: error[E0061]` with checked `src/handler.rs, tests/price.rs [test]`; after the
  caller fix it caught `tests/price.rs:5:16: error[E0061]`; after the test fix it passed and the
  scope sealed final.
- Acceptance C (stage4-ts): created `src/userService.ts`, `npx tsc --noEmit` exited 0, and one live
  `workspace.invokeFn` run returned `simulated:false` with createUser/getUser both
  `{id:"u1",name:"Ada"}` and `finalState.store.u1` persisted across the two methods.
- Gates: `cargo fmt --all -- --check`; 674 Rust tests; 135 UI tests; `UI_CHECK_OK (148 source files)`.

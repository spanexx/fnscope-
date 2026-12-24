# fnscope — drift log

The drift log records the gap between a locked decision (the contract or the
spec) and the code. It is a gate, not a diary. A gap nobody closes is a
decision nobody kept.

## Template

    D-N | date | doc says | code does | status | owner

- `D-N` — unique id, next unused number.
- `date` — `YYYY-MM-DD` the gap was found.
- `doc says` — the exact words from the doc, with `path:line`. Quote the doc;
  never cite from memory.
- `code does` — what the code actually does, with `path:line`.
- `status` — one of:
  - `Open` — a real gap. It describes the gap, never the fix.
  - `Awaiting decision` — an extension or contradiction that needs the
    orchestrator's or the user's call. It carries the exact question.
  - `Resolved` — fixed, with a `Verified by:` note saying how.
- `owner` — the job id or agent responsible for closing it.

## Live entries

    D-N | date | doc says | code does | status | owner

    D-1 | 2026-11-25 | tests/fixtures/sample_app/README.md:19 says "Node 24 strips TypeScript types by default and resolves .ts specifiers as written" | WSL Debian's `node` on PATH is v20.20.2, which cannot import .ts specifiers; the Windows Node v24.20.0 is available as `/mnt/c/Program Files/nodejs/node.exe` | Resolved | J06 + orchestrator

D-1 resolution path: `fnscope-server` Node mode reads `FNSCOPE_NODE` before falling back to `node` on PATH, and its Node-mode test skips with a printed reason when Node < 22 and no override is set. Real invocation has now been verified with native Node 24 installed in WSL and selected with `FNSCOPE_NODE`; see the Resolved note below.

**D-1 -> Resolved 2026-11-25.** Verified by: native Node 24 installed in WSL and selected through `FNSCOPE_NODE`; `cargo test --workspace` includes `node_invocation_runs_a_real_export` and `node_invocation_passes_a_scalar_parameter_by_name`, both passing; and the real browser audit in `.reports/ui-browser.md` showed genuine Node execution (`clamp -> 10`) with no post-Run `simulated: true`. The Node runner passes the module path and arguments as argv instead of embedding a Linux `file:///` URL, and creates its scratch directory beside the manifest so WSL path translation cannot point Windows Node at a nonexistent file.

    D-2 | 2026-11-25 | fnscope_architecture_agent_build_spec.md section 4 step 2 says "if it resolves to an object/interface (or Promise<T>), unpack top-level properties into fields" | Real scan of `tests/fixtures/sample_app` gives `evaluate-grammar-role.returns.fields == []` because `RoleEvaluationResult` is declared in another module and discovery resolves aliases only within the same file | Resolved | J02 + J04

D-2 resolution path: add `collect_types` / `resolve_return_fields` to `fnscope-parser` (J02) and build a project-wide type index in `fnscope-core` (J04). Keep D-2 Open until a real scan shows the fields populated.

**D-2 -> Resolved 2026-11-25.** Verified by: `crates/fnscope-core/tests/scan.rs::scan_resolves_return_fields_from_project_wide_types` passes, and a real `fnscope scan tests/fixtures/sample_app` now reports `evaluate-grammar-role.returns.fields` with `roleId`, `label`, `confidence`, `intuition` from `src/types.ts`. J04 correctly rejected my suggested assertion that `roleId.type_ == "string"` — the fixture declares a string-literal union, and the test asserts the declared text instead.

    D-3 | 2026-11-26 | .reports/goal-build-fnscope.md iteration 17 records "CR_COUNT=0" after LF normalization of the copied ethics docs | Six files still contain CR bytes: docs/ethics/cleanup.md:1, commenting.md:1, dev-lane.md:1, implementation.md:1, modular.md:1, origin.md:1. The earlier count used `$"\r"` (locale-translation form, a literal backslash-r) instead of `$'\r'`, so it could never match a CR byte and the green was false | Resolved | J20 + orchestrator

D-3 gap: the ledger promised LF-only endings but the six copied files still carry CR bytes. The corrected detector is `grep -rlU $'\r'` with `-U` so CR is not stripped before matching. Closure requires normalizing all six files to LF, re-running the corrected expression to get a real zero, and recording that real command and output in a `Verified by:` note.

**D-3 -> Resolved 2026-11-26.** Verified by: in WSL Debian, `sed -i 's/\r$//' docs/ethics/*.md`, then the corrected detector `grep -rlU $'\r' docs/ethics/*.md | wc -l` -> `0` with `grep_exit_status=1` (no matches). The byte-count check `tr -cd '\r' < "$f" | wc -c` returned `CR=0` for all ten files in `docs/ethics/*.md`. The earlier `CR_COUNT=0` stays recorded as a false green; the rule that came out of it is L10 in `docs/ethics/lessons.md`.

    D-4 | 2026-11-26 | J21 reported `rustfmt --edition 2021 --check -> ALL_OWNED_RS_FMT_OK` and J22 reviewed `PASS` with 0 findings | `cargo test --workspace` after merge gave 12 E0425 errors: identifiers lost their final `r` (`adapter`->`adapte`, `declarator`->`declarato`, `inner`->`inne`, `member`->`membe`) because a CR-normalization command treated `\r$` as a literal trailing `r` | Resolved | J21 + J22 + orchestrator

D-4 closure requires: restore every truncated identifier, verify zero CR bytes with `tr -cd '\r' < file | wc -c`, re-run the real compile gate, and re-review with the semantic-sanity checklist item added by L11. The false PASS stays in `.reports/reviews/J21.md` as evidence.

**D-4 -> Resolved 2026-11-26.** Verified by: re-merged J21's 13 files directly from the worktree with `cp` only (no sed); `tr -cd '\r' < file | wc -c` -> 0 for all 13 (`REMERGE_OK`); `cargo test --workspace` -> `ADAPTER_GATE_STATUS=0` with 101 tests passing (parser 44); `.reports/reviews/J21.md` appended `## Re-review 2026-11-26` ending `Verdict (re-review): PASS` with 0 truncated-identifier hits and byte-identical worktree/main files (SHA256 13/13). J21 demonstrated that `rustfmt --check` passed on the corrupted copy while `cargo test` failed — recorded as L11. The original false PASS was not deleted.

    D-5 | 2026-11-26 | fnscope_architecture_agent_build_spec.md section 4 step 3 and its schema example mark a variable declaration whose initializer calls a function (`const tokens = tokenize(...)`) as `kind: "call"` | `docs/contract/adapters/go.md:46` maps `short_var_declaration` unconditionally to Transform steps; the Go adapter's `step_kind()` followed that doc and produced wrong step kinds | Resolved | J24 + orchestrator

D-5 closure requires correcting `docs/contract/adapters/go.md:46` and making Go's `step_kind()` return Call when the initializer invokes a function, then re-running the real gate.

**D-5 -> Resolved 2026-11-26.** Verified by: J24 changed `golang/body.rs:328-334` so `short_var_declaration | var_declaration | assignment_statement` yields `Call` when `has_call()` is true, updated the test to expect `[Branch, Call, Call, Return]`, and corrected `docs/contract/adapters/go.md:46`. `cargo test --workspace` -> `ADAPTER_GATE_STATUS=0`, 127 tests (parser 70) with 0 failures; the mixed polyglot scan reports 28 functions, 73 steps, 13 resolved calls and 0 dangling edges.

    D-6 | 2026-11-26 | J35's Kotlin adapter doc claimed a raw-pointer bridge made tree-sitter-kotlin 0.3.8 (pins tree-sitter <0.23) safe with the workspace tree-sitter 0.25; J40 judged the pointer transmute sound | Real `cargo test --workspace` failed at dependency resolution: Cargo allows only one package with `links = "tree-sitter"`, so 0.21 and 0.25 cannot coexist in one binary regardless of pointer safety | Resolved | J35 + orchestrator

D-6 closure requires replacing the dependency with `tree-sitter-kotlin-ng 1.1` (uses `tree-sitter-language 0.1`, exports `LANGUAGE`), removing all unsafe bridge code from `src/kotlin/`, re-running the real gate, and recording the result. The pointer-bridge analysis remains correct as analysis; the native-link conflict is the actual blocker.

**D-6 -> Resolved 2026-11-26.** Verified by: workspace and parser manifests now declare `tree-sitter-kotlin-ng = "1.1"`; `src/kotlin/` contains no `unsafe`/`transmute` and uses `tree_sitter_kotlin_ng::LANGUAGE.into()`; grammar node kinds were remapped for the -ng grammar with all 14 Kotlin tests preserved. `cargo test --workspace` -> `ADAPTER_GATE_STATUS=0` with 233 tests passing, and the 13-language polyglot scan reports 78 functions across 13 extensions with 0 dangling edges.

    D-7 | 2026-11-26 | docs/features/fnscope-base/PRD-TRD.md:110-126 and README.md:5 promise Raw, Split, Preview and 1-Hop Map | ui/src/FunctionExplorer.tsx:830 used the internal `preview` view; the validated workspace design calls the primary view Story | Resolved | workspace-ui orchestrator

D-7 closure requires the workspace-ui pack to rename or relabel the primary view and update the base PRD/README references, with a `Verified by:` note naming the rendered browser check.

**D-7 -> Resolved 2026-11-27.** Verified by: `README.md:5`, `docs/features/fnscope-base/PRD-TRD.md:14,116-117,215,307` and `docs/features/fnscope-rust-backend/PRD-TRD-fnscope-rust-backend.md:41` now name Story, 1-Hop, Split and Raw; the shell renders `ui/src/views/StoryView.tsx` and the recorded browser audit shows `Story view` active with the real story sections. The superseded `ui/src/FunctionExplorer.tsx` (no imports) was deleted instead of leaving a second primary view in the tree.

    D-8 | 2026-11-26 | crates/fnscope-server/src/lib.rs:117-118 comment says the loaded graph is validated before serving | fn_graph deserializes `FnGraph` but never calls `FnGraph::validate` | Resolved | workspace-ui server job

D-8 closure requires the server scope work to validate the graph before serving, add a corrupt-manifest test, and record the real gate output in a `Verified by:` note.

**D-8 -> Resolved 2026-11-27.** Verified by: `cargo test -p fnscope-server` -> 26 passed, including `d8_validation_rejects_a_semantically_invalid_manifest`; `bash scripts/test-all.sh` -> `ALL_TESTS_OK`. `parse_and_validate` calls `FnGraph::validate()` before serving; the corrupt-manifest test proves the default and scoped graph routes return 500 and the scope list reports `available:false`.

    D-9 | 2026-11-27 | docs/features/workspace-ui/PRD-TRD-workspace-ui.md:97-102 says the view switcher "remains reachable" when the window narrows | ui/src/components/ViewSwitcher.tsx:24 hid the whole switcher below 640px; at 375px the only view control was a keyboard digit | Resolved | workspace-ui orchestrator

D-9 closure requires a touch-reachable view control at 375px and a re-measure that all header controls sit inside the viewport.

**D-9 -> Resolved 2026-11-27.** Verified by: `ViewSwitcher` now renders a compact icon menu below `sm` with four `menuitemradio` entries and the active view in its label; CDP at 375x667 measured `Canvas view: Story. Switch view` at x 259-291, theme right edge 329, drawer right edge 367, document width 375 and no overflow. The menu opened, listed all four views, selected Split, and closed.

    D-10 | 2026-11-27 | crates/fnscope-server/src/lib.rs:36 sets `script-src 'self'` for the embedded shell | ui/index.html:12 carried an inline palette bootstrap, so the browser refused it and logged a CSP error on every load | Resolved | workspace-ui orchestrator

D-10 closure requires removing the inline script without weakening the policy or causing a theme flash, and recording the console/CSP evidence.

**D-10 -> Resolved 2026-11-27.** Verified by: the bootstrap lives in `ui/src/theme.js`, `ui/build.sh` copies it to `dist/theme.js`, the server serves `/theme.js` from an embedded `THEME_JS`, and `ui/index.html` loads it before the stylesheet. The in-app browser console is empty after reload, the Graphite palette still survives a reload, and the server test `asset_routes_serve_embedded_constants` covers the new route.

    D-11 | 2026-11-27 | The validated design renders the middle dot between footer and scope stats | ui/src/components/ProvenanceStrip.tsx:46 and ui/src/components/ScopeSwitcher.tsx:109 put `\u00b7` in JSX text, which renders the six characters literally | Resolved | workspace-ui orchestrator

D-11 closure requires the character to be an expression in every JSX text node and a browser check of the rendered footer and scope card.

**D-11 -> Resolved 2026-11-27.** Verified by: both nodes now use `{'\u00b7'}`; the in-app browser read `2 fns · 1 files` in the footer, and the scope card note/stats render with real separators. Other `\u` uses are inside JavaScript string literals and were already correct.

    D-12 | 2026-11-27 | tests/fixtures/workspace/alpha/src/main.ts:6-7 and beta/src/main.ts:5-6 say the scanner records a real scope-internal edge | The TypeScript adapter classifies a `return` statement as `StepKind::Return` (crates/fnscope-parser/src/typescript/body.rs:303-315), so `return shared(x)` produced `callsFnId: null`, `shared` appeared as a second entry point and 1-Hop showed "No resolved callees" | Resolved | workspace-ui orchestrator

D-12 closure requires an edge that the parser actually records, a test that the edge resolves inside its own scope, and a re-run of the two-scope simulation.

**D-12 -> Resolved 2026-11-27.** Verified by: both fixtures now call the helper in a declaration (`const doubled = shared(x)`) and return the local value; `shared_call_edge_stays_inside_its_scope` passes with 26 fnscope tests, `docs/features/workspace-ui/simulate.sh` prints `WORKSPACE_SIM_OK`, and the browser 1-Hop view shows the callee with a working Jump. Parser step-kind semantics were not changed.

    D-13 | 2026-12-06 | docs/contract/rust-api.md:183 said `pub enum InvokeMode { Simulate, Node }` and the workspace section limited wire values to `"simulate"` and `"node"` | The unified-runner pack adds `Python`, `Go` and `Rust` to the enum, the CLI `--invoke` value and the UI `InvokeMode` union | Resolved | unified-runners

D-13 was a user-directed contract extension, not an accidental gap. The contract now lists all five modes in section 5, the workspace serde note and the new section 15; `go` and `rust` refuse with `not yet implemented` rather than pretending to execute.

**D-13 -> Resolved 2026-12-06.** Verified by: `crates/fnscope-server/src/runner/` implements the shared `Runner` trait and Python harness; `crates/fnscope-cli/src/cli.rs` accepts all five values; `runner::python` unit tests and the handler fallback tests pass; `UI_CHECK_OK` covers the union and labels. The contract quote above records the pre-change text.

    D-14 | 2026-12-06 | docs/contract/rust-api.md section 15 said "No route or `InvokeRequest`/`InvokeResponse` field changes" and the runner input had no receiver fields | `InvokeRequest` now carries optional `className`/`receiverArgs`, `RunTarget` carries `class_name`/`receiver_args`, and Python constructs stateful receivers from them | Resolved | unified-runners

D-14 was a user-directed additive extension. The old `{fnId,args}` payload still decodes because both fields are optional and omitted when absent. The contract now documents the fields, the explicit-class behavior and constructor-only receiver semantics.

**D-14 -> Resolved 2026-12-06.** Verified by: `crates/fnscope-model/src/lib.rs` has the optional fields with camelCase serde; `runner::python::tests::receiver_arguments_run_a_stateful_method` returns 12; `bad_receiver_arguments_name_the_constructor_error` and `class_name_disambiguates_a_shared_method_name` pass; the handler test `python_receiver_arguments_run_a_stateful_method` sends `className`/`receiverArgs` through `/api/invoke`; `UI_CHECK_OK` covers the collapsed Receiver row.

    D-15 | 2026-12-07 | docs/contract/rust-api.md still described Go/Rust as refusing with `not yet implemented`, Node constructor objects as positional by key order, and Windows as having no memory cap | The 0.10 limit mitigations execute Go methods and Rust on Windows, map Node constructor keys by parameter name, add a Job Object memory cap, expose `FnRecord.className`, and add NDJSON invoke stages | Resolved | limits mitigation

D-15 was additive: the old `InvokeRequest`/`InvokeResponse` shapes and every fallback path remain. The contract now documents the wider callable surface, named constructor mapping, Windows capture/cap and both (`/invoke` and `/invoke/stream`) routes. The older D-13 sentence is historical context, not current behavior.

**D-15 -> Resolved 2026-12-07.** Verified by: `runner::node::tests::named_constructor_arguments_map_by_parameter`, `runner::go::tests::pointer_method_receives_json_state`, `runner::rust::tests::wide_primitive_parameters_run`, `workspace::tests::invoke_stream_emits_stages_then_the_response`, the Windows cross-check `cargo check -p fnscope-server --target x86_64-pc-windows-gnu`, and the full suite recorded in `docs/STATUS.md`.

    D-16 | 2026-12-08 | docs/contract/rust-api.md section 8 defines `GET /api/scopes` -> `ScopeList`, and the server legitimately returns `scopes: []` when the store has no projects | ui/src/api.ts:135 throws on an empty list and `fetchScopeList` treats that `SyntaxError` as a missing route (api.ts:195-197), so it falls back to `/api/fn-graph.json` and shows "Could not load the workspace" instead of a welcome/empty state | Resolved | blueprint-project

D-16 closure requires `normalizeScopeList` to accept an empty list, `fetchScopeList` to return it as a real workspace result rather than a compatibility fallback, and the app to render a welcome state with a New Project action. Verified by the UI helper test and a browser check.

**D-16 -> Resolved 2026-12-08.** Verified by: `normalizeScopeList({scopes:[],defaultScope:""})` returns an empty list and `normalizeScopeList([])` is no longer a `SyntaxError`; `fetchScopeList` keeps an empty `/api/scopes` response instead of falling through to `/api/fn-graph.json`; `npm --prefix ui test` covers the empty list (27 tests); the Windows build served a fresh store at `127.0.0.1:4333` and the browser rendered **Welcome to fnscope** with a **New project** action and no console errors. Creating a project then showed **This scope is empty** with the same action, and a CLI create forwarded to the running server appeared in the scope switcher after the 3 s poll without a reload.

    D-17 | 2026-12-08 | docs/contract/rust-api.md §18 says a live 400/404/409 is surfaced and MCP forwards the supplied scopeId; the PRD-TRD HTTP table says schema validation is 400 | The first CLI/MCP cut treated every schema-route 404 as an absent route and fell back to the local store, and MCP resolved scopeId against the local store before any HTTP call; Axum's body extractor also returned 422/415 for wrong-shape bodies where the table named only 400 | Resolved | schema-model

D-17 was found by the independent drift review before commit. The CLI and MCP now probe `GET /api/scopes`: a 404 on a listed scope means the route is absent and may fall back; a 404 on an unlisted scope is surfaced. MCP forwards the supplied `scopeId` first and resolves a local root only for the fallback. The contract and PRD-TRD now state that transport-level body rejection is 415/422 while schema validation is 400, and that `schema update` requires `schema.id`.

**D-17 -> Resolved 2026-12-08.** Verified by: simulation step 9b surfaces the live `unknown scope` 404 instead of the local-store error; step 9c creates over HTTP, reads over CLI and updates over MCP with the same ids; `cargo test -p fnscope` (58 tests) and the full 422-test gate pass; `SCHEMA_SIM_OK` covers the blocked-delete relation id on CLI, HTTP and MCP.

    D-18 | 2026-12-09 | docs/features/schema-blocks/GRILL-schema-blocks.txt and PRD-TRD Scenario 12 say compatibility mode hides every Add Schema action; Scenario 8 says one click opens a wire editor; the addendum says a target handle removes only after a drag and the old wire detaches; the poll updates only on change and closing the editor refreshes immediately | The first UI cut offered Add Schema on a compatibility scope, required two clicks for wire editing, removed a re-route on a zero-distance pointer-up, left the old wire visible during a re-route, allowed duplicate self-relations, replaced the schema list on every poll and could pin Node forever | Resolved | schema-blocks

D-18 was found by the independent drift review. Add Schema is gated by `scope.compatibility` and by a direct guard; closing the inspector bumps the refresh key; the poll compares normalized lists with `schemaListsEqual`; a wire click selects and opens the editor; a re-route requires the movement threshold, hides the old wire and treats a zero-distance release as a selection; duplicate `(source, target, kind)` is blocked for self targets too; and a per-scope ref pins the schema-only Node switch once.

**D-18 -> Resolved 2026-12-09.** Verified by: 36 UI helper tests (including compatibility, duplicate-self, saved positions, list equality), `SCHEMA_BLOCKS_SIM_OK`, `CULTURE_OK`, and the manual browser run covering one-click wire edit, re-route/removal, freeform positions and rollback.

    D-19 | 2026-12-09 | GRILL-schema-blocks.txt said self-relations are "created from the inspector, not by dragging a card onto itself" | The later user addendum says a self target is allowed with a `Self-relation` warning, and the implementation allows it from both the drag and the inspector | Resolved | schema-blocks

D-19 is a deliberate reversal of the earlier GRILL sentence, not a code gap. The newer addendum wins: the GRILL now says self-relations are allowed from the inspector and by dropping a wire on the same card, with the warning state; the inspector remains the easier path for a relation that has no second card.

**D-19 -> Resolved 2026-12-09.** Verified by: GRILL updated; `checkConnection` returns a `Self-relation` warning, the drag path opens the form, and the helper test covers the warning.

    D-20 | 2026-12-09 | docs/features/schema-blocks/GRILL-schema-blocks.txt said constraints are flat key/value rows with presets, and the field row rendered unique/min/max/default plus a custom key/value and `+ add` | The `+ add` button silently did nothing when the custom key was empty; the flat controls consumed every field row | Resolved | schema-blocks

D-20 was reported by the operator. The field row now shows only active constraints as removable pills; `+ Rule` offers `unique`, `min`, `max`, `default`, `pattern`, `enum` and Custom; enum/custom values use the existing JSON explorer; the stored `SchemaField.constraints` map is unchanged.

**D-20 -> Resolved 2026-12-09.** Verified by: `constraintPillLabel` and `parsePresetValue` helper tests, the 38-test UI suite, and browser add/edit/remove/save/reload of preset and custom rules.

    D-21 | 2026-12-09 | docs/features/schema-blocks/GRILL-schema-blocks.txt said a card click selects and opens the inspector, blocks were fixed 224x112 and no hover popover existed | The operator asked for single-click selection, double-click edit, resizable/minimizable blocks persisted in UI state, and a scrollable collision-aware hover popover | Resolved | schema-blocks

D-21 changes the interaction model. Single click now selects and highlights connected wires, double-click opens the inspector, a bottom-right handle stores a per-scope footprint in `UiState.schemaSizes`, compact cards hide the field preview, and hover shows every field, type, required flag and constraint. The canvas also gained a transform-aligned dot grid, responsive pluralised card text that fits the current footprint, dimmed-until-hover ports, a directional `→ kind` relation pill, and the floating in-scene "Data model" label was removed.

**D-21 -> Resolved 2026-12-09.** Verified by: `clampSchemaSize`/`isCompactSchemaSize` and size-normalizer tests, the 38-test UI suite, and browser single-click, double-click, resize/minimize and hover checks, including a clamped-axis reversal and persisted footprint.


    D-22 | 2026-12-09 | features_4_6_deep_dive_authoring_ai_gap_checker_codegen.md says Draft wiring gets "wiring endpoints", while docs/contract/rust-api.md §19 embeds edges in the draft record | Two write paths for one wire would let an edge and its draft disagree | Resolved | draft-functions

D-22 is an orchestrator decision recorded in the locked GRILL: an edge is part of the draft payload (`edges[]`) and is replaced atomically with the draft `PUT`. The data still lives in `fn_schema_edges`; the 3-surface contract stays four routes instead of six. Feature 5/6 read the same edge rows.

**D-22 -> Resolved 2026-12-09.** Verified by: contract §19, GRILL answer "what is the draft wire shape", store `upsert_draft` replacement test, and the HTTP/CLI/MCP edge round-trip.

    D-23 | 2026-12-09 | execute-pack requires a pre-impl simulation before the PRD-TRD, but the operator asked for autonomous stacked delivery without a design-feedback gate | No human was available to run the pre-impl preview, so building one would have blocked the stack | Resolved | draft-functions

D-23 records the exception: the pre-impl preview was skipped for Features 4–6. The GRILL decisions were locked by the orchestrator from the two supplied briefs, and the canonical `simulate.sh` plus browser evidence carry the proof. The user can still reject the shape at the PR gate.

**D-23 -> Resolved 2026-12-09.** Verified by: IMPL lane table, `docs/features/draft-functions/simulate.sh`, and the PR body's evidence list.

    D-24 | 2026-12-09 | docs/features/draft-functions/PRD-TRD-draft-functions.md scenario 7 and the deep-dive brief say the schema-delete 409 lists the referring draft function ids, but SchemaInspector rendered only relation referrers | A draft edge blocked the delete with only "schema is referenced", leaving no way to find the wire | Resolved | draft-functions

D-24 was found in browser verification. `formatSchemaReferrers` now reads `draftReferrers` and renders `draft POST /checkout (fse_…)` beside the relation referrers; a helper test covers the shape.

**D-24 -> Resolved 2026-12-09.** Verified by: new `formatSchemaReferrers` assertions, 47 UI tests, and the browser 409 panel listing the draft name and edge id.

    D-25 | 2026-12-09 | docs/features/blueprint-gap-checker/PRD-TRD says Inspect Blueprint audits the whole blueprint from the Assistant panel, but the panel only rendered when a scanned function was selected | A schema/draft-only project (the target of the feature) could not open the assistant at all | Resolved | blueprint-gap-checker

D-25 was found in browser verification. `AssistantPanel` now accepts a null selected function, keeps the audit available, and disables the chat composer with a "select a function" hint; App renders the dock whenever a scope is open.

**D-25 -> Resolved 2026-12-09.** Verified by: `npm --prefix ui test`, the rebuilt UI, and the browser Inspect Blueprint run on a zero-function project.

    D-26 | 2026-12-09 | docs/contract/rust-api.md §21 and PRD-TRD scenario 1 describe a schema file as part of every plan, including an empty blueprint | The planner wrote a schema file for a project with no schemas, so "generate" on an empty blueprint created an empty models file | Resolved | codegen-loop

D-26 was found by the canonical simulation (empty project produced files). The planner now emits nothing when the blueprint has no schemas and no drafts; a schema file appears only when at least one schema exists. Contract §21 and the core test state the rule.

**D-26 -> Resolved 2026-12-09.** Verified by: core test `empty_blueprint_produces_no_files`, sim step 8, and the rebuilt binary.

    D-27 | 2026-12-09 | docs/features/workspace-ui/ and docs/features/node-view/ describe Raw, Split, One Hop and Story as views of a selected function; the UI gates every non-Node view on `props.fn` | A selected Schema Block, a draft block, or a zero-function project has no inspection path outside Node; the view falls back to an empty state or errors | Resolved | workspace-ui

D-27 is the operator's reported blind spot. The views gain a unified selection (`fn | schema | draft | null`), an inline Function/Schema switcher, a `Selected | Full Project` Raw toggle, and scope-mode content built from the blueprint, schemas, drafts and graph. Function inspection is unchanged.

**D-27 -> Resolved 2026-12-09.** Verified by: 7 new selection helper tests (64 UI total), `UI_CHECK_OK (109 source files)`, and a browser walk of Story/Split/1-Hop/Raw from a schema, a function and scope mode with zero console errors.

    D-28 | 2026-12-09 | The Draft Inspector KIND and the field/relation type controls were `<input list>` datalists; on focus the browser filters the suggestion list to the current text, so the control behaves like a search box and never shows all options. The drawer form styles also mixed 28/32px heights and native resize grips | The operator reported the KIND dropdown showing only `controller` when focused and asked for the generated drawer spec: uniform 34–36px controls, thin chevrons, no native resize handles, aligned pills, and a pinned action bar | Resolved | workspace-ui

D-28 changes the control family, not the data: fixed option sets (`kind`, relation kind, preset field types) become real selectors that always list every option, while freeform types keep a custom-entry mode. Both drawers share one form class set and the footer is a pinned 36px action bar.

**D-28 -> Resolved 2026-12-09.** Verified by: UI tests/build, `UI_CHECK_OK`, and a browser pass of both drawers (all KIND options visible, no resize grips, aligned field cards, pinned footer).

    D-29 | 2026-12-09 | docs/features/terminal-streaming and docs/features/terminal-tabs promise the Cards runner in the desktop shell; `apps/desktop/src-tauri/permissions/app.toml` still allowed only `load_ui_state`, `save_ui_state`, `terminal_run`, `terminal_complete` and `pick_folder` | The streaming Cards runner invokes `terminal_start`, `terminal_poll` and `terminal_cancel`, so the Tauri webview rejected them with "not allowed by ACL" and Cards could not start any command | Resolved | terminal-tabs

D-29 was reported from the installed 0.14.0 desktop build. The capability permission now allows `terminal_start`, `terminal_poll` and `terminal_cancel`; `scripts/check-desktop-acl.mjs` cross-checks every `desktopInvoke` name against both the Rust command list and the allowlist, and CI runs it before the Tauri check.

**D-29 -> Resolved 2026-12-09.** Verified by: `node scripts/check-desktop-acl.mjs` -> `DESKTOP_ACL_OK (7 invoked, 8 registered)`; the installed-app Cards run is confirmed with the v0.14.1 installer.

    D-30 | 2026-12-09 | docs/features/pty-sessions promises interactive shells and command sessions on every platform; the Windows backend calls portable-pty 0.9.0, which creates ConPTY with `PSEUDOCONSOLE_INHERIT_CURSOR` | ConPTY emits `ESC[6n` at startup and stalls the child until the host answers with a cursor-position report; fnscope never answered, so Windows tabs stayed blank, typed input was ignored, and command sessions never exited | Resolved | pty-sessions

D-30 is an upstream 0.9.0 regression (wezterm#6783, turborepo#11816). The session spawn now writes `ESC[1;1R` to the PTY before starting the child, so the inherit-cursor handshake completes before the shell connects. A Windows-only integration test fails if a shell produces no output within ten seconds.

**D-30 -> Resolved 2026-12-09.** Verified by: Windows cross-build and a real `fnscope open` on Windows 10/11 (build 26300), which returned the PowerShell prompt and `echo` output.

    D-31 | 2026-12-09 | docs/contract/rust-api.md §10/§11 still show `AssistantRequest` without `image` and `AssistantResponse` without `actions`; §23/§24 add those fields later | A reader who stops at §10/§11 cannot see the vision and action fields the code and UI already send/consume | Resolved | session-memory

D-31 is a stale-reference gap, not a wire change. §28 restates the current request/response fields and §10/§11 gain a pointer to §23/§24; the existing voice, vision and action sections remain authoritative.

**D-31 -> Resolved 2026-12-09.** Verified by: the contract review, the existing vision/action route tests, and the session-memory route tests.

    D-32 | 2026-12-12 | docs/contract/rust-api.md:1438 lists `workspace.checkBlueprint` in the workspace catalog and §32 says a server-owned tool returns an observation, not a deferral | The server registered no `CheckBlueprintTool`, so every `workspace.checkBlueprint` call was deferred to `actions_json`; the model retried it until the alternating guard sealed the scope with "Deferred workspace actions." while the audit had never run | Resolved | orchestrator + acceptance run

D-32 is the reason the first empty-project acceptance run stopped at `#s2` with a check requested eight times and no output. The tool now runs in `crates/fnscope-server/src/agent/tools/blueprint.rs` over `store.blueprint_snapshot`, returns the same `BlueprintCheck` JSON as `POST /api/scopes/{id}/blueprint/check`, and gets `Blueprint  check` as its label.

**D-32 -> Resolved 2026-12-12.** Verified by: the blueprint tool test (`checked.data["checked"]["schemas"] == 1`), the acceptance re-run where `#s2` observed `2 finding(s) across 1 schemas and 3 drafts` and sealed `final`, and `scopeToolSummary` classifying it as `Blueprint` (UI helper test).

    D-33 | 2026-12-13 | docs/contract/rust-api.md:1674 allows the `interrupted` and `cancelled` seal reasons, and `SealingReason::Interrupted` exists in `crates/fnscope-agent/src/controller/contract.rs:128` | No code path produced either: `POST /api/scopes/{id}/assistant` ran the whole loop inside the request (lib.rs:2361) and `DELETE /api/scopes/{id}` called `Store::forget` without stopping a live turn (lib.rs:1603), so a deleted project kept stepping, writing and re-registering itself through `Store::upsert_graph` | Resolved | turn-cancellation

D-33 is the orphaned-run incident: Stop and project delete only affected the browser. The controller now asks a `CancelToken` at every step boundary and before every tool call, `AgentRuns` lets the cancel route and the delete reach the turn, the delete waits for it before forgetting, and a cancelled turn seals as `interrupted`.

**D-33 -> Resolved 2026-12-13.** Verified by: the two agent cancellation tests (`a_cancelled_turn_seals_before_any_model_call`, `a_cancel_during_the_model_reply_stops_before_the_tool_runs`), the `AgentRuns` unit tests, the cancel-route and delete tests in `crates/fnscope-server/src/lib.rs`, and the UI cancel-route tests.

    D-34 | 2026-12-14 | The 2026-12-14 workspace prompt asks draft edges to resolve `calls` to other drafts as well as `reads`/`writes` to schemas | `FnSchemaEdge.targetSchemaId` is validated against schema ids only in `crates/fnscope-store/src/lib.rs:3081`, so a saved draft→draft call cannot exist yet | Resolved | blueprint-workspace-ui

D-34 is a model gap, not a UI invention. Story and 1-Hop resolve an edge target against drafts before schemas, so the views are ready the moment the server accepts a draft target; nothing writes a draft-targeted edge from the UI. The server lane needs an explicit edge-target kind (or a second table) before generated call graphs can be authored here.

**D-34 -> Resolved 2026-12-14.** Wave 3 adds `FnSchemaEdge.target_kind` (`schema` | `draft`, default `schema`) and `target_id`, with custom serde accepting `targetSchemaId`, `targetDraftId` or `{ targetKind, targetId }` and emitting canonical plus legacy aliases. Store schema 14 adds `fn_schema_edges.target_kind`/`target_id` (backfilling existing rows as schema targets and mirroring the legacy column), validates targets against both schemas and drafts, and the HTTP draft routes reject unknown peers with 400. `blueprint.wireEdge`/`upsertEdge`, `blueprint.check` (`draft_not_wired` clears on peer draft calls), and the Node/Story/1-Hop UI all resolve and render draft→draft wires. Verified by: `drafts_accept_legacy_and_peer_draft_targets_and_round_trip`, `draft_to_draft_edge_round_trips_and_rejects_unknown_target`, `schema_thirteen_migrates_edge_targets_and_relation_source_fields`, `peer_draft_edges_accept_both_target_forms_and_persist`, `peer_draft_call_edge_is_valid_and_clears_draft_not_wired`, `draft_routes_accept_peer_draft_edges_and_reject_unknown_targets`, and the UI tests `explicit peer draft edges round-trip and resolve for the canvas` / `draft id wins when a legacy edge collides with a schema id`.

    D-35 | 2026-12-14 | The workspace UI addendum promises that plain drag on empty canvas is a marquee while dialogs and popovers keep their own clicks | `NodeView.onPointerDown` accepted every React-bubbled pointer event, including events from `createPortal` dialogs appended to `document.body`; it called `setPointerCapture` on the canvas, so the dialog's `pointerup`/`click` retargeted to the canvas and Save/Cancel appeared dead | Resolved | blueprint-workspace-ui

D-35 is the "Edit draft edge will not close" report. A React portal keeps the React tree for event bubbling even though the DOM node is outside the canvas, so the marquee/pan handler must require that the native event target is inside the canvas element. The guard applies to pointer and touch starts; dialogs, popovers and menus outside the canvas no longer begin a canvas gesture.

**D-35 -> Resolved 2026-12-14.** Verified by: a real `Input.dispatchMouseEvent` in the installed Tauri WebView reproduced the retarget (`pointerdown` on Save, `pointerup`/`click` on the canvas), the same real-mouse path in Chromium against a rebuilt server now closes through Save and Cancel, and the new `canvas gestures never start from a portal dialog or an interactive card` test (168 UI tests). The branch build was installed on this machine for operator confirmation.

    D-36 | 2026-12-14 | The agent catalog and each executable adapter each carried a `ToolSpec`, while validation only checked top-level keys | A nested payload could pass validation and fail inside a handler; the registry also kept a separate advertised list and executable list, so `tools.discover` was a second execution path | Resolved | fnscope-agent

D-36 is Wave 1 of the unified tool architecture. `crates/fnscope-agent/src/tool.rs` now defines one `ToolSpec`/`ToolHandler`/`ToolRegistry`/`ToolDispatcher`; `validate_arguments` is recursive; `blueprint.upsertSchema`, `blueprint.upsertDraft` and `todo_write` schemas are generated from `schemars`; and every backend-executable call goes through one dispatch lifecycle that returns a structured `ToolObservation` (including validation and permission failures). `tools.discover` reads the same registry specs and only changes the turn's visibility list.

**D-36 -> Resolved 2026-12-14.** Verified by: `wave1_golden_tool_manifest_and_typed_specs` (41 registry specs; relation item requires `targetSchemaId`; todo status enum), `wave1_golden_execution_traces_for_the_six_tools`, `dispatcher_validates_nested_relations_before_execution`, `dispatcher_emits_one_observation_and_runs_a_valid_call`, `dispatcher_denial_is_a_structured_observation`, plus `cargo test -p fnscope-agent --lib` (50) and `cargo test -p fnscope-server --lib` (253).

    D-37 | 2026-12-14 | `docs/contract/rust-api.md` §30–§36 and the UI action catalog promised full `ui.*`/frontend migration, one manifest, no deferred batch, exact final text over open todos, and explicit seal reasons, while `ui.*` calls were deferred to `actions_json` and the UI re-ran them after sealing; `applyFix`/`wireEdge` schemas had drifted | `ControllerOutcome` kept a deferred `actions: Vec<ToolCall>`, the chip runner executed post-seal actions, the repeat guard sealed at 4, the unfinished-task nudge rewrote final text, seal reasons stayed `stuck`/`interrupted`, and `GET /api/tools` did not exist | Resolved | fnscope-agent

D-37 is Wave 2 of the unified tool architecture: `UiBridgeTransport`/`SseUiBridge` executes every frontend tool inside the turn with a 6 s ack timeout; `actions[]`/deferred/post-seal execution are removed; `GET /api/tools` publishes the catalog manifest consumed by the UI; `todo_write` no longer blocks completion; `ScopeSealed.reason` is `final | cancelled | step_limit | error | permission_denied`; and the repeat guard injects a synthetic `ok:false` observation rather than sealing.

**D-37 -> Resolved 2026-12-14.** Verified by: `ui_calls_are_bridged_acknowledged_and_observed_once_without_blocking_final`, `a_duplicate_call_returns_a_visible_observation_not_a_seal`, `continued_repetition_only_ends_at_the_step_limit`, `a_bridge_timeout_becomes_a_typed_failure_observation`, `tool_manifest_exposes_schema_origin_and_permission`, the UI manifest/`viewId` tests, and the full workspace/UI/culture/surfaces gates.

    D-38 | 2026-12-14 | The four-wave unified tool architecture promised one `ToolDispatcher`/`ToolObservation` path and one typed `ToolSpec` source, while the server still parsed fenced `fnscope-actions` envelopes (including `session.recall`) and returned `AssistantResponse.actions`, and the UI still owned `ACTION_CATALOG`, hand-written argument validators and `ActionBus` execution | Two active tool paths could diverge: prose fences could emit actions outside `ToolDispatcher`, and UI validation/catalog rules could drift from the Rust manifest | Resolved | fnscope-agent

D-38 is Wave 4 of the unified tool architecture. The fenced parser, legacy action-extraction helpers, server allowlist, active response `actions` field and recall fence loop are deleted from `assistant.rs`/`lib.rs`; `FenceModel` only turns native `BackendReply::ToolCalls` into dispatcher calls. `ui/src/actions/*` is deleted; archived `actions_json` rows render through read-only `hydrateActionChips` only, while `ui/src/lib/uiBridge.ts` answers bridge requests. `GET /api/tools` remains the single typed manifest.

**D-38 -> Resolved 2026-12-14.** Verified by: `mock_bridge_headless_turn_mixes_backend_and_frontend_tools_and_seals_final` (ten observations, one per call, exact final prose), `plain_assistant_turns_archive_complete_without_actions_json`, `system_prompt_has_no_legacy_action_fence_and_keeps_new_project_guidance`, the historical read-only chip UI tests, and the repository grep showing no active fenced parser, allowlist or action catalog.

    D-39 | 2026-12-14 | The desktop Tauri shell still routed `UiCommand` execution and acknowledgements through the HTTP/SSE loopback server, while the transport was documented as transport-agnostic | The desktop app could not detach the UI bridge from loopback HTTP/SSE, and parity depended on browser-only plumbing | Resolved | desktop-tauri

D-39 is Wave 4 Step 13. `TauriIpcBridge` implements `UiBridgeTransport` over a `TauriIpcRuntime` event adapter using `fnscope-ui-command` / `fnscope-ui-ack` events; the desktop shell installs it at runtime through `WorkspaceServer::set_ui_bridge`, and `UiBridgeClient` selects native Tauri IPC events in the webview while keeping the browser HTTP path. `ToolDispatcher`, handlers and the agent loop are unchanged.

**D-39 -> Resolved 2026-12-14.** Verified by: `tauri_ipc_bridge_emits_command_events_and_resolves_native_acks`, `tauri_ipc_bridge_times_out_and_reports_transport_errors`, `workspace_server_accepts_a_runtime_ui_bridge`, `mock_bridge_headless_turn_mixes_backend_and_frontend_tools_and_seals_final`, the `UiBridgeClient` desktop/browser UI tests, and the rebuilt desktop surface gate (`SURFACES_OK`).

    D-40 | 2026-12-16 | docs/features/opencode-sidecar/PRD-TRD-opencode-sidecar.md:12-14 and docs/features/ai-settings record `agentRuntime` as `auto|opencode|builtin`, a sidecar with `permission: allow` and no UI tools | Agent OS extends the preference to any safe external engine id (`engine_sessions` table, schema 17), derives OpenCode provider config from fnscope AI settings, routes approvals through `ServerPermission`, and exposes `ui.*` tools through the live MCP bridge | Resolved | agent-os stack

**D-40 -> Resolved 2026-12-16.** The Agent OS pack (`docs/features/agent-os/GRILL-agent-os.txt`, `PRD-TRD-agent-os.md`, `IMPL-agent-os.md`) locks the detachable engine contract and the OpenCode driver upgrades; verified by the layer gates (`cargo fmt --all -- --check`, `cargo test --workspace`, UI 166 tests + `UI_CHECK_OK`, `CULTURE_OK`), including store engine-session tests, external NDJSON adapter test, SSE translator tests, permission policy mapping tests and UI-tool MCP dispatch test. Older `ai-settings` pack wording remains historical; the effective contract is the Agent OS pack.

    D-41 | 2026-12-17 | docs/features/agent-os/PRD-TRD-agent-os.md §6 promises instant live streaming of thinking and tools, and the UI renders an Execution Scope as soon as work starts | The UI's `hasScopeWork` ignores `ThoughtStarted`/`ThoughtDelta`, so a new turn shows only "Thinking…" until the first thought completes (10.7s in turn 2 of the hospitality run); `observe_tool_part` emits `ActionStarted` together with the proposal for pending tools; and the busy fallback poll cannot discover a new scope when the first SSE frame is missed | Resolved | agent-os trust fixes

**D-41 -> Resolved 2026-12-17.** Layer `feature/agent-os-trust` makes streaming thoughts immediate scope work, separates queued `ActionProposed` from `ActionStarted` until a tool actually runs, flushes completed interim text before tool work, stabilizes the SSE subscription, and lets the busy fallback poll discover new assistant scopes from the session archive.

    D-42 | 2026-12-17 | docs/features/agent-os/PRD-TRD-agent-os.md §6 and the Agent OS event contract seal a stopped turn as `cancelled`/`interrupted` and keep the UI aligned with the durable archive | `run_sidecar_turn` returned `Ok(("final", answer))` after a cancellation break, emitting a final reply and marking the turn complete; the UI never rehydrated after Stop/error, leaving local `local-*` user turns and a streaming assistant placeholder | Resolved | agent-os trust fixes

**D-42 -> Resolved 2026-12-17.** Layer `feature/agent-os-trust` returns the loop's actual end reason, seals cancelled turns without `FinalReply`, and rehydrates the assistant session after Stop/error so archived turns replace local placeholders.

    D-43 | 2026-12-17 | docs/features/agent-os/PRD-TRD-agent-os.md §3 and the unified typed tool registry promise the advertised draft schema accepts valid model input | `blueprint.upsertDraft`'s typed input made `kind` optional while `DraftFnRecord` requires `kind`, causing five `invalid draft: missing field kind` failures in the hospitality run | Resolved | agent-os trust fixes

**D-43 -> Resolved 2026-12-17.** Layer `feature/agent-os-trust` requires `kind` in the typed draft schema (with an explicit description) so the dispatcher rejects omissions at validation time and models are told the required field.

    D-44 | 2026-12-17 | docs/features/agent-os/PRD-TRD-agent-os.md §4 promises OpenCode approvals use fnscope's canonical permission labels and the same UI flow | Permission events carried raw `fnscope_*` tool names and `*` previews; permission rows used OpenCode request ids, so a rejected permission could leave a duplicate failed action row; already-resolved OpenCode replies were traced as errors (HTTP 404) | Resolved | agent-os trust fixes

**D-44 -> Resolved 2026-12-17.** Layer `feature/agent-os-trust` canonicalizes approval actions/labels, humanizes `*` resource previews, maps permission rows to the canonical tool, and treats a 404 reply as already resolved.

    D-45 | 2026-12-17 | docs/features/agent-os/GRILL-agent-os.txt (stateful testing via the unified tool gateway) and the built-in prompt promise `workspace.invokeFn` can test stateful class targets | `workspace.invokeFn` rejects stateful call sequences for Python, even though fnscope generates Python and the hospitality controller is Python; the model had to fall back to a bash one-liner | Resolved | agent-os trust fixes

**D-45 -> Resolved 2026-12-17.** Layer `feature/agent-os-trust` supports stateful class method sequences for Python targets through the Python runner, with tests, while keeping Node/TS behavior.

    D-46 | 2026-12-17 | docs/features/agent-os/PRD-TRD-agent-os.md §3-§4 and the user requirement for detachable engines promise shared native fnscope guidance, a curated one-click agent catalog, unified Engine/Model/Thinking settings and an automatic MCP-vs-CLI A/B runner | Layer 5 added shared `agent/guidance.rs` injected into OpenCode/external turns and `POST /api/agent/ab`; Layer 6 adds curated catalog + `/api/agent/catalog` models/thinking + unified settings and context-budget hiding | Resolved | agent-os catalog settings

**D-46 -> Resolved 2026-12-17.** Layers 5-6 ship `agent/guidance.rs` (OpenCode `system` field and external request/env guidance), `agent/ab.rs` with `POST /api/agent/ab`, `agent/curated.rs` + `GET /api/agent/catalog`, the `thinking` setting persisted in `ai.json` (sent as OpenCode `variant` and exposed only from provider/OpenCode variants), and the settings dialog catalog/model/thinking/context-budget controls. Decision: Codex, Claude Code and Kimi appear as curated external adapter targets with detection/hints; only OpenCode gets a pinned one-click installer because the locked Agent OS contract requires a `fnscope-agent-v1` adapter wrapper for arbitrary external CLIs (no fake raw-CLI manifests).

    D-47 | 2026-12-17 | Agent OS `PRD-TRD` §4-§6 promise the pending approval card stays answerable and an in-progress turn survives hydration/reload; busy discovery should surface a new assistant scope | The hospitality 08:26 run stalled at `PermissionAsked workspace.generateCode`: `hydrateConversation` dropped empty `streaming` assistant placeholders, so a new/refreshed browser lost the live turn and its approval card and busy discovery could not adopt it; pending approvals could sit outside the timeline viewport; startup left dead-process `streaming` rows dangling; `app_*`/`ui_*` tool names stayed underscored | Resolved | agent-os trust fixes follow-up

**D-47 -> Resolved 2026-12-17.** Kept in-progress streaming assistant turns during hydration, added a pinned approval strip above the composer with Allow once/Always/Reject, force-stick on new user/approval events and ResizeObserver content growth, marked dangling streaming placeholders interrupted on server startup, and canonicalized `ui_*`/`app_*` names and labels. Tests: UI hydration/pending-permission cases (171 UI tests total), `UI_CHECK_OK`, store startup-interrupt test, opencode canonical-name test.

    D-48 | 2026-12-17 | docs/features/agent-os/PRD-TRD-agent-os.md §6 promises each project's live assistant trace is independent and SSE events are the project's own persisted events | Execution scope ids (`s2`, `s4`) are reused in every project, but schema 17 keyed `agent_scopes.id` globally and `open_agent_scope` deleted/overwrote `agent_events` by `scope_id` alone; even after that, global SSE broadcast delivered every project's frames to every browser tab, `liveEvents` merged by scope id, and pending permission keys used only `(scope_id, call_id)` | Resolved | agent-os catalog settings follow-up

D-48 is the Test3 leak report: creating a new project and submitting prompt 1 immediately showed another running browser project's thoughts/trace and a `desktop webview did not acknowledge the UI command in time` row, then the shared `s2` rows vanished when the other project opened/sealed its own `s2`. Store schema 18 keys scopes/events/traces by `(session_id, scope_id)` (with a v17→v18 migration preserving rows), `StreamEvent` carries `sessionId` and the stream route filters to the route project's session, the UI reconnects/clears per project, and permission pending keys include the assistant session (reply route resolves the project's session).

**D-48 -> Resolved 2026-12-17.** Verified by: `cargo test -p fnscope-store --lib` (60 passed, including `reusing_a_scope_id_in_another_session_keeps_events_isolated`, `schema_seventeen_agent_rows_migrate_into_session_scoped_keys`, `forgetting_one_project_keeps_another_projects_scopes_with_the_same_id`), `cargo test -p fnscope-server --lib` (312 passed, including `assistant_stream_drops_another_projects_events_that_reuse_the_same_scope_id` and `agent::permission` 7 tests), UI 171 tests + `UI_CHECK_OK (154 source files)`, `cargo fmt --all -- --check`, `CULTURE_OK`.

    D-49 | 2026-12-18 | docs/features/agent-os/PRD-TRD-agent-os.md §3 promises `/api/agent/catalog` exposes the models/thinking of the active engine and the unified settings select model + thinking; the modal was one long scroll with no composer model control | The Layer 6 catalog only read the configured provider `/models` plus an OpenCode `/provider` cache that is empty until a sidecar turn, so the user saw one model and only `Default` thinking; OpenCode-native models could not be routed or persisted, and the modal was a single long scroll | Resolved | agent-model-picker

**D-49 -> Resolved 2026-12-18.** `agent/curated.rs` now parses `opencode models --verbose` (id, label, provider, zero-cost `free`, vision, canonical variants), merges it before provider `/models` with dedupe, and caches CLI discovery in `OpencodeManager::catalog_models` for 60 s (8 s bound). `ModelOption` is additively extended with `provider`, `source`, `free`; `CatalogCurrent` adds `source`. `ai.json`/`AiSettingsView`/`AiSettingsUpdate` gain additive `modelSource` (`provider`/`opencode`, omitted preserves). OpenCode native `provider/model` selections skip the `fnscope` provider config and pass native `providerID`/`modelID` plus `variant` in the prompt body. UI adds pure `ai/models.ts` helpers, shared `ModelBrowser` (search, Recent + provider groups, Free badges, variant flyout), a compact tabbed `AiSettingsDialog` (Model/Provider/Memory, fixed header/footer), and composer model + variant pills persisting immediately. Verified by targeted tests; full gate pending surface rebuild.

## Review rule (non-negotiable)

When a review finds a gap between a locked doc and the code, append the entry
to this file **before the next edit**. The next edit must not silently fix or
ignore the gap: it must name it first. An Open entry must be resolved in the
same commit that touches the named file. An entry whose fix rides in the same
diff is `Resolved`, not `Open`.

Never delete an entry to silence a check. Fix it, or record why it cannot be
fixed. Fix a stale reference instead of deleting the entry. New design is a
decision, not drift; file it as `Awaiting decision` with the exact question.
Do not author an entry that permits the change you are making in the same
diff — a surgical change cites a D-N that existed before it began.

## Why this exists

Drift is a gate in this repo (AGENTS.md). A build split across subagents only
stays coherent if a discovered mismatch is written down before anyone is
allowed to act on it. The log is the record of what was promised versus what
was shipped, and it is the proof that a later agent did not quietly rewrite
the promise.

- **D-P4-1 - tool names differ from the P4 wording.** The spec says `workspace.rescan` and
  `workspace.invoke`; the locked 0.16.4 catalog and UI already use `workspace.scanProject` and
  `workspace.invokeFn`. Decision: keep the contract names and make them real, rather than rename the
  public tool surface. No behavior gap.

    D-50 | 2026-12-18 | docs/contract/rust-api.md and docs/features/goal-concepts/PRD-TRD-goal-concepts.md promise project-scoped goals with user-owned revisions, detachable concepts and per-patch plans, plus clickable input/return type navigation | The store schema (18) has no goals, concepts, plans or goal state; the agent catalog has only blueprint tools and no goal/concept context; input/return type badges in ui/src/views/Panels.tsx render as inert text | Resolved | goal-concepts

**D-50 -> Resolved 2026-12-18.** The goal-concepts pack adds additive contract section 46, store schema 20 (goals, goal_revisions, skills, plans, plan_patches, project_goal_state), goal/skill/plan HTTP routes, CLI commands, the unified registry tools (goal.list/get/proposeEdit, skill.list/get, plan.list/get/upsert/delete), shared Goal workspace prompt context for every engine, the top-bar Goal dialog, and clickable type badges resolved to schema blocks. Verified by the goal-concepts store/server/agent/CLI/UI tests and the post-impl simulation.

    D-51 | 2026-12-18 | GRILL/PRD/contract §46 describe detachable planning guides and the user asked that concepts become skills discoverable by coding agents | The first implementation stored guides only in SQLite and called them concepts; OpenCode and other agents could not discover them as project skills, and the goal UI stayed reachable with zero projects | Resolved | goal-concepts

**D-51 -> Resolved 2026-12-18.** Renamed concept APIs/tables/UI to skills (store schema 20 migrates v19 concept rows and columns in place), materialized every project skill as `.agents/skills/<slug>/SKILL.md` on project create and skill create/update/list with cleanup on delete, added the builtin goal-planning workflow skill, and made the Goal workspace hidden outside an active project, project-labelled, Markdown write/preview, and clickable in function and draft type labels. Verified by `schema_twenty_*`, `skills_are_materialized_under_agent_skills_folder_and_cleaned_up`, `goal_skill_plan_routes_round_trip_and_map_errors`, `goal_skill_and_plan_subcommands_parse_imports_and_revisions`, UI 177 tests and post-impl simulation.

    D-52 | 2026-12-18 | GRILL/PRD/contract §46 previously injected the full active goal, skill instructions and every plan patch into the assistant prompt on every turn | Repeated full goal/skill/plan context spends input tokens on every prompt instead of letting agents read the project goal file when needed | Resolved | goal-concepts

**D-52 -> Resolved 2026-12-18.** Added `GOAL_FILE_PATH = ".agents/goals/GOAL.md"` and public `skill_slug`; store mutations (`create_goal`, `update_goal`, `approve_goal_edit`, `delete_goal`, `set_goal_state`) and `list_goals` sync the active approved goal into `.agents/goals/GOAL.md` (duplicate title heading stripped, constraints bullets) and remove it when no goal is active. `goal_context::render` now emits a compact pointer block (goal file path + title/revision, active skill file path, latest plan id/patch count, pending proposal count, rules) instead of repeating full goal text, skill instructions or patches; guidance names the goal file path and forbids editing it directly. Verified by `active_goal_is_materialized_at_agent_goal_file_and_cleared_without_one` and `renders_compact_goal_file_pointer_not_full_goal_text` / `renders_no_goal_and_no_plan_guidance`.

    D-53 | 2026-12-18 | GRILL/PRD contract §47 promise one clean shared composer for the Assistant panel and Live Operator, a 50,000-character server bound with explicit errors, persisted resize/drag geometry, and explicit `contextRefs` for project/view/schema/draft/function/file/goal/skill | The old docked composer and HUD duplicated forms and each imposed a 2,000-character `maxlength`; the server clipped questions at 2,000 characters, the HUD card had no persisted size or drag handle, and `AssistantRequest` had no explicit context targets, so no `@` picker or `/` commands existed | Resolved | composer-context

**D-53 -> Resolved 2026-12-18.** Added additive `ContextRef` and `AssistantRequest.contextRefs`, raised `MAX_QUESTION_CHARS` to 50,000 with explicit rejection instead of clipping, added `context_refs::resolve_context_refs` (dedupe then max 4, 12k shared budget, safe relative file paths, project/view/schema/draft/function/file/goal/skill and reserved `type`/`model` 400 until schema 21), and wired automatic selection/view/project context plus explicit priority through `AssistantProvider`. UI now uses one `AssistantComposer` in `AssistantPanel` and `LiveOperatorHud`, with grouped `@` picker, legacy `@mN`, `/plan` `/build` `/goal` `/skill` `/clear` `/clear-focus`, focus callbacks on mention selection, auto-grow textarea with counter only from 40,000 characters, persisted docked composer height and draggable/resizable viewport-clamped Live Operator card position/size. The annotations/types plan and its four refinements are locked in `docs/features/annotations-types/` for later phases; no store schema change ships in Phase 0.

    D-54 | 2026-12-18 | GRILL/PRD contract §46-§47 promise a focus-filtered `@` context picker and user-named skill folders/commands; docs previously said custom skill folders use the stable skill id (`skill-<hex>`), and the picker ignored canvas focus while `/skill` silently attached the active skill | User feedback after Phase 0 testing: clicking `@` showed the same list regardless of focus; `/skill` could not choose the custom `teach` skill and `/teach` did nothing; the created skill folder was `skill-000...` instead of `teach`; the user also asked what context size a file mention sends | Resolved | composer-context follow-up

**D-54 -> Resolved 2026-12-18.** `AssistantProvider` now computes focus-scoped `focusCandidates` (selected schema/draft/function plus relations, edges, files/neighbours; Node view schemas/drafts; map functions; view/project) and the `@` picker with an empty query shows only that focus list with a "type to search all context" hint while typed queries search all projects candidates. Slash mode lists each project skill as its own command (`/teach`, `/builtin-default` or name slug; `/skill` and `/skill <name>` aliases filter to skills) and selecting a skill attaches a `Skill · <name>` chip; the `/skill` static active-only command is removed. `skill_folder_slug` now uses the builtin id or the lowercased custom skill name, store validates unique names/slugs, renames move folders, and legacy id-named folders are removed on write. Context sizing already bounded: file target sends path + function list + first 4,000 characters (with explicit cap note), function context trims source at 12,000 chars, and all explicit targets share a 12,000-character block. Verified by server context_refs/store tests, UI tests and browser re-check.

    D-55 | 2026-12-18 | docs/features/annotations-types/PLAN.md and contract promise a Types / Models layer separate from Blueprint schemas with canonical kind `type`/alias `model`, source spans on steps and read CLI parity; previously the contract rejected type context targets and Step had no spans | No `type_definitions` store table, model, routes, UI or type context resolver existed; `type`/`model` refs returned the reserved-phase 400 and Phase 3 targeted patches had no span metadata | Resolved | annotations-types Phase 1

**D-55 -> Resolved 2026-12-18.** Schema 21 adds `type_definitions` (cascade/forget cleanup), `TypeDefinition` + `type_name_key`, store CRUD with unique names/ids, `/api/scopes/{id}/types` routes, `type list|show` CLI read parity, context_refs `type` (alias `model`) with schema cross-link, Goal workspace `Types / Models` tab and `@` picker group, and optional persisted `Step` line/endLine/codeHash spans filled by the TypeScript adapter. Verified by `type_definitions_crud_validate_names_and_are_forgotten_with_the_project`, `context_refs` resolution tests, workspace suites, UI 180 tests, and live browser/API checks.

    D-56 | 2026-12-18 | docs/features/annotations-types/PLAN.md and GRILL R1-R3 require user-owned annotations, `@annotation` exact counts, agents limited to planned proposals, resolved authority only verified apply or explicit user click, and a guard against direct-edit bypass | Annotations did not exist in schema, API, agent tools or UI; agents had no annotation reply surface and annotation turns had no write guard | Resolved | annotations-types Phase 2

**D-56 -> Resolved 2026-12-18.** Schema 22 adds `annotations` and `annotation_replies`; store enforces user creation, agent `planned` replies only on active annotations, `resolved_by` limited to `user`/`apply`, and never deletes resolved/dismissed history. Routes list/create/get/update/reply/resolve/dismiss/reopen; CLI `annotation list|show`; context ref `annotation` (`all` shows exact `showing X of Y open, Z stale` with cap 25, excludes resolved/dismissed; specific shows replies) with annotation-turn policy marker. Built-in annotation turns register only `tools_for_annotation_turn()` (writes, schema mutations, terminal.run, MCP and delegation hard-blocked) and advertise only read plus `annotation.reply`; OpenCode native `bash` stays a clearly documented policy-level guard via the prompt policy block (not an OS hard block). UI Annotations tab supports filters, create, replies, explicit Resolve/Dismiss/Reopen, and Send to assistant chip+prompt without auto-send. Verified by store/context/tool tests, UI tests, and browser/API checks.

    D-57 | 2026-12-18 | docs/features/annotations-types/PLAN.md and GRILL R1/R4 require a separate Change Blueprint preview/apply/promotion flow, targeted span/hunk replacements against base hashes instead of full-file rewrites, always generating previews for annotation-driven edits, and read-only CLI parity | No schema 23 tables/routes/UI/CLI existed; no guarded apply/rescan or verified annotation resolution path | Resolved | annotations-types Phase 3

**D-57 -> Resolved 2026-12-18.** Schema 23 adds `change_blueprints` and `change_blueprint_patches`; `ChangePatch` uses targeted `filePath/baseHash/startLine/endLine/oldText/replacement` with `deny_unknown_fields` (rejects full-file `content` rewrites). Preview route always stores `preview` (compact one-item preview is a normal preview), reads files, rejects full-file rewrites, validates exact/line-matched hunks and fills base hash. Apply validates every patch before writing, marks stale on hash/hunk mismatch with no file changes, writes only targeted spans, rescans via `filesystem::rescan`, marks applied and resolves linked annotations with `resolvedBy: "apply"`; promote requires applied; reject accepts preview/stale only. CLI `change list|show` read-only; no agent apply/promote tools. UI Change Blueprints panel in Annotations tab creates previews and offers Apply/Reject/Promote with compact patch display. Verified by store/changes tests, UI tests, and browser/API apply walkthrough.

    D-58 | 2026-12-18 | The approved annotations plan requires annotating on top of elements in Story, 1-Hop, Split, Raw and Node, but the implementation only offered creation inside the Goal workspace Annotations tab; the composer `@` picker portal (z-120) also floated an empty "No matching command." banner above opened modals | In-place annotation affordances were missing from every view element, and picker z-index/outside-dismiss was absent | Resolved | annotations-types follow-up

**D-58 -> Resolved 2026-12-18.** Added shared `AnnotationsProvider`, `AnnotateTargetButton` (with active count badge, drag-safe stopPropagation) and anchored `AnnotationPopover` (active annotations for exact target with quick Resolve/Dismiss + quick note create + overview link). Buttons sit on Node function/schema/draft cards + ModelsStrip type chips, Story function HeaderCard/SchemaStory/ScopeStory/DraftStory, 1-Hop function/schema/draft panes and caller/callee cards, Split/Raw via InspectSwitcher + Raw target button, inspector headers, and Types rows. Composer picker z-index lowered to 70 and closes on outside pointerdown. Verified by UI build/tests and browser annotate-from-Node/Story/Map/Raw/Split and popover-over-modal checks.

    D-59 | 2026-12-18 | In-view annotation popover showed Resolve/Dismiss but no Send to assistant, requiring a trip to the overview; Send to assistant did not open the assistant drawer, and from a modal the drawer stayed behind it | Popover action row lacked Send; annotation-to-assistant event only filled composer state without calling openAssistant, and openAssistant did not close Goal workspace | Resolved | annotations-types follow-up

**D-59 -> Resolved 2026-12-18.** Added Send to assistant to every active annotation row in the in-view popover; it closes the popover, dispatches the existing annotation-to-assistant chip+prompt event, and AssistantProvider now accepts `onOpenAssistant` (App passes `openAssistant`) so the drawer opens automatically. `openAssistantAt` now closes Goal workspace before opening the drawer, so sending from the overview modal reveals the filled assistant composer instead of leaving it behind the modal. Verified by UI build/tests and browser popover/overview send flow.

    D-60 | 2026-12-18 | User feedback requires visible annotation IDs, showing when an annotation was actually sent / assistant is working on it, and giving the assistant power to mark it in progress | Annotations had no `in_progress` state or sent/working indication; only open/stale/resolved/dismissed existed and agents had no mark-in-progress tool | Resolved | annotations-types follow-up

**D-60 -> Resolved 2026-12-18.** Added `in_progress` annotation status + `inProgress` counts (`active = open+stale+inProgress`), store/route `POST /annotations/{id}/in-progress`, server auto-marking for accepted assistant turns with annotation context (open/stale only), UI marking on actual send plus live refresh, `"In progress"` badge/labels, visible annotation IDs in popover and overview rows, and agent tool `annotation.markInProgress` (no resolve/dismiss). Workspace menu restructure tracked separately in D-61.

    D-61 | 2026-12-18 | User feedback found annotations/types nested under the top-bar "Goal" button confusing and asked for a Goal / Annotation / Skill dropdown | Top bar exposed a single Goal workspace button with all sections as modal tabs | Resolved | annotations-types follow-up

**D-61 -> Resolved 2026-12-18.** Replaced `onOpenGoal` with `onOpenWorkspace`; TopBar now renders a `Workspace` dropdown (aria-label `Workspace menu`) with Goal, Annotations, Skills, Types / Models and Plan by patch items, each opening the project workspace directly on that tab. The workspace modal remains the shared overview shell.

    D-62 | 2026-12-18 | GRILL/PRD contract §47 and the user-approved design promise a floating round Live Operator checkpoint whose expanded composer/reply surface stays attached, with the composer pinned at the bottom and vertically resizable | Phase 0 shipped a detached fixed card with header drag handle, corner resize, `liveOperatorCardPos`/`liveOperatorSize` and one scrolling body that let replies push the composer away; the user rejected the "caged container" | Resolved | composer-context fix

**D-62 -> Resolved 2026-12-18.** Restored the checkpoint-attached panel in `LiveOperatorHud`: the round checkpoint is the only drag anchor and click target; the expanded surface sits beside it using `hudPanelLayout` (side with more room, width clamped 160..420/560, flips below when under 220 px above, max height clamped to viewport margins); only the upper reply/progress area scrolls so `AssistantComposer` stays pinned at the bottom. The floating composer's own top grip drags vertically and persists `liveOperatorComposerHeight` (0 = auto, 64..360, double-click reset). Removed `liveOperatorCardPos`, `liveOperatorSize`, `HudSize`, card fit/clamp helpers and old composer row helpers; tests and docs updated.

    D-63 | 2026-12-19 | docs/contract/rust-api.md:1908-1910 says `upsertSchema`/`upsertDraft` return the full saved record and `wireEdge` returns `{ id, fnId, target, kind, label }` | The MCP tool observations now return compact echoes (`{status, schemaId, name, fieldCount, relationCount}`, `{status, fnId, name, stepCount, edgeCount}`, `{fnId, name, edgeId, targetKind, targetId, kind}`) to cut prompt growth; the store and HTTP records are unchanged | Resolved | token-quick-wins

**D-63 -> Resolved 2026-12-19.** Verified by: contract §54 documents the compact MCP observation payloads as superseding the §35 bullet; `mutation_echoes_stay_compact` in `crates/fnscope-server/src/agent/tools/blueprint.rs` asserts the new shapes.

    D-64 | 2026-12-21 | docs/contract/rust-api.md §50/§54 promised honest reply metadata: `input` shown as uncached, reasoning as a subset detail, and streamed usage read when the provider sends it | The UI added reasoning to output and printed raw prompt tokens beside cached ones (double counting both subsets); streaming requests never asked for the final usage frame; a partial usage frame replaced earlier counts wholesale | Resolved | built-in-assistant-parity

**D-64 -> Resolved 2026-12-21.** Verified by: `stream_request_asks_for_the_final_usage_frame`, `stream_usage_frames_merge_field_by_field`, `usage_only_final_frame_is_read` and `openai_usage_normalizes_inclusive_subsets_to_disjoint_buckets` in `crates/fnscope-server/src/assistant.rs`; `npm --prefix ui test` reply-meta expectations; contract §50/§54 rewritten to the disjoint-bucket convention.

    D-65 | 2026-12-21 | The AI settings model picker should save a model id that the configured endpoint accepts | The picker saved `opencode/subq-savant-1.4-free` while the configured OpenCode Go endpoint rejects provider-prefixed ids (HTTP 400); the bare `subq-savant-1.4-free` returns 200. The built-in engine sends the saved id verbatim | Open | built-in-assistant-parity

    D-66 | 2026-12-22 | docs/contract/rust-api.md §30 said "The provider request uses `max_tokens: 4096`" | §50 and `crates/fnscope-server/src/assistant.rs` use the 32k default output ceiling, overridable by `FNSCOPE_MAX_OUTPUT_TOKENS`; §30 was stale after W7 | Resolved | built-in-assistant-parity

**D-66 -> Resolved 2026-12-22.** Verified by: §30 now points to the §50 output ceiling and the env override; `parse_output_limit`/`max_answer_tokens()` in `crates/fnscope-server/src/assistant.rs` cover the override.

    D-67 | 2026-12-23 | PRD-TRD-native-code-mode.md:50 says "with no live UI it fails closed as `permission_unavailable`"; :72 says "exactly one tool, `code.run`, returns on the same MCP URL, with no `fnscope_*` name"; :231-234 says nested calls ask `ServerPermission`; GRILL-native-code-mode.txt:137-142 says the OpenCode MCP endpoint lists only `code.run`; PRD:225-229 accepts only the host-lane network residual | (1) `code_mode.rs:752-809` persists `PermissionAsked` and waits, and `permission.rs:238-253` rejects on a 600 s timeout - no `permission_unavailable` string exists in `crates/`; (2) `crates/fnscope-cli/src/mcp.rs:900` builds the legacy list and :1087-1110 appends the native list, so the stdio front-end advertises legacy tools plus `code.run`; (3) `mcp_bridge.rs:219-230` falls back to `McpContext.mode`/`access`, and `lib.rs:2315-2333` sets mode from the scope row with `access: "full"`, because the MCP JSON-RPC route carries neither field; (4) `code_mode.rs:12-15` records that Node's permission model does not restrict sockets, so only the container lane gets `--network=none`; (5) the A/B run hit the codegen stub fallback and wrote `hospitality/hotel-controller.ts` by hand | Open | native-code-mode

D-67 note: (3) and (4) are policy residuals recorded for a decision - the MCP JSON-RPC route has no mode/access fields by design, and the host-lane network limit is accepted in the PRD Architecture Notes. (1), (2) and (5) are open behavior gaps.

D-67 note (2026-12-23, critic remediation): (1) is fixed - an attached SSE stream is now counted in `agent/stream.rs`, and `code_mode.rs` fails closed with `permission_unavailable` before persisting an approval prompt when no UI stream is attached (tests: `sse_client_guard_counts_attached_streams_until_dropped`, `limited_access_without_a_live_ui_fails_closed_as_permission_unavailable`). (2) is fixed for Code Mode - `fnscope mcp` exposes only `code.run` and rejects legacy names when the active server catalog is exactly `code.run` (tests in `mcp.rs`); legacy mcp/cli/both surfaces still merge as before. (5) stays open (codegen parity debt outside this pack). (3) and (4) stay open as accepted policy residuals; the Node host lane also remains defense-in-depth only (heap cap, process/network-global guards, process-tree kill), not a hard sandbox.

D-67 note (2026-12-23, QuickJS upgrade): the Node runtime is gone from Code Mode, so (1), (2) and (4) are superseded rather than merely accepted - the script runs in an embedded QuickJS engine with no host filesystem, network, child-process or module-loader surface (tests in `code_mode.rs`), the `fnscope mcp` stdio front-end exposes only `code.run` when the catalog is code-only, and limited access with no attached SSE client fails closed as `permission_unavailable`. (3) remains the MCP JSON-RPC policy residual and (5) remains codegen parity debt outside this pack. D-68 records the post-upgrade limits.

    D-68 | 2026-12-23 | docs/contract/rust-api.md §55 and docs/features/native-code-mode/PRD-TRD-native-code-mode.md now describe the embedded QuickJS Code Mode runtime | Post-upgrade limits: (1) the MCP JSON-RPC route carries no mode/access fields, so it uses the scope row's mode and full access; (2) Code Mode executes JavaScript only - TypeScript is rejected, not stripped; (3) the registry-generated signature index is 4,925 chars and the full description 5,972 build / 5,977 plan against a 6,000-char budget (28 and 23 chars of headroom; the live v6 server rendered 5,739 chars with a 4,692-char index), so external MCP tools added to the registry can overflow it and force prose/type trimming; (4) rquickjs 0.15.0 compiles QuickJS from source, so every build lane needs a C compiler (cc); (5) Node is no longer used by Code Mode but runner/node.rs still requires Node 22+ for workspace.invokeFn; (6) the A/B hotel rerun on QuickJS is complete (v6: 17 steps, 168,217 tokens, 448,094 ms, 1 rescan, sealed final) but still misses the 3-6 step target; codegen stub parity and the missing workspace.read_file return hint remain open debt | Open | native-code-mode

D-67 note (2026-12-23, A/B v6): item (5) remains open. In v6 `workspace.generateCode({dryRun:true})` planned only `models.txt` and `hospitality.txt`, so the model hand-wrote `src/models.ts`, `src/hospitality.ts` and `src/hotelController.ts` in a 7,088-char script and later fixed a `./models.ts` extension and `import type` lines (one `patch_file` failed). `workspace.read_file` also has no return hint (`->{text,...}`) because the plan description has only 23 chars of headroom; two scripts guessed a string/`.content` return and failed. Codegen parity and the read-file hint stay outside-pack debt.

D-68 note (2026-12-23, read_file hint + fnscope-code skill): the read_file-hint part of item (6) is closed - `return_hint` now appends `->{path,text,truncated}` for `workspace.read_file`, and the built-in read-only `fnscope-code` skill (4,463 chars, `CODE_SKILL_ID`, surfaced only in code mode) documents `{path,lines,offset,limit,truncated,text,root}` plus the other recipes/gotchas. The canonical recipe moved out of `code.run` into that skill. Item (3) is superseded by: fixture index 4,949 chars, description 5,659 build / 5,664 plan (341/336 headroom); applying the current manifest to the captured v6 catalog gives 5,426/5,431 (4,716 index + 708 prose, a derivation, not a new server render). `skill.get` now returns `{skill, truncated}`. Codegen stub parity (D-67 item 5) stays open; the rest of D-68 still stands.

    D-69 | 2026-12-23 | A live MCP session keeps its scope URL resolvable for the whole assistant turn (`opencode.rs` builds `{base}/api/scopes/{project_scope_id}/agent/mcp`) | Mid-session, `ScopeRegistry::refresh_from_store` (`workspace.rs`) replaces the compat scope id `default` with `project-<hash>`; every later MCP call returns `unknown scope: default` and the model falls back to shell/curl debugging (observed on the MCP hotel arm; the OpenCode sidecar config `/tmp/fnscope-opencode/default/opencode.json` kept the old URL). Refresh also fails entirely while any stored project root is missing (`resolving project root /tmp/builtin-parity/final-mcp-opencode`). Worked around for the A/B by refreshing before the run and clearing the sidecar; no code fix yet | Open | native-code-mode

D-69 note (2026-12-23, MCP hotel arm): the first attempt lost its scope binding mid-run and spent the turn on curl probes, so it was stopped. The arm was rerun after `POST /api/workspace/refresh` (registry ids stable at `project-...`) and clearing `/tmp/fnscope-opencode`; the rerun passed the live test with 28 actions and no failed actions. The arms are recorded in `.reports/native-code-mode/verification.md`.

    D-70 | 2026-12-24 | docs/contract/rust-api.md:1550-1551 says "`terminal.run` and `terminal.send` join the destructive set, while `terminal.read` stays read-only"; :3194-3198 says "`mode: \"plan\"` rejects a mutating call with 403; `opencode::tool_is_mutating` accepts both canonical dotted names ... and OpenCode/MCP underscore names" | `crates/fnscope-server/src/agent/opencode.rs:1638` classified only file writes/patches, codegen, blueprint mutations and `terminal.run`; `annotation.reply`, `annotation.markInProgress`, `terminal.send`, `workspace.applyFix`, `flow.run`, `task` and live `workspace.invokeFn` read as non-mutating, so plan mode allowed them and limited access skipped approval (and `opencode_permission_config` derived asks from the same gap) | Resolved | feature/watcher-hardening

**D-70 -> Resolved 2026-12-24.** Verified by: commit `f6bd7d3` classifies the missing tools as mutating and adds one ask per mutating catalog tool; commit `41c64d8` adds the canonical `catalog::is_mutating` override in `permission.rs` plan/limited gates plus `plan_mode_denies_blueprint_mutations_regardless_of_access`, `limited_access_asks_before_mutations_and_dangerous_shells` and `every_mutating_catalog_tool_asks_in_the_opencode_permission_config`. `cargo test -p fnscope-server --lib -- --test-threads=1` -> 442 passed, 0 failed.

    D-71 | 2026-12-24 | docs/contract/rust-api.md:3338-3340 says the REST dispatcher accepts `mode`/`access` and the MCP JSON-RPC route uses the scope row's mode, so the same permission policy applies | The MCP JSON-RPC route in `crates/fnscope-server/src/agent/mcp_bridge.rs` wrapped every call in `AllowAll`, so plan mode over MCP could still mutate; transport policy was bypassed | Resolved | feature/watcher-hardening

**D-71 -> Resolved 2026-12-24.** Verified by: commit `4850db4` replaces `AllowAll` with `ServerPermission`; commit `41c64d8` makes the stateless route headless. Tests `plan_mode_over_the_mcp_route_denies_mutations_and_keeps_reads` and `limited_access_without_a_live_ui_fails_closed_over_the_mcp_route` pass.

    D-72 | 2026-12-24 | docs/features/native-code-mode/PRD-TRD-native-code-mode.md:47-51 says limited access with no live UI "fails closed as `permission_unavailable`"; docs/contract/rust-api.md:3319-3320 says "With no live SSE client the host fails closed with `permission_unavailable` instead of publishing an unanswerable prompt" | Only `code_mode.rs` checked for a live SSE stream; `ServerPermission::ask` in `permission.rs` blocked for the 600 s approval timeout with no UI, and the OpenCode `Effect::Ask` handler also waited on an unanswerable prompt | Resolved | feature/watcher-hardening

**D-72 -> Resolved 2026-12-24.** Verified by: commit `41c64d8` adds `approvals_available()` (not headless and at least one live SSE client), fails `ask()` closed immediately with `permission_unavailable`, adds `headless` to `CodeContext`/`McpContext`, maps the rejection to error kind `permission_unavailable` in `fnscope-agent/src/tool.rs`, and fails OpenCode asks closed. Tests `approvals_fail_closed_without_a_live_ui_and_always_for_headless_gates`, `headless_code_mode_fails_closed_even_beside_a_live_ui`, `limited_opencode_ask_fails_closed_without_a_live_ui` and `dispatcher_preserves_the_permission_unavailable_error_kind` pass; `cargo test -p fnscope-agent --lib` -> 74 passed.

    D-73 | 2026-12-24 | docs/contract/rust-api.md:3037-3039 stores `allowed_tools_json` on every watcher profile, and :3071-3073 says the LLM watcher wake is read-only via plan mode plus limited access; docs/features/watcher-orchestration/PLAN-watcher-implementation.md:46-52 requires per-session `allowedTools` + `readOnly` enforcement | `watcher_profiles.allowed_tools_json` is stored and echoed by `watchers.rs:305` but nothing consults it: `ServerPermission` (`crates/fnscope-server/src/agent/permission.rs:79-88`) has no allowlist or hard read-only flag, and `code_manifest.rs` renders every registry tool rather than filtering the signature index | Open | watcher-orchestration

    D-74 | 2026-12-24 | docs/features/watcher-orchestration/PRD-TRD-watcher-orchestration.md:80-82 says the manual run "creates/updates the `watcher:<id>` `agent_sessions` row, runs one turn with `mode = plan`, `access = limited` ... parses it leniently" | `crates/fnscope-server/src/watchers.rs:222-256` runs only deterministic checks and always returns `session_id: None`; no watcher session can exist because `crates/fnscope-store/src/lib.rs:781-789` declares `assistant_sessions.scope_id TEXT NOT NULL UNIQUE`, which blocks a persistent `watcher:<id>` session beside `main` (schema 28 work is planned) | Open | watcher-orchestration

    D-75 | 2026-12-24 | docs/features/watcher-orchestration/BRIEF-watcher-direction.md:44 defers OpenCode watcher execution until "OpenCode sidecar isolation (per-session denies, not `*: allow`)" exists | `crates/fnscope-server/src/agent/opencode.rs:961-978` still builds a shared config beginning with `\"*\": \"allow\"` and adds asks per mutating tool; isolation is per server, not per session, so a watcher cannot run alongside a full-access main session with its own deny policy yet | Open | watcher-orchestration

    D-76 | 2026-12-24 | docs/contract/rust-api.md:2717-2718 says "`resolvedBy` is only `user` or `apply`; agents can never resolve, dismiss or edit annotations", and :2750-2751 says agent tools are `annotation.list`, `annotation.get`, `annotation.reply` (planned only; no resolve/edit tool) | The watcher requirement needs a durable agent-authored "do this later" note, and `PLAN-watcher-implementation.md:67-80` proposes `annotation.note` plus limited status updates; no such tool exists and the locked annotation-authority rule forbids agent-created/edited annotations | Awaiting decision | watcher-orchestration

D-76 question: may agents create annotation notes (`annotation.note`) and, if so, may they set status `open`/`in_progress` only on agent-authored annotations while humans keep `resolved`/`dismissed`?

    D-77 | 2026-12-24 | docs/STATUS.md:1 says "# fnscope — Current state (updated 2026-12-13)" and its banner describes v0.18.0 | `main` is at v0.20.0 (`76f0559`, 2026-12-23) with session-tree, watchers and built-in parity packs beyond that banner | Open | docs/orchestrator

    D-78 | 2026-12-24 | docs/contract/rust-api.md:232 said "watcher polls a directory fingerprint every 500ms" while :2946 says "750 ms filtered metadata poll" | `crates/fnscope-server/src/watcher.rs:15` uses `Duration::from_millis(750)` | Resolved | feature/watcher-hardening

**D-78 -> Resolved 2026-12-24.** Verified by: corrected `docs/contract/rust-api.md:232` to 750ms to match `watcher.rs:15` and §51; grep for 500ms poll text in `docs/contract/rust-api.md` returns no remaining hit.

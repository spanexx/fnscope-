# Orchestrator board — workspace-ui

Goal ledger: `.reports/goal-workspace-ui.md`
Worktree: `~/.config/superpowers/worktrees/fnscope/feature-workspace-ui`
Branch: `feature/workspace-ui`

Status: **discovery wave** — no implementation until the GRILL is locked.

## Wave 0 — discovery (running)

| ID | Job | Agent | Model | Owned / read scope | Status |
|---|---|---|---|---|---|
| S1 | UI architecture and port surface | `scout` | DeepSeek `#max` → Hy4 `#high` fallback | `ui/`, `fnscope_ui.tsx` | complete (Hy4) |
| S2 | Server, manifest and real scope model | `scout` | DeepSeek Flash Free `#max` | `crates/fnscope-server`, core/model, CLI | complete |
| S3 | Wireframe acceptance inventory | `scout` | DeepSeek Flash Free `#max` | `wireframe/fnscope-workspace/` | complete |
| S4 | Process, gates and guardrails | `scout` | DeepSeek `#max` → Hy4 `#high` fallback | `docs/features/`, scripts, tests | complete (Hy4) |
| S5 | Public product, UX and security extension points | `scout` | DeepSeek Flash Free `#max` | prototype + UI + docs | complete |

Pack docs: GRILL/PRD-TRD/IMPL locked; independent critic review confirmed
`NO_REMAINING_BLOCKERS` on Hy4 after the MiMo free-tier limit. Phase 0 guardrails, UI checks,
contract check, and culture gate are green. Docs commit next, then job worktrees.

## Planned waves

| Wave | Deliverable | Gate |
|---|---|---|
| 1 | Discovery, GRILL/PRD-TRD/IMPL, Phase 0 guardrails | Docs locked; critic fixes applied |
| 2 | Real scope registry + additive API; CLI workspace config | API tests + review |
| 3 | UI foundation: theme tokens, shell, layout, state, primitives | Source check + review |
| 4 | Explorer: scopes, entry points, module tree, search, breadcrumb | Source check + review |
| 5 | Canvas: Story, 1-Hop, Split, Raw | Source check + review |
| 6 | Invoke drawer | Source check + review |
| 7 | Accessibility, responsive, shortcuts, offline polish | Build + browser audit |
| 8 | Post-impl sim, drift check, reconcile, full gate | PR-ready evidence |

Workers never build `ui/dist`; the orchestrator runs `bash ui/build.sh` after integration.
Waves 4–6 are parallel only because they own disjoint directories.

## Running implementation jobs

| Job | Work | Worktree / branch | Model | Status |
|---|---|---|---|---|
| J1 | Server scope registry + scoped API | `~/.config/superpowers/worktrees/fnscope/feature-scope-server` / `feature/scope-server` | paid fallback `opencode-go/deepseek-v4.1-flash` | complete / integrated `9426b5b` + `efaab96`; review PASS |
| J2 | UI shell, theme, API, state, primitives | `~/.config/superpowers/worktrees/fnscope/feature-ui-foundation` / `feature/ui-foundation` | paid fallback `opencode-go/deepseek-v4.1-flash` | complete / integrated `e584433` + `9c0e6c9`; review PASS |
| J3 | Two-scope workspace fixture | `~/.config/superpowers/worktrees/fnscope/feature-workspace-fixtures` / `feature/workspace-fixtures` | paid fallback | complete / integrated `681c691`; review PASS |

Gate on the integrated tree: `ALL_TESTS_OK`, `CULTURE_OK`, `UI_CHECK_OK`, `UI_TEST_OK`,
`UI_CONTRACT_OK`, `SERVER_SMOKE_OK`; 26 server tests; `ui/dist` rebuilt. D-8 closed.

Next wave: CLI workspace config; explorer; Story/1-Hop/Split/Raw; invoke drawer; then
accessibility/polish and acceptance.

## Wave 2 — running

| Job | Work | Worktree / branch | Model | Status |
|---|---|---|---|---|
| J4 | CLI workspace config + multi-scope scan/watch | `~/.config/superpowers/worktrees/fnscope/feature-workspace-cli` / `feature/workspace-cli` | paid fallback | running |
| J5 | Entry-point/module/search explorer | `~/.config/superpowers/worktrees/fnscope/feature-ui-explorer` / `feature/ui-explorer` | Hy4 no-op → paid retry | paid retry running |
| J6 | Story / 1-Hop / Split / Raw views | `~/.config/superpowers/worktrees/fnscope/feature-ui-views` / `feature/ui-views` | Hy4 partial → paid continuation | 4/10 files written; paid continuation running |
| J7 | Invoke drawer + real trace | `~/.config/superpowers/worktrees/fnscope/feature-ui-invoke` / `feature/ui-invoke` | Hy4 no-op → paid retry | paid retry running |

Baseline: `ea10b09`. Each job owns a disjoint directory; none may edit `App.tsx` o
`ui/dist`. The orchestrator wires the modules after review.

Free-tier implementation failed before any edit; the paid fallback is the documented last-resort
lane. Keep paid concurrency limited and integrate one reviewed commit at a time.

## Shared locks

- `docs/contract/rust-api.md`
- `docs/STATUS.md`, `docs/drift.md`
- `Cargo.toml`, `Cargo.lock`
- `docs/features/workspace-ui/`
- `ui/` entry points and build config — one owner at a time
- server router/schema and scope registry — one owner at a time

## Rules

- One writer to main: the orchestrator.
- Workers get disjoint file sets and their own worktrees.
- Every worker report is graded in `docs/workflows/model-scorecard.md`.
- Every code diff gets `review`; high-risk/contract changes also get `critic`.
- No model inheritance; every child has an explicit model.

## Wave 3 — integrated and audited (2026-11-27)

| Job | Commit / state | Review | Notes |
|---|---|---|---|
| J4 CLI workspace config | `f6dcb08` | PASS | 26 CLI tests; workspace scan/watch; call-edge proof `8c4f1d4` |
| J5 Explorer | `a893f92` | PASS | entry points, module tree, search, trail helpers |
| J6 Views | `8cdff1c` + `f2c0bb0` | PASS | fixed duplicate callee parentheses |
| J7 Invoke drawer | `c4f97f4` | PASS | real trace, token/abort guard, honest mode labels |
| Integration | `47f22ca` | orchestrator | shell wired to Explorer/CanvasViews/InvokeDrawer; placeholders removed |
| Guardrails | `19a089c`, `7f8e057`, `8c4f1d4` | culture gate | scope-route smoke, test-only path waivers, call-edge test |
| CSP + mobile polish | `d3cf48a` | audit | served `/theme.js`, mobile view menu, separator fixes |
| Browser audit | `.reports/ui-workspace-audit.md` | orchestrator | 375/768/1440 measurements + screenshots |

Gate on the integrated tree: `ALL_TESTS_OK`, `CULTURE_OK`, `UI_CHECK_OK`, `UI_TEST_OK` (5),
`WORKSPACE_SIM_OK`, `UI_CONTRACT_OK`. D-7 and D-9…D-12 resolved.

Next: docs commit, then the human PR/merge gate. `main` untouched; no push.

## Post-audit type-scale fix (2026-11-27)

The user reported the UI was unreadable at 100% on a real coordinator project. The type scale was
raised once across all 25 affected UI files, with the 375px wordmark/search/caller-name
regressions fixed and the audit screenshots recaptured. Gates: `UI_CHECK_OK`, 5 UI tests, 270 Rust
tests, `ALL_TESTS_OK`, `CULTURE_OK`. This is the last change before the PR gate.

## Serial takeover — 2026-12-07

Lane: one orchestrator in the integration worktree. `runner/mod.rs` is a shared serial lock, and the
user asked for sequential delivery, so no parallel wave or worktree was used for this run.

| ID | Job | Status |
| --- | --- | --- |
| N0 | Compact Invoke drawer, expand/collapse, live run replay | complete `85966b2` |
| N1 | Node receiver/constructor support | complete `bcfacc1` |
| N2 | Go harness, fixtures and tests | complete `e530c7b` |
| N3 | Rust harness, fixtures and tests | complete `788c1c1` |
| N4 | Docker/Podman sandbox architecture plan | complete; docs only |
| N5 | Final full gate and 0.9.0 release | complete `9f3395f` / `e6b33a3`; release run `47739150676` |
| N6 | Container sandbox implementation + wider Go/Rust/Node harnesses + Windows caps | complete `2d4d83f` |
| N7 | `FnRecord.className`, drawer drafts, NDJSON run stages | complete `994e472`, `ea1c8c5` |
| N8 | 0.10.0 gate, release and publication | complete `900a9e2` (tag `v0.10.0`), docs `61edc22`; release run `47748959972` |
| N9 | Flashcards JSON explorer replaces text previews | complete `0ee9516` on `main` |
| N10 | Explicit input/trace IDs + Node reachability view | complete `ae4aedb`, `6598ff3`; merged `cb1801f` |
| N11 | Node canvas refinement: full height, zoom/pan, compact cards, focusable hover details, Story button/leaf double-click | complete on `main` |
| N12 | Collision-free hover placement and scroll/focus isolation | complete on `main`; shipped in `0.11.1` |
| N13 | Release `0.11.0` + `0.11.1` | complete; runs `47770185822` and `47770990292` green |
| N14 | Tauri MVP desktop wrapper + installer workflows | complete; merged `fd3cbd4`; CI `47930070703`, Desktop `47930104702` green |

All jobs stayed in the integration worktree because they all touch `runner/mod.rs`, the runne
registry, or the shared feature pack. No worker committed or pushed. The 0.10.0 branch is merged
into `main` (`ae62d84`) and the published tag is `v0.10.0`. N10 is additive and unreleased.

## Feature 1 — blueprint-project (2026-12-08)

Worktree: `fnscope-worktrees/fnscope/feature-blueprint-project`, branch
`feature/blueprint-project`, base `aeab9d6`. One orchestrator; workers wrote files only
(no commits, no cargo), per `AGENTS.md`; the orchestrator ran every gate.

| Job | Work | Model | Status |
|---|---|---|---|
| S1–S4 | Store, server, CLI/MCP, UI seam scouts | Haiku 5.5 / GPT-6 Luna | complete; file:line maps in the run log |
| P2 | `ProjectBlueprint`, store schema 4, create/blueprint, active-server file | DeepSeek V4 Pro | complete; review found data-loss bug, fixed |
| P3 | create/env/blueprint routes, env probe, scope descriptor, `server.json` | DeepSeek V4 Pro | complete; one borrow fix by orchestrator |
| P4 | CLI `create`/`env`/`mcp`, forwarding, JSON-RPC, tests | DeepSeek V4 Pro | complete; ureq API + path fixes by orchestrator |
| P5 | New Project dialog, presets, empty-store welcome, 3 s poll | Haiku 5.5 | complete |
| R1 | Store/server source audit | Haiku 5.5 | PASS WITH FIXES; 1 HIGH + 3 MEDIUM fixed |
| R2 | CLI/MCP/UI source audit | GPT-6 Luna | FAIL; 1 BLOCKER + 3 HIGH fixed |
| C1 | Topology/process critic | MiMo V2.6 Pro | BLOCKERS/CONCERNS; wire-format docs, fallback, sim gaps fixed |

Gate on the fixed tree: `cargo fmt --check`, 405 Rust tests, 27 UI tests,
`UI_CHECK_OK (89 source files)`, `CULTURE_OK`, `BLUEPRINT_SIM_OK`. Browser check and final
commit follow. Drift D-16 closed with the empty-list fix.

## Feature 2 — schema-model (2026-12-08)

Worktree: `fnscope-worktrees/fnscope/feature-schema-model`, branch
`feature/schema-model`, base `7b65a29`. One orchestrator, serial lane: server depends on the
store, CLI/MCP depends on the routes, so a parallel wave would have conflicted.

| Job | Work | Model | Status |
|---|---|---|---|
| P1 | Contract §18, status and pack docs | orchestrator | complete |
| P2 | `SchemaRecord`/`SchemaField`/`SchemaRelation`, ids, validation | orchestrator | complete |
| P3 | Store schema 5, CRUD, target checks, migration, forget, re-scan | orchestrator | complete |
| P4 | Four scoped routes, status mapping, registry refresh | orchestrator | complete |
| P5 | CLI `schema` group, forwarding, MCP tools | orchestrator | complete |
| P6 | Post-impl sim, VERIFY, README, drift review, gate | orchestrator | complete; merged `1bb83ae` |

Gate: `cargo fmt --check`, 422 Rust tests (model 20, store 19, server 113, CLI 58),
27 UI tests, `UI_CHECK_OK (89 source files)`, `CULTURE_OK`, `SCHEMA_SIM_OK`.
The pre-impl preview was reconciled into `simulate.sh` and removed.
PR #2 squash-merged as `1bb83ae` on 2026-12-08; the feature worktree was removed.
Exception recorded: the orchestrator implemented serially instead of a worker wave because the
crate dependency chain is linear; the fast-mode worktree exception was used for isolation only.

## Feature 3 — schema-blocks (2026-12-09)

Worktree: `fnscope-worktrees/fnscope/feature-schema-blocks`, branch
`feature/schema-blocks`, base `360a84f`. Serial UI lane; Rust is unchanged from Feature 2.

| Job | Work | Status |
|---|---|---|
| U1 | Types, schema API client, helpers + 7 UI tests | complete |
| U2 | App schema poll/status, empty-project readiness, Explorer action | complete |
| U3 | Schema region on Node view, cards/ports/wires, shared Fit | complete |
| U4 | Schema inspector: fields, constraints, relations, 409 delete | complete |
| U5 | Drag wiring, wire edit/remove, live sync, optimistic writes | complete |
| U5b | Freeform per-scope positions, multi-select, detach/re-route, verdicts, rollback | complete |
| U6 | Sim, browser audit, drift, gate, commit | complete; merged `0dc2258`, PR #3 |

Gate: 422 Rust tests, 34 UI tests, `UI_CHECK_OK (92 source files)`, `CULTURE_OK`,
`SCHEMA_BLOCKS_SIM_OK`. Addendum folded in before commit; browser evidence covers
freeform drag persistence, multi-drag, duplicate/warning verdicts, rollback, and the
409 panel. No Rust, store, route or MCP change.

## Surgical batch — schema-constraint-rules (2026-12-09)

Worktree: `fnscope-worktrees/fnscope/fix-schema-constraint-rules`, branch
`fix/schema-constraint-rules`, base `956a7ea`. Serial UI lane; no Rust change.

| Job | Work | Status |
|---|---|---|
| U1 | Tag-based constraint pills, `+ Rule` presets, JSON explorer for enum/custom | complete |
| U2 | Single-click select, double-click edit, per-scope `schemaSizes`, compact cards | complete |
| U3 | Window-listener resize with rAF, clamped-axis origin slide, responsive card text | complete |
| U4 | Canvas dot grid, pluralised counts, dimmed ports, `→ kind` pill, remove scene label | complete |
| U5 | Docs, drift D-20/D-21, browser evidence, gate, PR | complete |

## Stacked delivery — Features 4 → 6 (2026-12-09)

Decision: build as a three-item stack. Feature 5 and 6 read draft functions and
edges from Feature 4, so the order is a real dependency, not only review latency.
Bases:

1. `fix/schema-constraint-rules` → `main` (bottom)
2. `feat/draft-functions` → `fix/schema-constraint-rules`
3. `feat/blueprint-gap-checker` → `feat/draft-functions`
4. `feat/codegen-loop` → `feat/blueprint-gap-checker`

Roster for this run (environment verified 2026-12-09; the profile's free DeepSeek
IDs are not in the catalog; the operator restricted the run to DeepSeek Flash and SubQ):

| Role | Model |
|---|---|
| Orchestrator | current session |
| Implementation | `opencode-go/deepseek-v4.1-flash#high` |
| Scout | `opencode-go/subq-savant-1.4-free#max` |
| Reviewer | `opencode-go/subq-savant-1.4-free#high` |
| Critic | `opencode-go/deepseek-v4.1-flash#max` |
| Free bulk fallback | `opencode-go/subq-savant-1.4-free#high` |

DeepSeek Pro, GPT/Luna, Gemini and paid fallbacks are excluded by the operator for this
run. Haiku is allowed only with an explicit review of its diff.

Job board for Feature 4 is opened in the `feat/draft-functions` worktree; workers
own disjoint crates and `ui/src` subtrees, and the orchestrator owns the contract,
drift, status, feature docs and final gate.

## Feature 4 — draft-functions (2026-12-09)

Worktree `fnscope-worktrees/fnscope/feat-draft-functions`, branch
`feat/draft-functions`, base `fix/schema-constraint-rules` (PR #4). Contract §19 and the
pack docs were written before dispatch.

| Job | Work | Model | Result |
|---|---|---|---|
| B | model, store schema 6, server routes, CLI + MCP | DeepSeek Flash | `286888e`; 18 new tests |
| U | types, API, `uiState`, `lib/drafts.ts`, 8 tests | DeepSeek Flash | `c0d4755` |
| C | draft layer/card/wires/hover/dialog, inspector, App/NodeView | DeepSeek Flash | `3d5be81` |
| O | contract, docs, sim, SDK review, 409 referrers, plural/preview polish, gate | orchestrator | this run |

Gate on the integrated tree: `cargo fmt --check`, 440 Rust tests, 47 UI tests,
`UI_CHECK_OK (101)`, `CULTURE_OK`, `DRAFT_FUNCTIONS_SIM_OK`. Browser evidence covers
Add Draft, module containers, resize/minimize + reload, hover, edge drag/duplicate,
edge edit/delete, 409 draft referrers and a live external rename.

Next: PR #5 stacked on #4; then Feature 5.

## Feature 5 — blueprint-gap-checker (2026-12-09)

Worktree `fnscope-worktrees/fnscope/feat-blueprint-gap-checker`, branch
`feat/blueprint-gap-checker`, base `feat/draft-functions` (PR #5). Contract §20 and the
pack docs were written before dispatch.

| Job | Work | Model | Result |
|---|---|---|---|
| B5 | snapshot types, store snapshot, core rules, route, CLI + MCP | DeepSeek Flash | running |
| U5 | findings helpers, API, assistant panel, Apply Fix, card badges, tests | DeepSeek Flash | running |
| O | contract, docs, sim, gate, browser, PR | orchestrator | this run |

Decision: v1 is a deterministic rule engine over the same compact snapshot an AI would
receive; no model call, no API key, identical across HTTP/CLI/MCP. Findings are advisory;
apply goes through the existing PUT routes.

## Feature 5 — blueprint-gap-checker (2026-12-09)

Worktree `fnscope-worktrees/fnscope/feat-blueprint-gap-checker`, branch
`feat/blueprint-gap-checker`, base `feat/draft-functions` (PR #5). Contract §20 and the
pack docs were written before dispatch.

| Job | Work | Model | Result |
|---|---|---|---|
| B5 | snapshot types, store snapshot, nine core rules, route, CLI + MCP | DeepSeek Flash | `01519a8`; 27 new Rust tests |
| U5 | findings helpers, API, assistant panel, Apply Fix, badges | DeepSeek Flash | `1ded585`; 6 new UI tests |
| O | contract, docs, sim, cycle refactor, null-function assistant, gates, browser, PR | orchestrator | this run |

Gate: `cargo fmt --check`, 460 Rust tests, 52 UI tests, `UI_CHECK_OK (102)`, `CULTURE_OK`,
`BLUEPRINT_CHECK_SIM_OK`. Browser evidence covers Inspect Blueprint on a zero-function
project, both Apply Fix patches, the re-check summary and the card badges.

Next: PR stacked on #5; then Feature 6.

## Feature 6 — codegen-loop (2026-12-09)

Worktree `fnscope-worktrees/fnscope/feat-codegen-loop`, branch `feat/codegen-loop`,
base `feat/blueprint-gap-checker` (PR #6). Contract §21 and the pack docs were written
before dispatch.

| Job | Work | Model | Result |
|---|---|---|---|
| B6 | plan/apply engine, containment, templates, route+scan, CLI + MCP | DeepSeek Flash | running |
| U6 | plan helpers, API, Generate dialog, header action, GENERATED chips | DeepSeek Flash | running |
| O | contract, docs, sim, gates, browser, PR | orchestrator | this run |

Decision: generated files carry a marker and only marked files are overwritten by default;
the plan is the single source for dry-run and apply.

## Feature 6 — codegen-loop (2026-12-09)

Worktree `fnscope-worktrees/fnscope/feat-codegen-loop`, branch `feat/codegen-loop`,
base `feat/blueprint-gap-checker` (PR #6). Contract §21 and the pack docs were written
before dispatch.

| Job | Work | Model | Result |
|---|---|---|---|
| B6 | planner/apply, containment, templates, route+scan, CLI + MCP | DeepSeek Flash | `b5417e7`; 45+ new Rust tests |
| U6 | plan helpers, API, Generate dialog, header action, GENERATED chips | DeepSeek Flash | `917b701`; 5 new UI tests |
| O | contract, docs, sim, empty-plan fix, overwrite re-plan, gates, browser, PR | orchestrator | this run |

Gate: `cargo fmt --check`, 474 Rust tests, 57 UI tests, `UI_CHECK_OK (104)`,
`CULTURE_OK`, `CODEGEN_SIM_OK`. Browser evidence covers the plan dialog, apply+scan,
GENERATED chip, blocked file and overwrite re-plan.

Next: PR #7 stacked on #6; the stack is complete and awaits review.

## Goal run — unified views + schema scanning (2026-12-09)

Source spec: `shared/fnscope/unified_inspection_views_schema_scanning.md`.
Base: `main` @ `58ca504` (Features 4–7 merged). Goal contract:
`.reports/goal-unified-views-schema-scan.md`.

Stack (native `gh stack`): `feat/unified-selection-views` (surgical, bottom) →
`feat/schema-scanning` (feature, top). Models: DeepSeek Flash implementation; SubQ free
scout/review.

| Item | Route | Worktree | Status |
|---|---|---|---|
| 1 | surgical (D-27) | `fnscope-worktrees/fnscope/unified-selection-views` | complete: PR #9 in stack #11; 64 UI, 474 Rust, `UI_CHECK_OK (109)`, browser walk |
| 2 | feature-pipeline | `fnscope-worktrees/fnscope/schema-scanning` | complete: PR #10 in stack #11; 490 Rust, 71 UI, `UI_CHECK_OK (111)`, `CULTURE_OK`, `SCHEMA_SCANNING_SIM_OK` |

## Goal run � live operator HUD + session memory (2026-12-09)

Source specs: floating Live Operator HUD and 50K cache-ordered session memory.
Goal contract: `.reports/goal-live-operator-session-memory.md`.
Base: `main` @ `9f64804` (v0.14.1). Model: every child `opencode-go/deepseek-v4.1-flash`
(variant #high/#max) per operator mandate; free roster is stale.

Stack (native `gh stack`): HUD (bottom) -> session-archive -> session-prompt-builder ->
session-recall -> session-ui.

| Layer | Worktree | Branch | State |
|---|---|---|---|
| 1 HUD | `feat-live-operator-hud` | `feat/live-operator-hud` | implementation running |
| 2 archive | `feat-session-archive` | `feat/session-archive` | complete `e382f47`; PR #24; 546 Rust tests |
| 3 prompt | `feat-session-prompt-builder` | `feat/session-prompt-builder` | complete `b62297a`; PR #25; 568 Rust tests |
| 4 recall | `feat-session-recall` | `feat/session-recall` | complete `d93767f`; PR #26; 578 Rust tests |
| 5 UI | `feat-session-ui` | `feat/session-ui` | complete `2a4199e`; PR #27; stack #28; all 5 CLEAN |

Shared locks: contract �28, `docs/drift.md`, `docs/STATUS.md`, `docs/features/session-memory/`,
`Cargo.toml/lock`, `ui/dist`, `App.tsx` (one owner per layer).

## Goal run - blueprint workspace UI (2026-12-14)

Source: the operator's three-part prompt. Goal contract:
`.reports/goal-blueprint-workspace-ui.md`. Base: `main` @ `7ba2d55` (PR #42 merged).
Serial orchestrator lane; no child commits. Stack #45.

| Layer | Branch / PR | Work | Gate |
|---|---|---|---|
| 1 Draft views | `feat/blueprint-draft-views` / #43 | Story + 1-Hop draft renderers, Blueprint Overview, `draftStory` | 155 UI, `UI_CHECK_OK (154)`, `CULTURE_OK` |
| 2 Node canvas | `feat/node-swimlane-canvas` / #44 | `blueprintLayout`, swimlanes, Auto-Arrange, side-aware wires, 1-hop focus, marquee/shift/Alt-drag, rAF | 162 UI, `UI_CHECK_OK (155)`, `CULTURE_OK` |
| 3 Panels | `feat/detachable-panels` / #45 | containment, terminal reset/clamp, `DetachablePanel`, bounds, Tauri pop-outs, sync | 167 UI, `UI_CHECK_OK (157)`, `CULTURE_OK`, `DESKTOP_ACL_OK` |

Decisions: draft targets resolve drafts before schemas (D-34 logs the store gap);
swimlane columns come from naming/topology; panel bounds live in `UiState`; Tauri
pop-outs open `/?panel=<id>` on the same loopback origin and sync over
`BroadcastChannel('fnscope-workspace-sync')`. No Rust, store or route change.

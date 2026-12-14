# Architecture and development

fnscope is a local-first function inspector built as a Rust workspace with a React UI embedded
into the server binary. It keeps one SQLite store per OS user and has no cloud service, account
or telemetry.

This page maps the crates, the data flow, the verification gates and the contribution rules.
The locked API contract is `docs/contract/rust-api.md`; the adapter contract is
`docs/contract/adapter-api.md`.

## Crate map

The root Cargo workspace has eight members. The desktop shell is a separate workspace so the
browser/CLI build does not require WebKitGTK.

| Crate / directory | Responsibility |
| --- | --- |
| `crates/fnscope-model` | Shared serde types: function graph, steps, schemas, drafts, project blueprint, enrichment cache and invoke shapes. |
| `crates/fnscope-parser` | Tree-sitter language adapters behind `LanguageAdapter`, the built-in registry and schema extraction. |
| `crates/fnscope-core` | Language-neutral scanner and graph builder, id and `astHash` generation, default globs, blueprint gap checker and codegen planner. |
| `crates/fnscope-store` | Normalized SQLite store, schema migrations, assistant sessions/messages, active-server records and per-project storage. |
| `crates/fnscope-enrich` | Hash-cached LLM enrichment, provider requests and the deterministic offline fallback. |
| `crates/fnscope-agent` | Agent controller loop, typed tool registry, tool contract, todo/discover handlers, cancellation and event types. |
| `crates/fnscope-server` | Axum HTTP server, workspace scope registry, embedded UI assets, invoke runners and sandbox, terminal PTY registry, assistant/agent orchestration, AI settings, voice/vision hooks and MCP client. |
| `crates/fnscope-cli` | The `fnscope` binary: clap parsing, all subcommands, workspace config resolution, active-server forwarding, GitHub source fetch and the `mcp` stdio server. |
| `ui/` | React workspace UI source (`ui/src`), styles, tests and the built `ui/dist` embedded by the server. |
| `apps/desktop/` | Tauri 2 desktop wrapper (`apps/desktop/src-tauri`), its own Cargo workspace. |

The server embeds `ui/dist` at compile time. `ui/build.sh` rebuilds the bundle and writes a
content build stamp into `ui/dist/index.html`; `/api/health` reports that stamp as `ui_hash`.

## Data flow

1. **Scan.** `fnscope scan` or `open` walks the target with globset, asks the adapter registry
   for the suffix, and collects discovered functions and schema candidates.
2. **Analyze.** Adapters produce steps, errors, return shapes, types, callees, purity and
   permissions. Core resolves ids, hashes, call edges, reverse callers and schema touchpoints.
3. **Store.** The normalized graph and schemas are written to SQLite (or, with `scan --out`,
   to `fn-graph.json` / `enrich-cache.json`). Enrichment is optional and cached by `astHash`.
4. **Serve.** The workspace server loads scopes from the store or a workspace config and serves
   the embedded UI plus `/api/*` routes on loopback by default.
5. **Interact.** The UI reads the graph, renders views, calls invoke routes, runs terminal PTY
   sessions and talks to the assistant over SSE.

Text search across the codebase is the fastest way to confirm a current route, type or flag;
the locked contract and the code are authoritative.

## Working with the UI

`ui/build.sh` builds `ui/dist` (committed to the tree) and stamps it. The UI source lives under
`ui/src`; the main areas are:

- `ui/src/views/` — Story, 1-Hop, Split, Raw and Node views.
- `ui/src/components/` — shell, top bar, explorer, scope switcher, view switcher, theme
  provider and detachable panels.
- `ui/src/invoke/` — invoke drawer and trace rendering.
- `ui/src/terminal/` — Cards and xterm.js PTY tabs.
- `ui/src/assistant/` — shared assistant runtime, panel, Live Operator HUD and exports.
- `ui/src/schemas/` — schema and draft inspectors.
- `ui/src/api.ts`, `ui/src/lib/` — HTTP client, desktop bridge, shortcuts and state helpers.

UI checks are `node ui/scripts/check-ui.mjs` and `npm --prefix ui test`.

## Build and verify

From the repository root in WSL Debian, macOS or Linux:

```bash
cargo build --release -p fnscope
bash ui/build.sh
bash scripts/test-all.sh
```

`scripts/test-all.sh` is the single orchestrator gate. Its stages are:

1. `cargo fmt --all -- --check`
2. desktop formatting check
3. `cargo test --workspace`
4. `bash ui/build.sh`
5. UI checks (`node ui/scripts/check-ui.mjs`, the self-test and `npm --prefix ui test`)
6. `cargo build --release -p fnscope`
7. `scripts/scan-fixture.sh`
8. `scripts/smoke-server.sh`
9. `scripts/open-stored-smoke.sh`

It prints `ALL_TESTS_OK` only when every stage passes. Do not run it while crate files are
being edited. The script keeps server and test steps separate and bounds every wait.

Other useful checks:

| Command | What it proves |
| --- | --- |
| `bash scripts/enrich-e2e.sh` | Real CLI + mock LLM + cache: misses, hits, formatting-only edits and semantic edits. Prints `ENRICH_E2E_OK`. |
| `bash docs/features/workspace-ui/simulate.sh` | Two-scope fixture isolation, call edges, compatibility routes and scoped invoke. Prints `WORKSPACE_SIM_OK`. |
| `bash scripts/check-culture.sh` | Origin-pack and culture rules across changed files. Prints `CULTURE_OK`. |
| `bash scripts/check-surfaces.sh` | Browser, WSL CLI, Windows CLI and installed desktop app carry the current UI stamp. Prints `SURFACES_OK` or `SURFACES_STALE`. |
| `node scripts/check-manifest.mjs path/to/fn-graph.json` | Manifest structure, ids, hashes, edges and step ids. |
| `cargo test -p fnscope-store` | Store round-trip, revisions, cache and forget behaviour. |

`scripts/README.md` documents every script. Feature folders may also carry their own
`simulate.sh` evidence script.

## Tests and fixtures

Unit tests live beside the code in `#[cfg(test)]` modules. Integration fixtures live under
`tests/fixtures/`: `sample_app`, `rust_app`, `workspace`, per-language applications and runner
fixtures for Node, Python, Go and Rust invocation. The release notes for the current line
(`docs/releases/v0.18.0.md`) record the test counts and acceptance checks for that release.

## Contracts and docs

- `docs/contract/rust-api.md` — locked Rust API and graph schema contract.
- `docs/contract/adapter-api.md` and `docs/contract/adapters/` — language adapter seam and
  per-language contracts.
- `docs/features/<slug>/` — origin packs: GRILL, PRD-TRD, IMPL, VERIFY and optional simulations.
- `docs/decisions/` — architecture decision records.
- `docs/drift.md` — the drift log. Any gap between docs/contract and code is recorded before the
  next edit, and entries are never deleted to silence a check.
- `docs/concepts/language-adapter.md` — why language knowledge stays behind the adapter seam.
- `docs/STATUS.md` — historical status notes; treat old sections as history, not current truth.
- `docs/workflows/surface-checklist.md` — how the four installed surfaces stay in sync.
- `docs/RELEASING.md` and `docs/releases/` — release process, templates and per-release notes.
- `AGENTS.md` — the operating rules for agents and contributors.

## Contribution and release rules

- **Modular by default.** Each crate or directory knows only its own job. Language support
  belongs in an adapter, not in core branches.
- **Comment public items.** Public items get a `///` explaining why they exist.
- **Every change has an origin pack.** Work arrives as a delegated job with an owner and a
  review; `scripts/check-culture.sh` enforces GRILL/PRD-TRD/IMPL presence and decision records
  for code changes.
- **Never commit red.** Formatting and scope-appropriate tests pass before a commit.
- **Stage explicitly.** Never stage files that were not read; keep unrelated work out of a
  commit.
- **Three surfaces, one change.** A change under `ui/`, `crates/` or `apps/desktop/` is not
  delivered until the browser server, the WSL CLI, the Windows CLI and the Tauri desktop app
  are rebuilt, reinstalled and checked. Follow
  [surface checklist](../workflows/surface-checklist.md) and finish with
  `bash scripts/check-surfaces.sh`.
- **Releases need notes.** A `vX.Y.Z` tag is invalid without a committed
  `docs/releases/vX.Y.Z.md` written from `docs/releases/TEMPLATE.md`; CI and the publish
  workflows enforce this. Release archives are one per platform with the UI embedded; desktop
  installers are built by the `Desktop` workflow and are currently unsigned.
- **Failed gates are recorded, not hidden.** Append the real command and output to
  `.reports/goal-build-fnscope.md` before changing approach.

## Current state and pending work

Main is on the 0.18.0 line. The Wave 1 unified tool dispatcher is merged. Wave 2 of the tool
bridge (PR #49, `wave2-ui-bridge` worktree) is still pending and is not part of main: it adds a
general `UiBridgeTransport` for all frontend tools, `GET /api/tools`, and removes the deferred
action path. See the "Frontend tool bridge" section in
[assistant and AI](../guides/assistant-and-ai.md#frontend-tool-bridge-current-and-pending).

## Limits

- **The store is per OS user.** Windows and WSL use separate databases unless `FNSCOPE_DB`
  points both at one file; SQLite over a cross-filesystem mount is not recommended. There is no
  cloud sync or pruning policy.
- **File artifacts are opt-in.** `scan --out` writes `fn-graph.json`; a normal scan writes only
  the store.
- **Live runners cover Node/TypeScript, Python, Go and Rust only.** Other languages are
  inspected and simulated. The desktop shell is simulate-only today.
- **The container sandbox is opt-in.** The default runners are bounded processes, not a
  complete security boundary; use `FNSCOPE_SANDBOX` for container isolation.
- **The assistant is bounded.** It needs a configured provider and does not answer from demo
  data.
- **Surface checks are local-only.** `scripts/check-surfaces.sh` reads the machine's installed
  binaries, so it is not wired into CI.

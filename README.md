# fnscope

A local-first function inspector. Point it at a repository and read a function's callers,
execution steps, source, returns and declared errors in one place. One Rust binary, one local
SQLite store, no account, no cloud service, no telemetry.

![fnscope workspace: explorer, Story canvas and invoke drawer](docs/assets/ui/hero.png)

## What it does

fnscope scans 16 file suffixes across 12 tree-sitter adapter modules — TypeScript, JavaScript,
Rust, Python, Go, Java, C, C++, C#, Kotlin, PHP, Ruby and Swift — and builds a deterministic
function graph: signatures, ordered steps, callers and callees. The same scan extracts neutral
data schemas from Prisma, SQL, TypeScript, Python, Go and Rust.

The workspace serves five views, isolated project scopes, a live or simulated invoke drawer, a
blueprint canvas for schemas and draft functions, an integrated terminal and a bounded AI
assistant. Everything runs on loopback; the React UI is embedded in the binary.

## A quick look

![UI tour: 1-Hop, Raw record, Execution story and invoke drawer](docs/assets/ui/tour.gif)

One function, several ways to read it:

| Story | 1-Hop |
| --- | --- |
| [![Story view](docs/assets/ui/story.png)](docs/assets/ui/story.png) | [![1-Hop view](docs/assets/ui/one-hop.png)](docs/assets/ui/one-hop.png) |
| **Split** | **Raw** |
| [![Split view](docs/assets/ui/split.png)](docs/assets/ui/split.png) | [![Raw view](docs/assets/ui/raw.png)](docs/assets/ui/raw.png) |

**Blueprint canvas.** Design schemas and draft functions on the Node canvas, wire schema
reads/writes and peer-draft calls, inspect fields and relations, and ask the assistant to audit
the blueprint and generate source files.

[![Blueprint Node canvas with drafts, schemas and assistant](docs/assets/ui/blueprint.png)](docs/assets/ui/blueprint.png)

[![Schema fields, relations and draft inspector](docs/assets/ui/schema-inspector.png)](docs/assets/ui/schema-inspector.png)

**Scopes keep projects isolated.** Each project owns its graph, blueprint and invoke mode.
Stored scopes can be removed from the switcher without deleting source files.

[![Scope switcher](docs/assets/ui/scopes.png)](docs/assets/ui/scopes.png)

**Invoke from the record.** The drawer follows the selected function, shows its arguments and
labels simulated versus live execution honestly.

[![Invoke drawer](docs/assets/ui/invoke.png)](docs/assets/ui/invoke.png)

**Paper and Graphite.** Both palettes are bundled and the choice persists.

[![Graphite palette](docs/assets/ui/theme-graphite.png)](docs/assets/ui/theme-graphite.png)

## What is in the workspace

- **Five views.** Story explains the record, 1-Hop shows the neighbourhood, Split pairs source
  and explanation, Raw exposes the complete JSON and Node renders the reachability graph.
- **Blueprint canvas.** Drag schema and draft cards, wire relations, edit constraints, run the
  deterministic blueprint audit and generate source files from the design.
- **Invoke drawer.** Deterministic simulation by default; optional live Node/TypeScript,
  Python, Go and Rust runners with time, output and memory bounds.
- **Terminal dock.** Structured Cards plus real PTY tabs (xterm.js), with Cards and shell
  sessions side by side.
- **Bounded assistant.** Plan or Build, Full or Limited Access, permission prompts, a tool
  catalog, session memory, export and the optional Live Operator HUD.
- **Native desktop app.** A Tauri 2 window around the same server, store and UI; installers are
  built by the `Desktop` workflow.
- **CLI and integrations.** Scan, open, inspect projects, author schemas and drafts, audit and
  generate from the terminal; GitHub URLs are valid targets, workspace configs serve several
  scopes and `fnscope mcp` exposes the project to external agents.

## Quick start

From the repository root in WSL Debian:

```bash
cargo build --release -p fnscope
./target/release/fnscope scan ./tests/fixtures/sample_app/src
./target/release/fnscope scan ./tests/fixtures/rust_app/src
./target/release/fnscope projects
./target/release/fnscope
```

The last command serves every stored project, starts a private server and opens the browser.
Press `Ctrl-C` to stop it. Add a target (`fnscope ./tests/fixtures/sample_app/src`) to scan and
serve one directory instead. From Windows PowerShell, run the build through WSL and then use
`.\target\release\fnscope.exe`; running the built binary from PowerShell is fine.

Published archives bundle the UI and need no Rust toolchain. Builds are unsigned; see the
[quick start](docs/guides/quick-start.md) for install detail and troubleshooting.

## Documentation

**Guides**

- [Quick start](docs/guides/quick-start.md) — build, first scan, open, surfaces and data
  locations.
- [Interface and views](docs/guides/interface-and-views.md) — views, blueprint canvas, invoke
  drawer, terminal, assistant, themes, panels and shortcuts.
- [Assistant and AI](docs/guides/assistant-and-ai.md) — provider setup, modes, permissions,
  tools, MCP, session memory, voice and vision.
- [Desktop app (Tauri)](docs/guides/desktop-tauri.md) — architecture, prerequisites, build,
  panels, terminal and surface updates.

**Reference**

- [Commands and flags](docs/reference/commands-and-flags.md) — every command, flag, workspace
  config, storage path, artifact and environment variable.
- [Languages and parsers](docs/reference/languages-and-parsers.md) — suffixes, adapters,
  extraction, determinism and adding a language.
- [Architecture and development](docs/reference/architecture-and-development.md) — crate map,
  data flow, verification gates, culture and release rules.

**Contracts and project docs**

- [Rust API contract](docs/contract/rust-api.md) — locked types, routes and graph schema.
- [Adapter contract](docs/contract/adapter-api.md) and the language-adapter concept
  (`docs/concepts/language-adapter.md`).
- [Feature packs](docs/features/) — GRILL, PRD-TRD, IMPL and VERIFY evidence per feature.
- [Surface checklist](docs/workflows/surface-checklist.md) — keeping the browser, CLIs and
  desktop app in sync.
- [Releasing](docs/RELEASING.md) and the [current release notes](docs/releases/v0.18.0.md).
- [Status](docs/STATUS.md) — historical build status and release notes. Treat older sections as
  history, not current truth.

## Verify a change

`bash scripts/test-all.sh` is the single gate: formatting, workspace tests, the UI build, UI
checks, a release build, a fixture scan, the server smoke test and the stored-workspace smoke
test. It prints `ALL_TESTS_OK` only when all stages pass. Surface changes also need
`bash scripts/check-surfaces.sh` and the procedure in the
[surface checklist](docs/workflows/surface-checklist.md).

The repository is on the 0.18.0 line. Wave 1 of the unified tool dispatcher and Wave 2 of the
frontend tool bridge (PR #49) are merged; Wave 3 of the unified blueprint architecture (PR #50)
is in review and is documented as pending, not as current behaviour.

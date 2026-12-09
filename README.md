# fnscope

A local-first function inspector for 13 languages. Point it at a repository and read a function's callers, execution steps, source, returns and declared errors in one place. One Rust binary, no account, no cloud service, no telemetry.

![fnscope workspace: sidebar explorer, Story canvas and invoke sandbox](docs/assets/ui/hero.png)

## What it does

fnscope reads 13 named languages — TypeScript, TSX, JavaScript, JSX, Rust, Python, Go, Java, C, C++, C#, Kotlin, Ruby, PHP and Swift — across 16 file suffixes, and builds a deterministic function graph: signatures, ordered execution steps, upstream callers and downstream calls. It stores every scanned project in one local SQLite database and serves a local web explorer with four views (Story, 1-Hop, Split and Raw), isolated project scopes, a sandbox invoke panel and an optional bounded assistant that explains the selected function from its source and immediate callers. An optional, hash-cached LLM pass can fill in plain-English descriptions and sample arguments. There is no account, no cloud service and no telemetry: it is a single local binary. The binary is built in Rust and the React UI is bundled into it, so there is no separate frontend to install or run.

## A quick look

![UI tour: Story, 1-Hop, Split, Raw, the scope switcher and the invoke sandbox](docs/assets/ui/tour.gif)

One function, four ways to read it:

| Story | 1-Hop |
| --- | --- |
| [![Story view: header, callers, inputs and execution steps](docs/assets/ui/story.png)](docs/assets/ui/story.png) | [![1-Hop view: callers, current function and callees](docs/assets/ui/one-hop.png)](docs/assets/ui/one-hop.png) |
| **Split** | **Raw** |
| [![Split view: real source beside the story](docs/assets/ui/split.png)](docs/assets/ui/split.png) | [![Raw view: the complete FnRecord JSON](docs/assets/ui/raw.png)](docs/assets/ui/raw.png) |

**Scopes keep projects isolated.** Each scanned project owns its manifest, call edges and invoke mode. Switching swaps the explorer, breadcrumb and canvas without mixing two repositories. Stored scopes have a trash icon in the scope switcher; it removes the project from SQLite after confirmation and never deletes source files or the remote cache.

[![Scope switcher with four scanned projects](docs/assets/ui/scopes.png)](docs/assets/ui/scopes.png)

**Invoke from the record.** The sandbox follows the selected function, shows its real arguments, posts to that scope's route and labels simulated versus live execution honestly.

[![Invoke sandbox with a simulated trace](docs/assets/ui/invoke.png)](docs/assets/ui/invoke.png)

**Paper and Graphite.** Both palettes are bundled; the choice persists across reloads.

[![Graphite palette](docs/assets/ui/theme-graphite.png)](docs/assets/ui/theme-graphite.png)

## Quick start

From the repository root in WSL Debian:

```bash
cargo build --release -p fnscope
./target/release/fnscope scan ./tests/fixtures/sample_app/src
./target/release/fnscope scan ./tests/fixtures/rust_app/src
./target/release/fnscope projects
./target/release/fnscope
```

The last command opens the whole UI from the store: it serves every stored project as a scope,
starts a private server and opens your default browser. Press Ctrl-C to stop it; there is no
background server. Add a target (`fnscope ./tests/fixtures/sample_app/src`) to scan and serve just
that directory. `fnscope projects` lists what is already stored. No `.fnscope` directory is created
in the scanned project. All 16 suffixes are scanned by default — `.ts`, `.tsx`, `.js`, `.jsx`,
`.rs`, `.py`, `.go`, `.java`, `.c`, `.cpp`, `.cc`, `.cs`, `.kt`, `.php`, `.rb` and `.swift` — so the
same command works on a Rust tree such as `crates/` or a mixed-language project.

From Windows PowerShell, the same steps look like this (the WSL shell inherits your current directory):

```powershell
wsl.exe -d Debian --exec bash -lc 'cargo build --release -p fnscope'
.\target\release\fnscope.exe scan .\tests\fixtures\sample_app\src
.\target\release\fnscope.exe scan .\tests\fixtures\rust_app\src
.\target\release\fnscope.exe
```

`cargo` is not on the Windows PATH in this environment, so build through WSL. Running the already-built binary from PowerShell is fine.

## Desktop app (Tauri)

The browser/CLI app remains available. A native wrapper lives in `apps/desktop/src-tauri` and
uses the same local server and UI. It binds `127.0.0.1:0`, points a Tauri window at the actual
port and shuts the server down when the window closes.

Linux development needs WebKitGTK 4.1:

```bash
sudo apt-get install -y libwebkit2gtk-4.1-dev libayatana-appindicator3-dev \
  librsvg2-dev libxdo-dev libssl-dev patchelf
npm install --prefix apps/desktop
npm --prefix apps/desktop run tauri -- dev
```

Windows and macOS need the Tauri prerequisites and Rust installed. Installers are built by the
`Desktop` GitHub Actions workflow on a tag or manual dispatch; they are currently unsigned. See
`docs/features/tauri-desktop/` for the architecture and evidence.

## Install a release

Published builds are one archive per platform, with the UI already embedded:

- **Windows x64** — `fnscope-<version>-x86_64-pc-windows-msvc.zip`
- **macOS Apple Silicon** — `fnscope-<version>-aarch64-apple-darwin.tar.gz`
- **macOS Intel** — `fnscope-<version>-x86_64-apple-darwin.tar.gz`
- **Linux x64** — `fnscope-<version>-x86_64-unknown-linux-gnu.tar.gz`

Download the latest release from
<https://github.com/spanexx/fnscope-/releases/latest>, verify it against
`SHA256SUMS`, extract it, and run:

```bash
./fnscope --version
```

The builds are unsigned. Windows SmartScreen may warn, and macOS may
quarantine the download; `xattr -d com.apple.quarantine fnscope` clears the
latter. See `docs/RELEASING.md` for checksums, packaging and the release
process.

## Commands and flags

Exact flags from `--help`.

### `scan`

```text
fnscope scan [OPTIONS] <TARGET_DIR>
```

| Flag | Meaning |
| --- | --- |
| `--out <OUT>` | Write `fn-graph.json` (and the cache with `--enrich`) into this directory instead of the store |
| `--db <FILE>` | Use this SQLite database instead of the per-user default |
| `--enrich` | Enrich the graph using an LLM plus the local cache |
| `--model <MODEL>` | Model name for enrichment (defaults to the configured low-cost model) |
| `--include <INCLUDE>` | Glob pattern of files to include; repeatable |
| `--exclude <EXCLUDE>` | Glob pattern of files to exclude; repeatable |

Defaults: includes `**/*.ts`, `**/*.tsx`, `**/*.js`, `**/*.jsx`, `**/*.rs`, `**/*.py`, `**/*.go`, `**/*.java`, `**/*.c`, `**/*.cpp`, `**/*.cc`, `**/*.cs`, `**/*.kt`, `**/*.php`, `**/*.rb`, `**/*.swift`, plus `**/*.prisma` and `**/*.sql`; excludes `node_modules`, `dist`, `**/target/**`, `**/.fnscope/**`, `**/__pycache__/**`, test/spec patterns and dot-directories.

A scan also extracts data models into neutral schemas: Prisma `model`s, SQL `CREATE TABLE`
(including foreign keys), exported TypeScript interfaces/type aliases/classes, Python
Pydantic/SQLAlchemy/dataclass classes, exported Go structs and Rust `pub struct`s. Schemas
carry `origin` (`authored`, `scanned`, `synced`) and `sourceFile`; authored schemas are never
modified by a rescan. Functions that reference a model get a `reads`/`writes`/`creates`/
`deletes` touchpoint, exposed through `schema links` and the One Hop/Split views.

### `projects`

```text
fnscope projects [--db FILE]
```

Lists every stored project with its function/file counts, scan time and canonical root. Run
`fnscope` with no target to serve all of them in the UI.

### `create`

```text
fnscope create --path <PATH> --name <NAME> --language <LANG>
               [--framework <F>] [--database <DB>] [--notes <N>]
               [--db <FILE>] [--json]
```

Creates the folder when it does not exist and stores a `ProjectBlueprint` (freeform language,
framework and database plus optional notes) with a valid empty graph. Nothing is installed,
scaffolded or executed. If a fnscope workspace server is already running (including the desktop
app), `create` forwards to it so the open UI updates instead of writing to a second server.
`--json` prints `{ok, scopeId, project}`.

### `env`

```text
fnscope env [--json]
```

Read-only probe of `node`, `python`, `go`, `cargo` and `docker` on `PATH` (honouring the
`FNSCOPE_*` overrides). It reports Ready / Not detected and an optional version; it never
installs anything. `--json` prints `{ok, runtimes:[...]}`.

### `schema`

```text
fnscope schema list   --path <DIR> [--db FILE] [--json]
fnscope schema create --path <DIR> --schema <JSON|@FILE|-> [--db FILE] [--json]
fnscope schema get    --path <DIR> <SCHEMA_ID> [--db FILE] [--json]
fnscope schema update --path <DIR> --schema <JSON|@FILE|-> [--db FILE] [--json]
fnscope schema delete --path <DIR> <SCHEMA_ID> [--db FILE] [--json]
fnscope schema links  --path <DIR> [--db FILE] [--json]
```

Reads and edits the project's language-neutral data schemas. A schema has a stable `id`, an
ordered list of fields (`id`, `name`, freeform `fieldType`, `required`, freeform `constraints`)
and relations (`id`, freeform `kind`, `targetSchemaId`, optional `label`). Missing ids are
generated once; an update keeps the ids it is sent. A relation target must exist in the same
project. A delete is refused while another schema points at the target. The create/update body is
the same JSON the HTTP route takes. When a fnscope server is running (including the desktop app),
the command forwards to it; otherwise it uses the local store. `--json` prints the HTTP shape.
Each schema also carries `origin` (`authored`/`scanned`/`synced`) and `sourceFile` when it was
extracted from code. `fnscope schema links` prints the scanned function→schema touchpoints
(`fnId`, `schemaId`, `kind`).

### Schema blocks on the canvas

The **Node** view renders the active scope's schemas as `SCHEMA` cards beside the function
reachability graph, even when the project has no functions. Cards can be dragged freely; each
position and window-style footprint is saved per scope in the UI state. A single click selects a
card and highlights its wires, a double-click opens the inspector, and the bottom-right handle
resizes down to a compact card that keeps the name and counts. Hovering a card shows every field,
type, required flag and constraint in a collision-aware scrollable popover. Dragging the outbound
port draws a relation wire, and the target card shows a live verdict: red for a duplicate kind,
amber for a self-relation, inverse relation or target without an `id`, and accent for a valid
link. A selected wire exposes a target handle for re-routing; dropping it on empty space or
pressing Delete removes the relation. The inspector edits fields with removable constraint pills
and a `+ Rule` menu (`unique`, `min`, `max`, `default`, `pattern`, `enum`, Custom), relations and
a protected delete. External CLI/MCP writes appear on the next 3-second poll without resetting
zoom or pan.

### `draft`

```text
fnscope draft list   --path <DIR> [--db FILE] [--json]
fnscope draft create --path <DIR> --draft <JSON|@FILE|-> [--db FILE] [--json]
fnscope draft get    --path <DIR> <FN_ID> [--db FILE] [--json]
fnscope draft update --path <DIR> --draft <JSON|@FILE|-> [--db FILE] [--json]
fnscope draft delete --path <DIR> <FN_ID> [--db FILE] [--json]
```

Authors the project's behaviour before code exists. A draft function has a stable `id` (`fnId`),
a freeform `kind` (controller/service/function/handler), an optional `module` and `description`,
an ordered list of typed `inputs` (`inputId`, name, freeform type, required, optional default),
ordered `steps` (`stepId`, title, detail), `returns`, error branches, and `schemaEdges`
(`edgeId`, `targetSchemaId`, freeform kind, optional label) that wire it to Schema Blocks.
Missing ids are generated once; an update keeps the ids it is sent and replaces the child lists.
Deleting a schema that a draft still targets is refused with the draft referrers. When a fnscope
server is running the command forwards to it; otherwise it uses the local store. `--json` prints
the HTTP shape.

### Draft function blocks on the canvas

Drafts appear as `DRAFT FN` cards to the right of the schema region, grouped in dashed module
containers by `module`. They share the schema canvas physics: freeform drag, per-scope resize and
persisted footprint, single-click select, double-click for the Draft Inspector, and a hover
popover with inputs, steps, returns, errors and edges. Dragging a card's right port onto a Schema
Block opens an edge dialog (`reads`, `mutates`, `creates`, `deletes` or a custom label); a
duplicate edge shows a warning instead of saving. The inspector edits every field, ordered list
and error branch, and the Fit control includes both regions.

### `check`

```text
fnscope check --path <DIR> [--db FILE] [--json]
```

Audits the whole blueprint (ProjectBlueprint + schemas + draft functions + edges) with a
deterministic rule engine and prints `severity rule kind:id message` per finding plus a
total. `--json` prints `{"findings":[…],"checked":{schemas,drafts,edges,rules}}`. Findings
that carry a patch name a complete PUT body; applying it is a normal `schema update` or
`draft update`. The check itself is read-only and joins a running server first.

### `generate`

```text
fnscope generate --path <DIR> [--dry-run] [--overwrite] [--db FILE] [--json]
```

Turns the blueprint into real source files inside the project. A dry run returns the plan
without touching disk; an apply writes `created`/`updated` files through a temp file and
rename, then re-scans the project so the new functions appear in the canvas, explorer and
Invoke Drawer. Generated files carry a `fnscope:generated` marker and a `fnscope:fn=<id>`
line; an existing file without the marker is `blocked` unless `--overwrite` is passed. The
planner supports TypeScript (plain or Prisma), Python, Rust and Go, and never runs a package
manager. Files are confined to the project's canonical root.

### `mcp`

```text
fnscope mcp [--db FILE] [--port 4310] [--host 127.0.0.1]
```

Runs a Model Context Protocol server over stdio so an external coding agent can create and
inspect projects. If a fnscope server is already running, it joins that port; otherwise it starts
the workspace server on `--port`. Tools: `create_project`, `get_project_blueprint`,
`list_projects`, `probe_environment`, `list_schemas`, `create_schema`, `update_schema`,
`delete_schema`, `list_drafts`, `create_draft`, `update_draft`, `delete_draft`,
`check_blueprint`, `generate_code`, `list_schema_links`. Status lines go to stderr; stdout is protocol-only.

### `forget`

```text
fnscope forget <TARGET_DIR> [--db FILE]
```

Removes one project and its functions, steps, callers and cache-independent rows. Other projects
are untouched.

### `open`

```text
fnscope open [OPTIONS] [TARGET_DIR]
```

With no `TARGET_DIR`, `open` serves every project already in the SQLite store as a scope, without
scanning, and opens your default browser once the port is live. The most recently scanned project
is the default scope. The server belongs to that `fnscope` process: closing it or pressing Ctrl-C
releases the port. Stored mode serves a snapshot and does not watch; rescan to refresh it. Set
`FNSCOPE_NO_OPEN=1` to keep the browser closed in scripted runs.

With a `TARGET_DIR`, `open` scans that directory into the store, serves it and watches for edits as
before.

| Flag | Meaning |
| --- | --- |
| `--port <PORT>` | Port to listen on (default `4310`) |
| `--host <HOST>` | Host address to bind (default `127.0.0.1`) |
| `--no-watch` | Disable the live file watcher |
| `--invoke <INVOKE>` | How `/api/invoke` executes functions: `simulate`, `node`, `python`, `go` or `rust` (default `simulate`) |
| `--workspace <FILE>` | Serve the scopes listed in a `fnscope.workspace.json` |
| `--scope <ID=PATH>` | Add or override one scope; repeatable |
| `--default-scope <ID>` | Pick the scope used by the compatibility routes |
| `--db <FILE>` | Use this SQLite database instead of the per-user default |
| `--enrich` | Enrich the graph using an LLM plus the local cache |
| `--model <MODEL>` | Model name for enrichment |

`fnscope <TARGET>` is shorthand for `fnscope open <TARGET>`, and the `open` flags also work at the top level, so `fnscope ./src --port 4311` and `fnscope open ./src --port 4311` are the same. `fnscope` with no target is the database path: it opens the stored workspace.

### GitHub repositories and folders

A GitHub URL is a source; no flag is needed:

```bash
fnscope scan https://github.com/owner/repo
fnscope open https://github.com/owner/repo/tree/main/src
```

fnscope clones the public repository under the app cache with a shallow checkout (sparse for a
folder), scans it and stores it like a local project. The scope is labelled `owner/repo[/folder]`.
Existing checkouts are refreshed on the next run. Private repositories work only when your local
Git already has credentials; fnscope never prompts for or stores a token.

```text
%LOCALAPPDATA%\fnscope\repos          # Windows
~/Library/Application Support/fnscope/repos
$XDG_DATA_HOME/fnscope/repos          # or ~/.local/share/fnscope/repos
```

`FNSCOPE_CACHE` overrides the cache root. Remote mode is a snapshot: rerun the URL to refresh, and
no watcher starts. Scanning never executes repository code; live Node invoke is still an explicit
`--invoke node` choice.

### Workspace scopes

One server can serve several independent project graphs without mixing their call edges or invoke
results:

```bash
./target/release/fnscope open --workspace tests/fixtures/workspace/fnscope.workspace.json
```

The config is explicit and relative to its own directory:

```json
{
  "version": 1,
  "defaultScope": "alpha",
  "scopes": [
    { "id": "alpha", "label": "Alpha", "path": "alpha", "include": ["**/*.ts"], "invoke": "simulate" },
    { "id": "beta", "label": "Beta", "path": "beta", "include": ["**/*.ts"], "invoke": "simulate" }
  ]
}
```

Absolute paths and `..` traversal are rejected. With no workspace config, `open` keeps the original
single-scope behaviour and serves the implicit default scope on the compatibility routes. The
workspace routes are additive: `GET /api/scopes`, `GET /api/scopes/<id>/fn-graph.json` and
`POST /api/scopes/<id>/invoke`; `/api/fn-graph.json` and `/api/invoke` keep serving the default
scope. See the additive section in `docs/contract/rust-api.md`.

## Languages

Every suffix is claimed by one adapter in the built-in registry. Adapter modules live under `crates/fnscope-parser/src/`; adding a language means implementing `LanguageAdapter` and registering it, with no change to core's graph builder.

| Suffixes | Named language | Adapter module |
| --- | --- | --- |
| `.ts`, `.tsx` | TypeScript / TSX | `typescript` (one `TypeScriptAdapter` instance per grammar) |
| `.js`, `.jsx` | JavaScript / JSX | `typescript` (one `TypeScriptAdapter` instance per grammar) |
| `.rs` | Rust | `rust` |
| `.py` | Python | `python` |
| `.go` | Go | `golang` |
| `.java` | Java | `java` |
| `.c` | C | `c_lang` |
| `.cpp`, `.cc` | C++ | `cpp` |
| `.cs` | C# | `csharp` |
| `.kt` | Kotlin | `kotlin` |
| `.php` | PHP | `php` |
| `.rb` | Ruby | `ruby` |
| `.swift` | Swift | `swift` |

Kotlin is parsed with `tree-sitter-kotlin-ng`; the older `tree-sitter-kotlin` pins a tree-sitter version that conflicts with the workspace runtime. `scan_with_registry` lets a caller inject a private registry instead of using the built-in one.

## Where data lives

One SQLite database per OS user holds every scanned project. Nothing is written into the
repository by default.

| OS | Database |
| --- | --- |
| Windows | `%LOCALAPPDATA%\fnscope\fnscope.db` |
| macOS | `~/Library/Application Support/fnscope/fnscope.db` |
| Linux | `$XDG_DATA_HOME/fnscope/fnscope.db` or `~/.local/share/fnscope/fnscope.db` |

`--db <FILE>` or `FNSCOPE_DB` overrides the path. Windows and WSL keep separate databases by
default; point `FNSCOPE_DB` at one file only if you accept SQLite over the `/mnt/c` boundary.

The database stores normalized `projects`, `functions`, `parameters`, `steps`, `callers`,
`errors`, `return_fields` and `enrich_cache` tables. `fnscope projects` lists them;
`fnscope forget <dir>` removes one.

### Portable artifacts

`fnscope scan <dir> --out <out>` writes the old file artifacts on request:

- `fn-graph.json` — the full function graph: functions, parameters, steps, return shapes, errors, call edges and source code.
- `enrich-cache.json` — the LLM enrichment cache, keyed by each function's `astHash` (when `--enrich` is used).

`astHash` is a SHA-256 of the function after comments and all whitespace outside string or template literals have been stripped (`sha256:<64 hex>`). It represents the code's shape, not its formatting. Adding blank lines or spaces inside a function leaves the hash unchanged, so the next `--enrich` run is a cache hit and makes zero new API calls. Changing a string literal or the code's meaning changes the hash and triggers a new call.

## Enrichment setup

Enrichment is off by default. Add `--enrich` to `scan` or `open` to turn it on, or save provider
settings in the browser AI dialog and tick **Use AI for scan enrichment**; the next scan/open then
enriches automatically.

The browser setup writes the shared provider config described under [Asking the assistant](#asking-the-assistant).
Environment variables remain the fallback when no browser settings are saved:
`OPENAI_API_KEY`, `GEMINI_API_KEY` or `ANTHROPIC_API_KEY`, plus optional
`FNSCOPE_LLM_BASE_URL` and `FNSCOPE_LLM_MODEL`. A `--model NAME` flag overrides the stored or
environment model.

Offline behavior: with no provider, `--enrich` prints a warning and falls back to deterministic
descriptions and step text with zero API calls. If you pass `--model NAME` without a provider,
fnscope exits with a readable error rather than silently proceeding.

## Invoking functions

The explorer's invoke panel calls `POST /api/invoke`. How it runs depends on `--invoke`:

- `simulate` (default, and what the smoke tests use) — returns a deterministic trace built from the function's steps. It never runs project code.
- `node` — writes a temporary runner, imports the target module and calls the real named export (class methods as `Class.method`), then returns JSON with `ok`, `data`, `error` and `trace`. This runner executes TypeScript/JavaScript exports only; it is not an executor for the other languages.

Real execution of TypeScript needs Node 24, which strips TypeScript types by default and resolves `.ts` specifiers as written. `FNSCOPE_NODE` selects which Node executable to use; if unset, fnscope uses `node` from PATH. Be warned: Node invocation is best effort. If the chosen Node is missing or incompatible (for example, an older Node that cannot import `.ts` files), fnscope falls back to the simulated trace and adds an `error` field explaining why. It does not fail the request.

## Asking the assistant

The floating robot button opens a bounded assistant for the selected function. It is not a
project-wide chat: every request carries the selected record, its source, its immediate callers
and callees, and its steps. The panel can include the source of up to three direct callers or
callees when you ask it to go one hop deeper. Unrelated functions never enter the prompt, and each
answer shows the context the server actually sent.

### Set it up in the browser

Click the bot button in the top bar, or **Set up AI** in the assistant panel. The AI setup dialog
takes four things:

| Field | Example |
| --- | --- |
| API URL | `https://api.openai.com/v1`, `http://127.0.0.1:11434/v1` (Ollama), `http://127.0.0.1:1234/v1` (LM Studio), `https://opencode.ai/inference/go/openai/v1` (OpenCode Go) |
| Model | `gpt-4o-mini`, `qwen2.5-coder`, `deepseek-v4.1-flash`, etc. |
| API key | saved locally; never returned to the browser |
| Use AI for scan enrichment | runs enrichment on the next `scan`/`open` without `--enrich` |

For OpenCode, use the Go endpoint with a model listed on that endpoint, or
`https://opencode.ai/inference/openai/v1` for the free models. The model must be available on the
endpoint you choose; fnscope sends OpenCode's required session header and its own user agent.
Provider errors are shown in the dialog and logged to the browser console, so a wrong URL, missing
header or unavailable model is visible instead of a bare 502.

**Save & test** applies the assistant immediately and sends one tiny request to prove the URL,
model and key work. The same settings are used by scan enrichment: one provider setup for the
whole AI system. Settings live in `ai.json` beside the local SQLite database
(`%LOCALAPPDATA%\fnscope\ai.json` on Windows, `~/Library/Application Support/fnscope/ai.json` on
macOS, `$XDG_DATA_HOME/fnscope/ai.json` or `~/.local/share/fnscope/ai.json` on Linux). The file is
owner-only on Unix. **Reset saved** removes it.

Environment variables still work when no browser settings have been saved:
`FNSCOPE_ASSISTANT_API_KEY` / `FNSCOPE_LLM_API_KEY` / `OPENAI_API_KEY`,
`FNSCOPE_LLM_BASE_URL` and `FNSCOPE_LLM_MODEL`. `FNSCOPE_AI_CONFIG` can point at another config
file. A loopback URL needs no key.

With nothing configured, the assistant shows a setup state and the server returns HTTP 503 instead
of inventing an answer. Source leaves the machine only when a model endpoint is configured, so a
local endpoint keeps the whole conversation local. The system prompt tells the model to say when
the supplied context does not answer the question.

The selected function and its source are always included. "Callers" are the colours: the
assistant labels them that way so the project vocabulary stays consistent. The API is additive:
`POST /api/scopes/<id>/assistant` and `POST /api/assistant`; see the contract for the exact
request, response and context summary.

## Verification

Run these in WSL. Neither script should be run while agents are still writing crate files.

- `bash scripts/test-all.sh` — the single gate. It checks formatting, runs the workspace tests, builds the release binary, scans the sample fixture and smoke-tests the HTTP server as separate steps. Prints `ALL_TESTS_OK` only when all five stages pass.
- `cargo test -p fnscope-store` — the normalized-store round-trip, revision, cache and forget tests.
- `bash scripts/enrich-e2e.sh` — exercises the real CLI, a local mock LLM and the on-disk cache together. It proves that the first scan is all cache misses with one API call per function, an unchanged second scan is all cache hits with zero API calls, a formatting-only edit makes no new call, and a semantic edit does. Prints `ENRICH_E2E_OK` on success.
- `bash docs/features/workspace-ui/simulate.sh` — starts the real two-scope fixture, asserts scope isolation, call edges, the compatibility routes and scoped invoke, then runs the served-manifest contract check. Prints `WORKSPACE_SIM_OK`.

## Architecture map

- `fnscope-model` — the JSON schema types shared by every crate, including the graph, cache and invoke shapes.
- `fnscope-parser` — tree-sitter adapters for all 13 languages, each owning its grammar and the extraction of functions, steps, errors, types and purity behind `LanguageAdapter`.
- `fnscope-core` — the scanner: globs files, looks up one adapter per suffix, builds the graph and computes `astHash`; manifest read/write remains available for `--out`.
- `fnscope-store` — the normalized SQLite store for every project, its revision and the enrichment cache.
- `fnscope-enrich` — hash-cached LLM enrichment, cache read/write and the no-op offline fallback.
- `fnscope-server` — the axum HTTP routes, the workspace scope registry, store-backed scopes, embedded UI assets, `/api/invoke` in simulate or node mode, and the bounded assistant routes.
- `fnscope-cli` — the `fnscope` binary: clap parsing, `scan` / `open` / `projects` / `forget`, workspace configuration and the store watcher.
- `ui/` — the React workspace UI (Story, 1-Hop, Split, Raw and Node views, scope switcher, explorer, invoke drawer and bounded assistant); built into `ui/dist` and embedded into the binary at compile time.
- `apps/desktop/` — the Tauri 2 native wrapper: starts the same in-process server on an ephemeral loopback port and points a desktop window at it. The browser CLI remains available.

## Limits

- **The store is per OS user.** Windows and WSL use separate databases unless `FNSCOPE_DB` points both at one file; SQLite over the `/mnt/c` boundary is not recommended. There is no history, pruning policy or cloud sync yet.
- **File artifacts are opt-in.** `scan --out <dir>` still writes `fn-graph.json`; the default scan writes only the store.
- **Live execution supports Node, Python, Go and Rust.** `--invoke` selects the harness; the
  remaining languages are inspected and navigated like any other function, and invoke returns
  the deterministic simulated trace. The optional container sandbox is documented in
  `docs/features/container-sandbox/`.
- **Kotlin uses `tree-sitter-kotlin-ng`.** The older `tree-sitter-kotlin` pins an incompatible tree-sitter version; `-ng` is the grammar actually in use.
- **Runtime labels are carried data, not executors.** `universal` and `node20` describe the target environment recorded in the graph for every language; they do not promise that Node can run that language.
- **Cross-file type resolution is best effort.** Types declared inside the scanned set are unpacked into return fields; imported or external types fall back to their written names.
- **Class constructors are listed as functions** alongside regular methods.
- **Node invocation is best effort.** An incompatible Node version falls back to a simulated trace with an `error` field instead of executing the function.
- **The assistant needs its own model endpoint.** It is off by default and never falls back to demo answers. Its context is deliberately bounded to the selected function and direct neighbours, so it cannot answer project-wide questions that need unrelated files.

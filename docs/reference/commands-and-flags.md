# Commands and flags

This is the reference for the `fnscope` command-line surface. It mirrors
`crates/fnscope-cli/src/cli.rs`. Every command that takes `--db` uses the per-user SQLite store
unless another file is given.

```text
fnscope [OPTIONS] [TARGET_DIR]
fnscope scan [OPTIONS] <TARGET_DIR>
fnscope open [OPTIONS] [TARGET_DIR]
fnscope projects [--db FILE]
fnscope forget <TARGET_DIR> [--db FILE]
fnscope create --path PATH --name NAME --language LANG [OPTIONS]
fnscope env [--json]
fnscope check --path DIR [OPTIONS]
fnscope generate --path DIR [OPTIONS]
fnscope mcp [OPTIONS]
fnscope schema <list|create|get|update|delete|links> ...
fnscope draft <list|create|get|update|delete> ...
```

`fnscope` with no subcommand is resolved as `open`. A bare target is shorthand for
`open <TARGET_DIR>`, and the `open` options are repeated at the top level, so
`fnscope ./src --port 4311` and `fnscope open ./src --port 4311` are the same invocation.
Top-level options conflict with subcommands.

## `open` (and bare `fnscope`)

```text
fnscope open [OPTIONS] [TARGET_DIR]
```

With no `TARGET_DIR`, `open` serves every project already in the SQLite store as a scope,
without scanning. The most recently scanned project is the default scope. Stored mode serves a
snapshot and does not watch; rescan to refresh it. The server belongs to the process: closing
it or pressing `Ctrl-C` releases the port.

With a `TARGET_DIR`, `open` scans that directory into the store, serves it and watches for
edits unless `--no-watch` is passed. The default browser opens once the port is live; set
`FNSCOPE_NO_OPEN=1` to suppress it.

| Flag | Default | Meaning |
| --- | --- | --- |
| `--port <PORT>` | `4310` | Port to listen on. |
| `--host <HOST>` | `127.0.0.1` | Host address to bind. |
| `--no-watch` | off | Disable the live file watcher. |
| `--invoke <INVOKE>` | `simulate` | How `/api/invoke` executes functions: `simulate`, `node`, `python`, `go` or `rust`. |
| `--workspace <FILE>` | none | Serve the scopes listed in a workspace config file. |
| `--scope <ID=PATH>` | none | Add or override one scope; repeatable. |
| `--default-scope <ID>` | config default | Scope served by the compatibility routes. |
| `--db <FILE>` | per-user store | Use this SQLite database. |
| `--enrich` | off | Enrich descriptions and step details with an LLM plus the local cache. |
| `--model <MODEL>` | configured model | Model name used with `--enrich`. |

## `scan`

```text
fnscope scan [OPTIONS] <TARGET_DIR>
```

Scans a directory into the store and extracts functions, call edges and data schemas. It
prints stored function, file, schema and link counts. No `.fnscope` directory is created.

| Flag | Default | Meaning |
| --- | --- | --- |
| `--out <DIR>` | none | Write `fn-graph.json` (and `enrich-cache.json` with `--enrich`) into this directory instead of storing the graph. |
| `--db <FILE>` | per-user store | Use this SQLite database. |
| `--enrich` | off | Enrich the graph using an LLM plus the local cache. |
| `--model <MODEL>` | configured model | Model name for enrichment. |
| `--include <GLOB>` | scanner defaults | Glob pattern of files to include; repeatable. |
| `--exclude <GLOB>` | scanner defaults | Glob pattern of files to exclude; repeatable. |

Default include patterns are `**/*.ts`, `**/*.tsx`, `**/*.js`, `**/*.jsx`, `**/*.rs`,
`**/*.py`, `**/*.go`, `**/*.java`, `**/*.c`, `**/*.cpp`, `**/*.cc`, `**/*.cs`, `**/*.kt`,
`**/*.php`, `**/*.rb`, `**/*.swift`, plus `**/*.prisma` and `**/*.sql` for schema extraction.

Default exclude patterns are `**/node_modules/**`, `**/dist/**`, `**/target/**`,
`**/.fnscope/**`, `**/__pycache__/**`, `**/*.test.ts`, `**/*.test.tsx`, `**/*.spec.ts`,
`**/*.spec.tsx` and `**/.*/**`.

A scan also extracts neutral data schemas from Prisma models, SQL `CREATE TABLE` statements,
exported TypeScript interfaces, type aliases and classes, Python Pydantic, SQLAlchemy and
dataclass classes, exported Go structs and Rust `pub struct`s. Schemas carry `origin`
(`authored`, `scanned` or `synced`) and `sourceFile` when extracted from code; authored schemas
are not modified by a rescan. See [languages and parsers](languages-and-parsers.md) and
`docs/features/schema-scanning/` for the full rules.

## `projects` and `forget`

```text
fnscope projects [--db FILE]
fnscope forget <TARGET_DIR> [--db FILE]
```

`projects` lists every stored project with its function and file counts, scan time and
canonical root. `forget` removes one project and its functions, steps, callers and related
rows. Other projects are untouched.

## `create`

```text
fnscope create --path PATH --name NAME --language LANG
               [--framework F] [--database DB] [--notes N]
               [--db FILE] [--json]
```

Creates the folder when it does not exist and stores a `ProjectBlueprint` with a valid empty
graph. `--language`, `--framework`, `--database` and `--notes` are freeform; nothing is
installed, scaffolded or executed.

If a healthy fnscope workspace server is already running on the same store (including the
desktop app), `create` forwards to it so the open UI updates, then falls back to the local
store if forwarding fails. The same join-first behaviour applies to `schema`, `draft`,
`check`, `generate` and `mcp`.

`--json` prints `{ok, scopeId, project}`.

## `schema`

```text
fnscope schema list   --path DIR [--db FILE] [--json]
fnscope schema create --path DIR --schema JSON|@FILE|- [--db FILE] [--json]
fnscope schema get    --path DIR SCHEMA_ID [--db FILE] [--json]
fnscope schema update --path DIR --schema JSON|@FILE|- [--db FILE] [--json]
fnscope schema delete --path DIR SCHEMA_ID [--db FILE] [--json]
fnscope schema links  --path DIR [--db FILE] [--json]
```

Reads and edits a project's language-neutral data schemas. A schema has a stable `id`, an
ordered list of fields (`id`, `name`, freeform `fieldType`, `required`, freeform `constraints`)
and relations (`id`, freeform `kind`, `targetSchemaId`, optional `label`).

- Missing ids are generated once; an update keeps the ids it sends.
- A relation target must exist in the same project.
- A delete is refused while another schema points at the target, and while a draft still
  targets it (the draft referrers are reported).
- The create/update body is the same JSON the HTTP route takes. `@FILE` reads a file and `-`
  reads stdin.
- Each schema also carries `origin` and `sourceFile` when extracted from code.
- `schema links` prints the scanned function-to-schema touchpoints (`fnId`, `schemaId`, `kind`).

`--json` prints the HTTP shape.

## `draft`

```text
fnscope draft list   --path DIR [--db FILE] [--json]
fnscope draft create --path DIR --draft JSON|@FILE|- [--db FILE] [--json]
fnscope draft get    --path DIR FN_ID [--db FILE] [--json]
fnscope draft update --path DIR --draft JSON|@FILE|- [--db FILE] [--json]
fnscope draft delete --path DIR FN_ID [--db FILE] [--json]
```

Authors behaviour before code exists. A draft has a stable `id`, a freeform `kind`, an optional
`module` and `description`, ordered typed `inputs`, ordered `steps`, `returns`, error branches
and `schemaEdges` that wire it to schemas. Missing ids are generated once; an update keeps the
ids it sends and replaces the child lists. Deleting a draft removes its child rows. `--json`
prints the HTTP shape.

## `check`

```text
fnscope check --path DIR [--db FILE] [--json]
```

Runs the deterministic blueprint gap checker over the project blueprint, schemas, drafts and
edges. Human output prints `severity rule kind:id message` per finding plus a total. `--json`
prints `{"findings":[…],"checked":{schemas,drafts,edges,rules}}`. Findings that carry a patch
name a complete update body; applying it is a normal `schema update` or `draft update`. The
check is read-only.

## `generate`

```text
fnscope generate --path DIR [--dry-run] [--overwrite] [--db FILE] [--json]
```

Turns the blueprint into source files inside the project.

- `--dry-run` returns the plan without touching disk.
- An apply writes created/updated files through a temp file and rename, then re-scans the
  project so the new functions appear in the workspace.
- Generated files carry a `fnscope:generated` marker and a `fnscope:fn=<id>` line.
- An existing target without the marker is blocked unless `--overwrite` is passed.
- The planner supports TypeScript (plain or Prisma), Python, Rust and Go. It never runs a
  package manager, and writes stay inside the project's canonical root.

## `env`

```text
fnscope env [--json]
```

Read-only probe of `node`, `python`, `go`, `cargo` and `docker` on `PATH`, honouring the
`FNSCOPE_*` runner overrides. It reports Ready / Not detected and an optional version and
never installs anything. `--json` prints `{ok, runtimes:[...]}`.

## `mcp`

```text
fnscope mcp [--db FILE] [--port 4310] [--host 127.0.0.1]
```

Runs a Model Context Protocol server over stdio so an external coding agent can create and
inspect projects. If a compatible fnscope server is already running it joins that port;
otherwise it starts the workspace server on `--port` / `--host`. Status lines go to stderr;
stdout is protocol-only.

The 15 exposed tools are `create_project`, `get_project_blueprint`, `list_projects`,
`probe_environment`, `list_schemas`, `list_schema_links`, `create_schema`, `update_schema`,
`delete_schema`, `list_drafts`, `create_draft`, `update_draft`, `delete_draft`,
`check_blueprint` and `generate_code`.

## GitHub URL sources

A GitHub URL is accepted anywhere a target directory is:

```bash
fnscope scan https://github.com/owner/repo
fnscope open https://github.com/owner/repo/tree/main/src
```

fnscope shallow-clones the public repository into the app cache, using a sparse checkout for a
folder URL, scans it and stores it like a local project. The scope is labelled
`owner/repo[/folder]`. Existing checkouts are refreshed on the next run. Private repositories
work only when local Git already has credentials; fnscope never prompts for or stores a token.
Remote mode is a snapshot: rerun the URL to refresh, and no watcher starts.

The cache root is `<data dir>/repos` and can be overridden with `FNSCOPE_CACHE`:

| OS | Default cache |
| --- | --- |
| Windows | `%LOCALAPPDATA%\fnscope\repos` |
| macOS | `~/Library/Application Support/fnscope/repos` |
| Linux | `$XDG_DATA_HOME/fnscope/repos` or `~/.local/share/fnscope/repos` |

Scanning never executes repository code; live invocation is still an explicit `--invoke`
choice.

## Workspace config

One server can serve several independent project graphs without mixing call edges or invoke
results:

```bash
./target/release/fnscope open --workspace tests/fixtures/workspace/fnscope.workspace.json
```

The config is explicit and paths are relative to the config file's directory:

```json
{
  "version": 1,
  "defaultScope": "alpha",
  "scopes": [
    {
      "id": "alpha",
      "label": "Alpha",
      "note": "orders service",
      "path": "alpha",
      "include": ["**/*.ts"],
      "exclude": ["**/*.test.ts"],
      "invoke": "simulate",
      "defaultFunctionId": "fn_example"
    },
    { "id": "beta", "label": "Beta", "path": "beta", "include": ["**/*.ts"] }
  ]
}
```

- `version` is required; unsupported versions fail instead of being guessed.
- `label` defaults to `id`; `note`, `include`, `exclude`, `invoke` and `defaultFunctionId` are
  optional. Absent globs fall back to scanner defaults.
- Absolute paths and `..` traversal are rejected.
- `--scope ID=PATH` adds or overrides a scope and is repeatable; `--default-scope` outranks the
  config's choice. `FNSCOPE_WORKSPACE` and `FNSCOPE_SCOPE` (comma-separated `ID=PATH` entries)
  are the environment fallbacks, with flags taking precedence.
- Without a workspace config, `open` keeps single-scope behaviour and serves an implicit
  default scope on the compatibility routes.

Workspace routes are additive: `GET /api/scopes`, `GET /api/scopes/<id>/fn-graph.json` and
`POST /api/scopes/<id>/invoke`; `/api/fn-graph.json` and `/api/invoke` keep serving the default
scope. The exact contract is in `docs/contract/rust-api.md`.

## Storage and data

| Item | Default location | Override |
| --- | --- | --- |
| SQLite store | `%LOCALAPPDATA%\fnscope\fnscope.db` (Windows), `~/Library/Application Support/fnscope/fnscope.db` (macOS), `$XDG_DATA_HOME/fnscope/fnscope.db` or `~/.local/share/fnscope/fnscope.db` (Linux) | `--db FILE`, `FNSCOPE_DB` |
| AI provider settings | `ai.json` beside the SQLite database | `FNSCOPE_AI_CONFIG` |
| GitHub checkout cache | `<data dir>/repos` | `FNSCOPE_CACHE` |
| Active server record | `<data dir>/server.json` | none |
| Desktop UI state | app data directory `ui-state.json` | none |

A running server records its port in `server.json`. Before a CLI command forwards work to it,
the record is trusted only after a bounded `/api/health` check reports the same `tool`,
`version` and `ui_hash`. Stale or older records are removed, not reused.

The SQLite store holds normalized projects, functions, parameters, steps, callers, errors,
return fields, schemas, schema links, drafts, blueprints, assistant sessions/messages and the
enrichment cache.

## Portable artifacts

`fnscope scan <dir> --out <out>` writes the file artifacts on request:

- `fn-graph.json` — the full function graph: functions, parameters, steps, return shapes,
  errors, call edges and source code.
- `enrich-cache.json` — the LLM enrichment cache keyed by each function's `astHash`, written
  when `--enrich` is used.

`astHash` is a SHA-256 of the function after comments and all whitespace outside string or
template literals are stripped (`sha256:<64 hex>`). Formatting-only changes leave the hash
unchanged, so the next enrichment run is a cache hit. Changing a string literal or the code's
meaning changes the hash.

## Invoke runners

`--invoke` selects the runner used by `POST /api/invoke` and `POST /api/scopes/<id>/invoke`:

| Mode | Behaviour |
| --- | --- |
| `simulate` | Default. Returns a deterministic trace built from the function's steps. Never runs project code. |
| `node` | Imports and calls the real TypeScript/JavaScript export (class methods as `Class.method`). Runs on Node 22+ with type stripping; probes `FNSCOPE_NODE`, `node`, `nodejs` and, under WSL, a Windows Node install. |
| `python` | Runs in a separate Python 3 process with a stripped environment, hard time limit and output caps. Not a filesystem or network sandbox. |
| `go` | Runs an exported free function in a generated Go harness. Primitive parameters only; methods and complex types fall back with a reason. |
| `rust` | Runs a public, synchronous, non-generic Rust function through a generated crate. Simple primitive, `String` and `&str` parameters only; unsupported signatures fall back with a reason. |

Runner defaults are a 5-second timeout, a 256 KiB cap per output pipe and a 512 MiB memory cap.
Live runners run in scratch directories and are bounded, but they execute real code; the
optional container sandbox is the stronger isolation. Incompatible or missing runtimes fall
back to a simulated trace with an `error` field instead of failing the request.

The Node runner also accepts an ordered `{method, args}` sequence for `InvokeRequest.calls`:
it constructs the class once, runs each method against that instance and returns
`{steps:[{method, ok, data, error}], finalState}`.

The desktop app currently uses `simulate` only. The browser server supports every mode above.

## Environment variables

| Variable | Purpose |
| --- | --- |
| `FNSCOPE_DB` | Default SQLite store path. |
| `FNSCOPE_NO_OPEN` | Set to `1` to keep `open` from launching the browser. |
| `FNSCOPE_CACHE` | Root of the GitHub checkout cache. |
| `FNSCOPE_WORKSPACE` | Workspace config file, when `--workspace` is absent. |
| `FNSCOPE_SCOPE` | Comma-separated `ID=PATH` scopes, when `--scope` is absent. |
| `FNSCOPE_AI_CONFIG` | Alternate `ai.json` location. |
| `FNSCOPE_ASSISTANT_API_KEY`, `FNSCOPE_LLM_API_KEY`, `OPENAI_API_KEY`, `GEMINI_API_KEY`, `ANTHROPIC_API_KEY` | Provider API key fallbacks, in that order. |
| `FNSCOPE_LLM_BASE_URL` | Provider base URL fallback; default `https://api.openai.com/v1`. |
| `FNSCOPE_LLM_MODEL` | Model fallback; default `gpt-4o-mini`. |
| `FNSCOPE_NODE`, `FNSCOPE_PYTHON`, `FNSCOPE_GO`, `FNSCOPE_CARGO`, `FNSCOPE_RUSTC` | Executable selection for live runners and `env`. |
| `FNSCOPE_CARGO_TARGET`, `FNSCOPE_INVOKE_SCRATCH` | Rust target directory and scratch root for runners. |
| `FNSCOPE_SANDBOX` | Container sandbox mode: `docker`, `podman`, `auto` or `off`. |
| `FNSCOPE_SANDBOX_IMAGE_NODE`, `_PYTHON`, `_GO`, `_RUST` | Per-runner container image overrides. |
| `FNSCOPE_MCP_SERVERS` | JSON array of `{name, command, args}` MCP servers for the assistant. |
| `FNSCOPE_TERMINAL_SHELL` | Shell used by server PTY sessions. |
| `FNSCOPE_ALLOW_REMOTE_TERMINAL` | Set to `1` to allow terminal routes from non-loopback clients. |
| `FNSCOPE_SPEECHSPARK_URL`, `FNSCOPE_SPEECHSPARK_TOKEN`, `FNSCOPE_SPEECHSPARK_VOICE` | Optional SpeechSpark voice adapter settings. |
| `FNSCOPE_DESKTOP_BIN`, `FNSCOPE_WINDOWS_CLI` | Override auto-detected binaries for `scripts/check-surfaces.sh`. |

Saved browser AI settings (`ai.json`) take precedence over the API-key/URL/model environment
fallbacks; the saved key is never returned to the browser. A loopback provider URL needs no key.
With nothing configured, enrichment falls back to deterministic text with zero API calls, and
passing `--model` without a provider exits with a readable error. Container sandbox images can
be prepared with `scripts/sandbox-images.sh`.

More on the AI provider, agent tools and permissions is in
[assistant and AI](../guides/assistant-and-ai.md). The container sandbox history is in
`docs/features/container-sandbox/`.

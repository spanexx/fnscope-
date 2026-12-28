# PRD-TRD: Project Blueprint & Stack Selection

**Slug:** blueprint-project
**Status:** Approved
**Date:** 2026-12-08

## Why This Exists

fnscope can inspect, map and run code that already exists, but it cannot start a project.
A developer who wants to design a system inside fnscope has to leave the tool, create a
folder, choose a stack, install toolchains and only then scan. That breaks the flow the
visual system architect is meant to own.

This pack adds the first authoring step: create a project, record its intended stack
(language, framework, database, notes), and open it in the workspace even when the folder
contains no code. The stack is freeform, so the user is never trapped in a framework list,
and nothing is installed or required to save the blueprint.

Every capability is exposed three ways — HTTP, CLI and MCP — so an external coding agent
can create and inspect projects while the user watches the same workspace in the UI.

## Behavioral Spec

### Scenario 1: Create a project from the CLI
**Given** an empty SQLite store and a target folder that does not exist
**When** the user runs
`fnscope create --path ./demo --name demo --language TypeScript --framework NestJS --database "PostgreSQL + Prisma" --notes "orders API"`
**Then** the folder exists, the store contains one project with that blueprint, the graph
is valid with zero functions, and the command prints the project and scope id as JSON with
`--json` or as labelled lines without it. Exit code is 0.

### Scenario 2: Create a project over HTTP
**Given** a running workspace server backed by the store
**When** `POST /api/workspace/create` receives
`{"path":".../demo","name":"demo","language":"TypeScript","framework":"NestJS","database":"PostgreSQL + Prisma","notes":"orders API"}`
**Then** the response is `200 {"ok":true,"scopeId":"project-...","project":{...blueprint...}}`,
`GET /api/scopes` includes that scope with `functionCount: 0`, `available: true` and the
same `blueprint`, and `GET /api/scopes/{id}/blueprint` returns it. No restart is needed.

### Scenario 3: Freeform stack values
**Given** the New Project dialog
**When** the user picks the "Rust + Axum" preset and then edits the database field to
`SurrealDB`
**Then** the submitted blueprint contains `database: "SurrealDB"`. The dialog never rejects
an unknown language, framework or database; only blank required fields are rejected.

### Scenario 4: Missing runtime is not a blocker
**Given** a machine where `cargo` is not on `PATH`
**When** `GET /api/env/probe` runs and the user creates a Rust project
**Then** the probe reports `cargo.ready: false` and the dialog shows "Rust not found on
PATH — you can still design your blueprint and install it later". Creation succeeds.

### Scenario 5: Empty workspace
**Given** a store with zero projects
**When** the server starts and the UI loads
**Then** `GET /api/scopes` returns `{"scopes":[],"defaultScope":"default"}` and the UI shows a
welcome state with a **New project** action, not "Could not load the workspace".

### Scenario 6: Open an empty project
**Given** a newly created project with zero functions
**When** the UI selects it
**Then** the canvas shows "This scope is empty" with an **Open folder and scan** action on
desktop (and `fnscope open <path>` guidance in the browser), the explorer shows zero functions,
and no error state or console error appears. It never offers **New project**, because the
project already exists; the top bar keeps the global create action.

### Scenario 7: External agent over MCP
**Given** `fnscope mcp --port 0` running with a temporary database
**When** an MCP client sends `initialize`, `tools/list`, then `tools/call` for
`create_project`, `get_project_blueprint`, `list_projects` and `probe_environment`
**Then** the responses are valid JSON-RPC 2.0, the created project is visible in
`GET /api/scopes` on the printed port, and stdout contains protocol JSON only.

### Scenario 8: Existing folder and rescan
**Given** a project already scanned into the store
**When** the user creates a blueprint for the same path, then rescans it
**Then** the blueprint survives the rescan and the graph is replaced normally.

### Scenario 9: Unsafe path
**Given** a create request whose `name` contains `..` or a path separator, or whose `path`
is a file
**When** it reaches the server or CLI
**Then** the request fails with a readable 400 (HTTP) or non-zero exit (CLI), no folder is
created outside the requested parent, and the store is unchanged.

### Scenario 10: Duplicate create
**Given** a project whose path is already registered
**When** create is called again with a changed framework
**Then** the same project row is updated, the blueprint reflects the new framework, and the
returned `scopeId` is stable.

### Scenario 11: Join a running desktop server
**Given** the Tauri app (or any workspace server) is running and has written
`<data dir>/server.json`
**When** the user runs `fnscope create` or an external agent runs `fnscope mcp` and calls
`create_project`
**Then** the CLI/MCP process forwards the create to that running port, no second server is
bound, the desktop UI's scope list reflects the new project, and the active `server.json`
still names the original process. When the server shuts down gracefully, `server.json` is
removed; a stale file is ignored and cleaned by the next reader.

## Simulation Contract

`docs/features/blueprint-project/simulate.sh` must demonstrate scenarios 1–5, 7 and 8 with
real commands and temporary paths:

```bash
fnscope create --path "$TMP/demo" --name demo --language TypeScript \
  --framework NestJS --database "PostgreSQL + Prisma" --db "$TMP/fnscope.db" --json
# → ok:true, scopeId, blueprint.language == "TypeScript"
fnscope env --json
# → runtimes[] contains node/python/go/cargo/docker with ready booleans
fnscope mcp --db "$TMP/fnscope.db" --port 0
# → initialize/tools/list/tools/call create_project, then GET /api/scopes shows it
curl POST /api/workspace/create ...
# → second project appears without a restart
curl POST /api/workspace/create ... name "../escape"
# → 400, no escape directory
```

The script also covers freeform stack values, a missing `cargo` that still permits a Rust
blueprint, a duplicate create that keeps the same scope id, and a real rescan whose blueprint
survives.

The shared-server scenario is checked with a running MCP host:

```bash
fnscope mcp --db "$TMP/fnscope.db" --port 0
# → "$TMP/fnscope.db.server.json" exists with {port,pid,db}
fnscope create --path "$TMP/forwarded" --name forwarded --language Go --db "$TMP/fnscope.db" --json
# → the same host answers GET /api/scopes with the new scope; no second listener
# → closing the host's stdin removes the marker
```

## Technical Design

### Data Models

Additive `fnscope-model` type (camelCase serde; options omitted when absent):

```rust
/// Intended stack saved before any code exists.
pub struct ProjectBlueprint {
    pub name: String,
    pub language: String,
    pub framework: Option<String>,
    pub database: Option<String>,
    pub notes: Option<String>,
}
```

`FnGraph`, `FnRecord` and `schemaVersion: "1.0.0"` are untouched. `ProjectBlueprint` is not
part of `FnGraph`; it is project metadata.

Store schema 4 adds:

```text
blueprints(project_id INTEGER PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
           name TEXT NOT NULL,
           language TEXT NOT NULL,
           framework TEXT,
           database TEXT,
           notes TEXT,
           updated_at TEXT NOT NULL)
```

`Store::create_project(&self, path: &Path, blueprint: &ProjectBlueprint) -> Result<ProjectSummary>`
creates the directory when missing, validates the blueprint, and writes the empty graph plus
the blueprint in one transaction for a new root. For an already-scanned root it keeps the
existing graph and updates only the project label, note and blueprint. `Store::blueprint(&self,
root: &Path) -> Result<Option<ProjectBlueprint>>` reads it. `upsert_graph` does not touch the
blueprint row, and `forget` removes every child row.

### API Contracts

- `POST /api/workspace/create` — flattened blueprint body plus `path`; `200 {ok, scopeId,
  project}`; `400` for blank name/language, unsafe name, non-directory path, or a path
  that escapes its parent; `503` when the store is unavailable. After the write it calls
  the existing registry refresh.
- `GET /api/env/probe` — `{ok:true, runtimes:[{id,label,command,ready,version}]}`. `ready`
  is a PATH/override lookup result; `version` is the first line of `--version` or `null`.
  No absolute paths. The handler is bounded and never installs.
- `GET /api/scopes/{id}/blueprint` — the blueprint or `404`; unknown scope `404`.
- `ScopeDescriptor` gains optional `blueprint`; existing fields keep their names.

### CLI

```
fnscope create --path <PATH> --name <NAME> --language <LANG>
               [--framework <F>] [--database <DB>] [--notes <N>]
               [--db <FILE>] [--json]
fnscope env [--json]
fnscope mcp [--db <FILE>] [--port 4310] [--host 127.0.0.1]
```

`create` and `env` are thin wrappers over the store/probe functions. `mcp` starts the
workspace server (stored mode, empty allowed) and runs a JSON-RPC stdio loop on the current
Tokio runtime. Stdout is reserved for protocol frames; the bound URL and errors go to stderr.
Tools: `create_project`, `get_project_blueprint`, `list_projects`, `probe_environment`.

### MCP protocol

- JSON-RPC 2.0, newline-delimited, one request per line.
- `initialize` returns `protocolVersion: "2025-06-18"`, `capabilities.tools = {}`,
  `serverInfo {name:"fnscope", version: env!("CARGO_PKG_VERSION")}`.
- Notifications get no response; malformed JSON returns `-32700`; unknown method `-32601`;
  bad params `-32602`; tool failures return a result with `isError:true`.
- `tools/list` returns each tool's `name`, `description` and JSON Schema.

### Active server discovery

`WorkspaceServer::start` writes `<data dir>/server.json` after binding:

```json
{"port": 4310, "pid": 12345, "db": "<canonical db path>"}
```

The data dir is the parent of the active `fnscope.db` (or the per-user default). The file is
`server.json` for the default store and `<db file>.server.json` for an explicit `--db`, so two
stores in one directory never collide. It is removed by `WorkspaceServer::shutdown` and by
`Drop` when the PID still matches. The Tauri app already uses `WorkspaceServer::start`, so it
participates without a separate code path.

`fnscope mcp` and `fnscope create` call a shared resolver:

1. read `server.json`;
2. bound a short `GET /api/health` on `127.0.0.1:<port>` and require
   `{"ok":true,"tool":"fnscope"}`;
3. if healthy and `db` matches the requested database (or the record has no `db`), forward
   the mutation to that port (`POST /api/workspace/create`, falling back to the local store
   plus `POST /api/workspace/refresh` when the route is unavailable);
4. if absent, unreadable, malformed, unhealthy or naming a different database, ignore it
   (removing it only when it is stale) and use the local store; `fnscope mcp` starts its own
   server on `--port`.

`fnscope mcp` never starts a second listener when step 3 succeeded; it still speaks MCP over
stdio and reads through the active server (or the same store) for the read-only tools.

### UI

`ui/src/projects/NewProjectDialog.tsx` mirrors the AI settings dialog: focus trap, Escape,
backdrop, labelled inputs, inline errors. It uses:
- a path input plus **Browse** (desktop only, `pick_folder`);
- name, language, framework, database inputs with `datalist` presets;
- four preset cards (TypeScript + NestJS + Prisma, Python + FastAPI + SQLAlchemy,
  Go + Gin, Rust + Axum) that fill blueprint metadata only;
- copy stating that stack values are metadata, codegen is framework-neutral, and no app
  scaffold or dependency install is created;
- architecture notes;
- environment badges from `/api/env/probe`, loaded when the dialog opens.

Pure helpers in `ui/src/lib/blueprint.ts` build the request and apply presets so they are
testable without a DOM. On success the dialog calls `onCreated(scopeId)`, App refreshes the
scope list, selects the scope, clears the selected function, and shows a toast.

The top bar gains a labelled **New project** button; the canvas empty state and the
zero-scope welcome state get the same action. `normalizeScopeList` accepts `[]`, so an
empty store is a welcome state instead of a compatibility fallback (D-16).

The app polls `GET /api/scopes` every 3 seconds while the document is visible and updates the
scope list in place when the set of scope ids changes. It never resets the selected scope; a
project created by an external agent or the CLI therefore appears in the running desktop
window without a second server and without a manual reload.

## Non-Goals

- No Schema blocks, Controller/Function blocks, node authoring, AI gap-checking or code
  generation; those are later features.
- No runtime, framework or package installation.
- No validation that the chosen framework exists, matches the language, or is supported.
- No authentication, remote access, multi-user sync or telemetry.
- No change to `FnGraph` schema, invoke behavior, runners or existing scopes.
- No automatic scan of the new folder (it is empty); the normal open/scan flow still runs.

## Out of Scope (Future)

- Blueprint editing after creation (the store API is ready; the UI can add it later).
- Project templates, starter files and dependency manifests.
- Stack compatibility rules and AI suggestions.
- MCP resources/prompts; Feature 1 exposes tools only.

## References

- GRILL-blueprint-project.txt — locked decisions
- docs/contract/rust-api.md — additive contract sections
- docs/drift.md — D-16
- IMPL-blueprint-project.md — execution plan
- crates/fnscope-model, crates/fnscope-store, crates/fnscope-server, crates/fnscope-cli, ui/src

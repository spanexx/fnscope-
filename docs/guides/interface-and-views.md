# Interface and views

The fnscope workspace is a single-page React UI served by the local Rust server and also
embedded in the desktop app. It has one job: let you read a function — its callers, source,
steps, returns and errors — without losing the surrounding project.

This guide covers the visible workspace: scopes, views, the blueprint canvas, the invoke
drawer, the terminal, the assistant, themes, panels and shortcuts. Provider setup and agent
behaviour are in [assistant and AI](assistant-and-ai.md).

## Layout

The workspace has a top bar, an explorer sidebar, a canvas and a set of docks:

- **Top bar** — scope switcher, search, New project, Open folder, terminal, assistant, theme
  toggle and view switcher.
- **Explorer** — searchable function list for the active scope, grouped by file or module.
- **Canvas** — the active view (Story, 1-Hop, Split, Raw or Node).
- **Breadcrumb bar** — the selected symbol trail and scope boundary controls.
- **Invoke drawer** — arguments, run controls and the execution trace.
- **Terminal dock** — command output and shell tabs.
- **Assistant dock** — the bounded assistant and blueprint check.
- **Provenance strip** — graph source, scan time, counts, invoke mode and the Live Operator
  toggle.

The explorer and assistant dock are resizable. Below roughly 1180 px the invoke drawer becomes
modal instead of docked beside the canvas.

## Projects and scopes

Every scanned project is a scope with its own manifest, call edges and invoke mode. The scope
switcher lists stored projects with real function/file counts, languages, scan time,
availability and invoke mode. Selecting one swaps the explorer, breadcrumb and canvas without
mixing two repositories.

- **Stored workspace:** running `fnscope` with no target serves every project in the database.
  The most recently scanned project is selected first.
- **Single target:** `fnscope <path>` scans and serves one directory and watches it.
- **Workspace file:** `--workspace` serves the scopes listed in a config file; see
  [commands and flags](../reference/commands-and-flags.md#workspace-config).
- **New project:** the top-bar action creates a blueprint before code exists.
- **Removal:** stored scopes have a trash icon. It removes the project from SQLite after
  confirmation and never deletes source files or the GitHub cache.

An unavailable scope stays visible with its error instead of silently disappearing.

## Views

Five views read the same selected function. Switch with the view menu or the digit keys.

| Key | View | What it shows |
| --- | --- | --- |
| `1` | **Story** | The function header, callers, inputs, ordered execution steps, returns and declared errors. |
| `2` | **1-Hop** | A focused map: callers, the current function and callees with the call edges between them. |
| `3` | **Split** | Real source beside the Story explanation, so you can check each claim against the code. |
| `4` | **Raw** | The complete `FnRecord` JSON for the selected function. |
| `5` | **Node** | The scope's reachability graph plus schema and draft cards, with boundary controls. |

Story, 1-Hop and Split are reading views. Node is the working canvas: it is where you inspect
and edit the blueprint.

### Story

The Story view is the default explanation of one function: signature, file and line,
callers, parameter meanings, deterministic step order, return shape and thrown errors. External
callers appear with a nameless `fn_id` so the UI does not invent a local definition.

### 1-Hop

The 1-Hop map shows only the selected function's immediate neighbourhood. It is useful for
answering "who calls this?" and "what does this call?" without loading the whole graph.

### Split

Split puts the real source next to the Story view. Selecting a step highlights the
corresponding source region when the adapter recorded one.

### Raw

Raw is the escape hatch: the exact record the server serves, including fields the other views
do not surface. It is the quickest way to verify that a claim in the UI matches the stored
graph.

### Node

Node renders the active scope's function reachability graph together with blueprint cards:

- **Schema cards** (`SCHEMA`) sit beside the function graph, even when the project has no
  functions yet.
- **Draft cards** (`DRAFT FN`) sit to the right of the schema region, grouped in dashed module
  containers by `module`.
- Both card types can be dragged freely; position and footprint persist per scope in UI state.
- A single click selects a card and highlights its wires; a double-click opens the inspector.
- Hovering a card shows its fields, types, required flags, constraints, inputs, steps, returns,
  errors and edges in a collision-aware popover.
- A selected wire exposes a target handle for re-routing. Dropping on empty space or pressing
  Delete removes the relation.
- A narrow scope boundary hides schema and draft cards so internal function cards stay
  readable.

External CLI or MCP writes appear on the next 3-second poll without resetting zoom or pan.

## Blueprint workspace

The blueprint is the design half of the project: a `ProjectBlueprint`, neutral data schemas,
draft functions and the edges between them.

### Schema cards

A schema card shows its name, field count and relation count. Dragging the outbound port onto
another schema starts a relation. The target card shows a live verdict:

- red for a duplicate kind,
- amber for a self-relation, an inverse relation or a target without an `id`,
- accent for a valid link.

The Schema Inspector edits fields with removable constraint pills and a `+ Rule` menu
(`unique`, `min`, `max`, `default`, `pattern`, `enum`, Custom), relations and a protected
delete. A delete is refused while another schema or a draft still targets the schema; the
referrers are reported.

### Draft cards

A draft is a function designed before it exists in code: inputs, steps, returns, error
branches and schema edges. Draft cards use the same canvas physics as schema cards. Dragging a
card's right port onto a schema opens an edge dialog (`reads`, `mutates`, `creates`, `deletes`
or a custom label); a duplicate edge warns instead of saving. The Draft Inspector edits every
field, ordered list and error branch, and the Fit control includes both regions.

### Audit and generate

Two actions close the loop from design to code:

- **Inspect Blueprint** in the assistant dock runs the deterministic gap checker and lists
  findings with severity and rule. A finding may carry a patch body; applying it is a normal
  schema or draft update.
- **Generate Code** in the Node view turns the blueprint into source files. It previews the
  plan first, writes through a temp file and rename, marks generated files, then re-scans so
  the new functions appear in the workspace.

The CLI exposes the same operations as `fnscope check` and `fnscope generate`. See
[commands and flags](../reference/commands-and-flags.md#check).

## Invoke drawer

The drawer follows the selected function and calls the scope's invoke route.

- Arguments are pre-filled from the record and can be edited before a run.
- Class methods expose a receiver/instance row so a stateful call sequence can reuse one
  instance.
- The drawer labels the server's mode honestly: `Simulate`, `Live Node`, `Live Python`,
  `Live Go`, `Live Rust` or a legacy/unknown state.
- A per-run override can force simulation or ask for the live runner. Unsupported targets fall
  back with the exact reason rather than pretending they ran.
- The trace shows ordered steps and the returned data or error. It can be expanded for a
  larger view.
- `Ctrl+Enter` (or `Cmd+Enter`) runs the current function; if the drawer is closed it opens
  first.

Simulated traces are deterministic and never execute project code. Live runners execute real
code with the bounds described in
[commands and flags](../reference/commands-and-flags.md#invoke-runners). The desktop app is
simulate-only today.

## Terminal dock

Toggle the terminal with `Ctrl+J` / `Cmd+J` or the top-bar button. The dock has two kinds of
tabs:

- **Cards** — structured renders of commands run through fnscope, including tone, tables and
  collapsible output.
- **PTY tabs** — real shell sessions rendered with xterm.js and attached to server-owned
  sessions.

PTY sessions are created, resized, written to and deleted over `/api/terminal/sessions...`.
The server limits a workspace to 32 sessions and refuses non-loopback clients unless
`FNSCOPE_ALLOW_REMOTE_TERMINAL=1`. The shell is selected by `FNSCOPE_TERMINAL_SHELL`, otherwise
`powershell.exe` on Windows, otherwise `$SHELL` or `/bin/sh`.

The dock can be resized and maximized. A disconnected session reports the gap and can reconnect
when the server returns.

## Assistant dock and Live Operator HUD

The assistant is a bounded, function-aware helper, not project-wide chat. Every request carries
the selected record, its source, immediate neighbours and steps. The dock shows the context the
server actually sent.

- Open it from the top bar. It can be docked, floated or popped out (desktop only).
- **Plan** mode reads and proposes; **Build** mode can run tools.
- **Full Access** runs standard reads, writes, patches, blueprint mutations, codegen, invoke,
  focus, UI commands and shells without prompting. **Limited Access** pauses on mutations and
  shells, previews the exact command or diff, and can remember `Always` rules.
- The **Blueprint** section runs the gap checker and applies patches.
- **Export session** downloads the conversation as Markdown or JSON.
- A running turn can be cancelled; cancelling and deleting a session are explicit actions.

The **Live Operator HUD** is a compact, draggable assistant surface over the canvas. Enable it
from the provenance strip; it is off by default. Collapsed, it is a circular status button;
expanded, it shows live tasks, recent events and a composer with dictation, read-aloud and
expand controls. It shares one assistant runtime with the dock, so a reply appears in both.

Voice and vision are optional. Dictation and read-aloud use SpeechSpark when configured;
attaching the viewport sends a screenshot to a vision-capable model. Both degrade cleanly when
unavailable. Details are in [assistant and AI](assistant-and-ai.md).

## Themes

Two palettes are bundled:

- **Paper** — the default light palette.
- **Graphite** — the dark palette.

The choice persists in `localStorage` under `fnscope-workspace-theme` and is applied before
first paint. The desktop shell passes the saved theme into the window URL so a Graphite launch
does not flash Paper.

## Detachable panels

The assistant, terminal and inspector can each be in one of three modes:

- **Docked** — in its normal shell slot.
- **Floating** — above the canvas, draggable and resizable, with persisted bounds.
- **Window** — a native window. This is available only in the Tauri desktop app.

Floating panels are clamped to the viewport so they cannot hide off-screen. Panel state
synchronizes across windows through the `fnscope-workspace-sync` channel. The browser build
hides the native pop-out control.

## Scope boundaries and breadcrumbs

The workspace header resolves a boundary at five levels:

```text
function | class | file | module | project
```

A boundary can be selected by name, symbol id or path. The header renders a clickable trail
with one-step Zoom In / Zoom Out controls.

A narrow boundary keeps all internal functions and call edges on the Node canvas and collapses
cross-boundary callers and callees into `<- N external callers` and `-> M external callees`
pins. Opening a pin lists `caller -> target @ file:line`, offers a source peek and focuses the
external function.

For cross-root work, symbol breadcrumbs index definitions, exports, direct callers, indirect
registrations and test references across every registered root. The header badge and popover
use the same facts as the `workspace.traceSymbol` tool.

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `1` … `5` | Switch to Story, 1-Hop, Split, Raw, Node. |
| `Ctrl+K` / `Cmd+K` | Focus the explorer search. |
| `/` | Focus search when not typing in a field. |
| `Ctrl+Enter` / `Cmd+Enter` | Open the invoke drawer if needed, then run. |
| `Ctrl+J` / `Cmd+J` | Toggle the terminal dock. |
| `Alt+Left` | Go back in the symbol trail. |
| `Escape` | Close the invoke drawer, blur search or close the narrow sidebar. |

Single-key shortcuts do not fire while you are editing an input, textarea, select or
content-editable element.

## Limits and surface differences

- **The desktop app is simulate-only** for invocation and hides browser-only navigation.
- **Browser PTY routes are loopback-only** by default and capped at 32 sessions.
- **Pop-out panels require the desktop app.** The browser can float but not create native
  windows.
- **The assistant is deliberately bounded** to the selected function and its immediate
  neighbours; it is not a project-wide codebase chat.
- **The Node canvas is a reading and blueprint surface.** Large projects can still be dense;
  narrow the boundary or use Story/1-Hop for a focused read.

The feature histories behind these surfaces live in `docs/features/workspace-ui/`,
`docs/features/node-view/`, `docs/features/schema-blocks/`,
`docs/features/draft-functions/`, `docs/features/hybrid-terminal/`,
`docs/features/pty-sessions/` and `docs/features/live-operator-hud/`.

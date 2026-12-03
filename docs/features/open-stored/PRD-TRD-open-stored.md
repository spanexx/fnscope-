# PRD-TRD — open the stored workspace (0.5.0)

## Problem

`fnscope open` always scans a directory. If no target is given it scans the current
directory, even though the SQLite store already contains the graphs the user wants
to inspect. Launching the UI also requires copying the printed URL into a browser,
and there is no signal that the server is private to that run.

## Goal

Bare `fnscope open` starts a private server, serves every stored project as a scope,
and opens the default browser. No scan, no new flag, no daemon. A target still scans
and serves that project, preserving today's workflow.

## Behaviour

| Invocation | Behaviour |
| --- | --- |
| `fnscope` | Open the stored workspace; no scan |
| `fnscope open` | Same as bare `fnscope` |
| `fnscope open <path>` | Scan `<path>` into the store, serve it, watch it |
| `fnscope <path>` | Same as `open <path>` |
| `fnscope open --workspace FILE` | Serve the configured workspace and scan its scopes as before |
| `fnscope open --db FILE` | Use that store for the stored workspace or target scan |

`open` without a target:

1. Opens the store named by `--db`, `FNSCOPE_DB`, or the per-user default.
2. Reads `projects` ordered by most recent scan.
3. Builds one scope per project:
   - id: `project-1`, `project-2`, ... in list order;
   - label: the stored label, or the display root when the label is empty;
   - note, display root and canonical project root from the store;
   - no manifest path, because the graph comes from SQLite.
4. Binds the listener, then opens the default browser at the bound address.
5. Serves until the process is stopped (Ctrl+C or closing the terminal).

An empty store exits with:

```text
no stored projects yet; run `fnscope scan <path>` first, or `fnscope open <path>`
```

## Browser launch

- Only after the listener binds, so a port conflict never opens a dead page.
- Uses `cmd /C start` on Windows, `open` on macOS, `cmd.exe` under WSL, and
  `xdg-open` elsewhere.
- A wildcard bind (`0.0.0.0`, `::`) opens `http://127.0.0.1:<port>`; an IPv6
  listener uses brackets.
- Non-interactive output (CI, redirected logs) prints the URL without launching.
- `FNSCOPE_NO_OPEN=1` suppresses the launch explicitly.
- If the launch command is unavailable, the URL is printed and the server keeps
  running.

## Server lifecycle

`fnscope open` is the lifetime owner. The listener runs in that process; when the
process ends the port is released. There is no background service, socket file,
autostart entry or second command to stop.

## Stored scopes

- Each stored project is served by the existing store-backed scope path
  (`project_root` plus `db_path`), with revision-based cache invalidation.
- Simulate invoke works from the stored graph.
- Live Node invoke needs the project root to exist; a missing root returns the
  existing readable invoke error.
- No file watcher runs in stored mode. Rescanning updates the graph; the next
  `open` sees the new revision.

## Security

- The existing Host/Origin guard and scope-id whitelist still apply.
- No new route and no new filesystem exposure: stored roots are only used by the
  existing invoke containment path.
- The browser URL is the bound loopback address, never a remote service.
- AI settings, key masking and assistant context are unchanged.

## Acceptance criteria

1. `fnscope open` with two stored projects serves two scopes and does not rescan.
2. The most recently scanned project is the default scope.
3. Each scope loads its stored graph through `/api/scopes/<id>/fn-graph.json`.
4. An empty store exits with the readable error above and starts no listener.
5. `fnscope open <path>` still scans, stores, serves and watches.
6. The browser opens only after a successful bind; non-TTY runs stay headless.
7. `fnscope` and `fnscope open` behave the same; no new CLI flag is required.
8. Closing the process releases the port; no background server remains.

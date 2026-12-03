# VERIFY — open the stored workspace (0.5.0)

**Status:** implemented, gated, and released as `v0.5.0`.

## Evidence

| Check | Command | Result |
| --- | --- | --- |
| Format | `cargo fmt --all -- --check` | clean |
| Workspace tests | `cargo test --workspace` | **299 passed, 0 failed** (parser 176, CLI 33, server 45, store 3, core 23, enrich 9, model 10) |
| Full gate | `bash scripts/test-all.sh` | `ALL_TESTS_OK`; `SERVER_SMOKE_OK`; `OPEN_STORED_SMOKE_OK` |
| Stored-open smoke | `bash scripts/open-stored-smoke.sh` | two stored scopes, both graphs load, empty store fails clearly |
| Culture | `bash scripts/check-culture.sh` | `CULTURE_OK`, including `ORIGIN_GATE: fnscope-cli/src/launch.rs -> docs/features/open-stored` |
| Workspace simulation | `bash docs/features/workspace-ui/simulate.sh` | `WORKSPACE_SIM_OK`; `UI_CONTRACT_OK (2 functions)` |
| UI tests | `npm --prefix ui test` | 7 passed, 0 failed (`test-all` ran them) |

## CLI tests

`cargo test -p fnscope` covers:

- `browser_url` maps `127.0.0.1`, `0.0.0.0`, `[::1]` and `[::]` to the right
  browser URL;
- a two-project store builds two scopes (`project-1`, `project-2`), one default,
  no manifest paths, a canonical `project_root` for each, and labels `alpha`/`beta`;
- a project stored with `display_root = "."` and no label becomes `fnscope`
  (its canonical directory name) instead of `.`;
- an explicit label and a real relative display root are preserved;
- an empty store returns the readable "no stored projects" error.

`cargo test -p fnscope-server` still has 45 passing tests, including the existing
store-backed scope, revision-cache and invoke coverage.

## End-to-end

A temporary store was scanned with two fixture projects, then:

```bash
./target/release/fnscope --port 4315 --no-watch --db /tmp/fnscope-open-stored.db
```

No target was passed. The server listed:

```text
project-1  beta   2 functions  available
project-2  alpha  2 functions  available
```

`/api/scopes/project-2/fn-graph.json` returned the alpha graph. No directory was
scanned. An empty store printed:

```text
Error: no stored projects yet; run `fnscope scan <path>` first, or `fnscope open <path>`
```

and started no listener.

## Browser launch

The interactive path was exercised under a pseudo-terminal with a fake
`xdg-open` (so no real browser window was opened). After the listener bound, the
fake browser received exactly:

```text
http://127.0.0.1:4317
```

The same run printed `fnscope UI on http://127.0.0.1:4317`. When the process was
stopped, port 4317 was free; there was no server to stop separately. Non-TTY runs
and `FNSCOPE_NO_OPEN=1` stay headless, which is what `test-all` uses.

## Compatibility

- `fnscope open <path>` is unchanged: `SERVER_SMOKE_OK` scans the fixture, serves
  it and invokes a function.
- `--workspace` and `--scope` still scan their configured sources;
  `WORKSPACE_SIM_OK` exercises the two-scope workspace.
- No API route, graph schema, store schema, invoke behavior or assistant context
  changed. The only server addition is the ready callback used by the CLI.

## Not covered

- A real desktop browser launch on macOS and Windows was not executed here; the
  command branches are small and the URL construction is unit-tested.
- Stored mode does not watch roots. A rescan is the refresh path; this is a
  deliberate scope decision, not a missing test.

## Release

- CI run `47058339484` on `81cb824`: green.
- Release run `47058339526`: green; four archives plus `SHA256SUMS` published at
  `v0.5.0` (Windows x64, Linux x64, macOS Intel and ARM).
- Linux and Windows archive checksums matched `SHA256SUMS`; both installed
  binaries report `fnscope 0.5.0`.
- The installed Linux and Windows binaries both served the no-target workspace:
  `project-1` beta and `project-2` alpha, both available, with no scan.

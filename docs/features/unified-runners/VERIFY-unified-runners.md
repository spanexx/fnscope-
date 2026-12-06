# VERIFY — unified language runners (unreleased)

**Status:** implemented on `main`; target release `0.9.0`.

## Evidence

| Check | Command | Result |
| --- | --- | --- |
| Format | `cargo fmt --all -- --check` | clean |
| Workspace tests | `cargo test --workspace` | **332 passed, 0 failed** (server 66) |
| Python runner tests | `cargo test -p fnscope-server runner::python` | 12 passed |
| Node runner tests (Windows Node 24) | `FNSCOPE_NODE=/tmp/fnscope-node24 cargo test -p fnscope-server node_invocation` | 2 passed, including `trace.stdout` capture |
| Handler fallbacks | `cargo test -p fnscope-server python_missing go_and_rust output_cap` | 3 passed |
| UI tests | `npm --prefix ui test` | 7 passed |
| UI source/dist | `node ui/scripts/check-ui.mjs` | `UI_CHECK_OK (60 source files)` |
| Full gate | `bash scripts/test-all.sh` | `ALL_TESTS_OK`; `SERVER_SMOKE_OK`; `OPEN_STORED_SMOKE_OK` |
| Culture | `bash scripts/check-culture.sh` | `CULTURE_OK` |
| Workspace simulation | `bash docs/features/workspace-ui/simulate.sh` | `WORKSPACE_SIM_OK` |

## End-to-end API

A temporary server was opened on `127.0.0.1:4321` with
`--invoke python` against `tests/fixtures/python_runner`:

| Request | Result |
| --- | --- |
| `add(2, 5)` | `ok:true`, `data:7` |
| `greet("Ada")` async | `ok:true`, `data:"hi Ada"` |
| `shout("hi")` with `print`, `sys.stdout.write`, `os.write(1)` | `ok:true`, `data:"HI"`, `trace.stdout` holds all three lines, envelope stays valid |
| `f()` in `missing_dep.py` | `ok:true` (simulated), `error:"Live Python unavailable: module 'missing_dep' imports 'fnscope_missing_dependency_xyz', which is not installed"` |
| `spin()` infinite loop | returned in 5.17s, `ok:true` (simulated), `error:"Live Python execution failed: python 'python3' did not finish within 5s; its process tree was killed"` |

The fixture was not modified by any run.

## Browser audit

The installed Linux build was served on `127.0.0.1:4312` with the Python fixture:

- The invoke drawer showed **Live Python** and disabled **Simulate**.
- The note reads that the process is not a filesystem or network sandbox.
- `Run live` with `{"a":2,"b":5}` returned `7`, `OK`, a 1-step trace and no console errors.
- The footer read `invoke: live python`.

## Limits

- Go and Rust are selectable and refuse with `not yet implemented`; they return the
  simulated trace with an error.
- This is process containment, not a sandbox: filesystem and network access are not
  blocked, and Windows has no memory cap. A container/VM runner is a later pack.
- Preflight resolves module-level imports statically; a guarded or dynamic import can
  still fail at execution and is reported with the same missing-package wording.
- Instance methods require a no-argument constructor; otherwise the error says so.

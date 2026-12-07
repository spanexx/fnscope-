# VERIFY — unified language runners (0.9.0)

**Status:** implemented, verified and released as `0.9.0`.

## Evidence

| Check | Command | Result |
| --- | --- | --- |
| Format | `cargo fmt --all -- --check` | clean |
| Workspace tests | `cargo test --workspace` | **337 passed, 0 failed** (server 71) |
| Python runner tests | `cargo test -p fnscope-server runner::python` | 16 passed |
| Receiver tests | `cargo test -p fnscope-server receiver class_name` | stateful `12`, bad kwargs, ambiguity, unknown class all pass |
| Go runner tests | `cargo test -p fnscope-server runner::go` | 7 passed: Add, bool/int64, noisy stdout, unexported, map param, panic, timeout |
| Rust runner tests | `cargo test -p fnscope-server runner::rust` | 7 passed: add, bool, noisy stdout, private, Vec param/async/generic, panic, timeout |
| Node runner tests (Windows Node 24) | `FNSCOPE_NODE=/tmp/fnscope-node24 cargo test -p fnscope-server node_invocation runner::node` | 8 passed, including `trace.stdout` capture and receiver cases |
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
| `NeedsFactor(factor=3).scale(4)` with `className`/`receiverArgs` | `ok:true`, `data:12` |
| `Counter(start=10).add(5)` in Node with `className`/`receiverArgs` | `ok:true`, `data:15` |
| Node bare `run()` shared by `Alpha`/`Beta` | ambiguity error; with `className: "Beta"` returns `"beta"` |
| Go `Add(2,3)` | `ok:true`, `data:5` |
| Go `Noisy("hi")` | `ok:true`, `data:"HI"`, `trace.stdout` holds `go noise` |
| Rust `add(2,3)` | `ok:true`, `data:5` |
| Rust `shout("hi")` | `ok:true`, `data:"HI"`, `trace.stdout` holds `rust noise` |
| `scale(4)` without receiver args | `ok:false`, `cannot construct NeedsFactor ... factor` |
| `run()` with two classes defining it | `ok:false`, ambiguity names `Alpha` and `Beta`; with `className` returns the chosen value |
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
- Go runs exported free functions with `string`, `int`, `int64`, `float64` or
  `bool` parameters. Methods, generics, variadics, complex types, multiple returns
  and `package main` are refused in preflight with exact reasons.
- Go builds the generated harness with a 60s compile budget, then runs it under
  the caller's timeout. It reuses the host Go caches.
- Rust builds the generated crate with a 120s compile budget, then runs it under
  the caller's timeout. It is Unix-only for now because stdout isolation uses file
  descriptors; host cargo/rustup caches are reused.
- This is process containment, not a sandbox: filesystem and network access are not
  blocked, and Windows has no memory cap. A container/VM runner is a later pack.
- Preflight resolves module-level imports statically; a guarded or dynamic import can
  still fail at execution and is reported with the same missing-package wording.
- Instance methods construct a receiver from `receiverArgs`; without it, a
  constructor that needs state fails with the exact `TypeError`. Static and class
  methods ignore receiver arguments.
- The UI receiver row is optional and collapsed; a caller that needs a class can
  name it, otherwise a bare method must be unique in its module.

## Release

`v0.9.0`, release run `47739150676` green. Four platform archives plus
`SHA256SUMS`; Linux and Windows checksums matched and both installed binaries
report `fnscope 0.9.0`.

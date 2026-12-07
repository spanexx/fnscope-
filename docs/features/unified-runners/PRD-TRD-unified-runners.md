# PRD-TRD — unified language runners (0.9.0)

## Problem

Live execution is one hard-wired Node path. It inherits the host environment,
has no pipe cap, reports a Node-specific fallback, and cannot grow to Python, Go
or Rust without copying the same process plumbing. The UI also hard-codes the
label "Live Node".

## Goal

One `Runner` contract behind `simulate | node | python | go | rust`. Python
executes now; Go and Rust refuse honestly and fall back to the simulated trace.
Every live runner is bounded, environment-clean and emits one strict JSON
envelope.

## Runner contract

### Input

| Field | Meaning |
| --- | --- |
| `project_root` | Canonical scope root; the harness may add it to its import path. |
| `module_path` | Canonical target file, already contained by the scope root. |
| `function_name` | Export name, optionally `Class.method`. |
| `class_name` | Optional exact class for a bare method target. |
| `receiver_args` | Optional constructor JSON for an instance-method receiver. |
| `param_names` | Manifest parameter names for named binding. |
| `args` | Parsed JSON arguments from `InvokeRequest`. |
| `timeout` | Server-owned wall clock (default 5s). |
| `max_output_bytes` | Server-owned per-pipe cap (default 256 KiB). |
| `max_memory_bytes` | Best-effort address-space cap (default 512 MiB). |

### Output

Exactly one JSON object on stdout:

```json
{ "ok": true, "data": null, "error": null, "trace": {} }
```

- `trace` entries use the existing `{ "status": string, "output": string }` shape.
- The Rust parser refuses trailing bytes, so a second write is a failure.
- Python writes the envelope to a saved descriptor and exits with `os._exit` so
  `atexit` handlers and background threads cannot append.

### Receiver

`InvokeRequest` gains optional `className` and `receiverArgs` fields; both are
omitted when absent, so the old `{fnId,args}` shape stays valid.

- `className` selects that exact class on the module. A wrong name is a clear
  error, not a guess.
- Without `className`, a bare method name resolves to a unique class method; a
  shared name returns an ambiguity error naming every candidate.
- `receiverArgs` constructs an instance-method receiver:
  - object → keyword arguments in Python, values in key order in Node
  - non-object → one positional argument
  - absent → no-argument constructor
- `@staticmethod` / `@classmethod` in Python and `static` methods in Node ignore
  `receiverArgs`; Node calls them on the constructor without constructing.
- Constructor errors are returned with the exact exception/`TypeError` text.
- A bare method shared by several exported classes is an ambiguity error naming
  every class, in both harnesses.

The invoke drawer exposes this as a collapsed **Receiver (optional)** row with
a class name and constructor JSON, so it does not add density until opened.

## Modes

| Mode | Behavior |
| --- | --- |
| `simulate` | Deterministic graph replay; no process. |
| `node` | Existing Node 22+ harness, now with clean env and caps. |
| `python` | New Python 3 harness. |
| `go` | Go 1.20+ harness for exported free functions with primitive parameters. |
| `rust` | Rust harness for public, synchronous, non-generic free functions with simple parameters. |

The mode is a server-owned scope property (`--invoke` or workspace config). The
browser cannot switch it per request and cannot raise limits. Node captures
`console.*` and `process.stdout.write` into `trace.stdout`, and translates its
argv paths with `wslpath -w` when it launches a Windows `.exe` from WSL.

## Preflight and fallback

`preflight()` is a separate phase that does not import the target:

1. Interpreter/runtime exists and is new enough.
2. Target file is readable and the module path is contained.
3. Python source parses (`ast.parse`).
4. Module-level imports resolve (`importlib.util.find_spec`); the first missing
   top-level package is named.
5. A static `def` / `async def` / `Class.method` check is advisory, because a
   re-export can be callable without a literal `def`.

Fallback wording:

- Preflight: `Live Python unavailable: <exact reason>`.
- Harness/startup/timeout/protocol: `Live Python execution failed: <reason>`.
- Node keeps `node '<exe>' invocation failed: <reason>`.
- Go/Rust: `Live Go unavailable: <reason>` / `Live Rust unavailable: <reason>`.

A target exception is not a fallback: it returns `ok:false` with the exception
text and the simulated steps merged under the harness trace. This keeps the real
error visible instead of replacing it with a fake success.

## Python harness

- `python3 -I -B -u` (or `FNSCOPE_PYTHON`), so host `PYTHON*` settings and user
  site-packages do not leak in.
- Loads by dotted module name when the file sits under the root and the imported
  file matches; otherwise `importlib.util.spec_from_file_location`.
- Adds `root`, `root/src` and the file directory to `sys.path` before import.
- Resolves top-level functions, `async` functions, static/class methods, and
  instance methods on a no-argument receiver.
- Binds named arguments with `inspect.signature`; a single manifest parameter
  falls back to the whole object, matching Node.
- `inspect.isawaitable` plus `asyncio.run` for coroutines.
- File-descriptor capture with a bounded in-memory pipe; stdout becomes a
  `trace.stdout` entry.
- Exceptions return `TypeName: message`; the bounded traceback goes to
  `trace.exception`.
- Non-JSON return values return `ok:false` with a clear serialization error.
- Unix resource limits: address space and CPU. Windows has time/output caps only.

## Go harness

- Preflight runs `go version` (1.20+), walks up to `go.mod`, derives the package
  import path, and parses the target file without compiling it.
- Only **exported free functions** are accepted. Methods and `package main` are
  refused with specific reasons.
- Parameters may be `string`, `int`, `int64`, `float64` or `bool`; grouped names
  like `a, b int` are supported. Variadic, pointer, map and other types are
  refused in preflight with the exact type.
- A temporary module imports the target package through a local `replace`, and a
  generated `main.go` decodes the JSON file into typed locals, calls the
  function, and emits the standard envelope.
- The harness is built with a 60s compile budget, then the binary runs under the
  caller's wall-clock deadline. `os.Stdout` is drained into a bounded buffer and
  becomes `trace.stdout`; panics return `ok:false`.
- The host `GOCACHE`/`GOMODCACHE`/`GOPATH` are reused so a scratch HOME does not
  force a cold build; `GOTOOLCHAIN=local` prevents a toolchain download.

## Rust harness

- Preflight runs `cargo --version` and `rustc --version` (1.70+), finds the
  nearest `Cargo.toml` with `[package]`, requires `src/lib.rs`, and parses the
  target file without compiling it.
- Only **public, synchronous, non-generic free functions** are accepted. Methods,
  nested functions, `pub(crate)`, private, async, unsafe and generic functions are
  refused with specific reasons.
- Parameters may be `i8..i128`, `u8..u128`, `isize/usize`, `f32/f64`, `bool`,
  `char`, `String` or `&str`.
  `Result`/multiple returns, `impl`/`dyn` and complex parameter types are refused.
- A temporary crate depends on the target crate by path and includes a generated
  `main.rs` that decodes JSON into typed locals, calls the function inside
  `catch_unwind`, and emits the standard envelope.
- The harness compiles with a 120s budget, then runs under the caller's deadline.
  On Unix, stdout is redirected through a file descriptor; on Windows, the stdout
  handle is swapped for a file and restored before the envelope is emitted. Both
  become `trace.stdout`; panics return `ok:false`.
- Host `CARGO_HOME`, `RUSTUP_HOME` and a shared target cache are reused;
  `CARGO_NET_OFFLINE=true` avoids a network fetch.

## Security boundary

Implemented:

- Separate process tree, killed with the group on timeout or output overflow.
- Private scratch directory (0700 on Unix) as the working directory.
- Environment allow-list; secrets and `FNSCOPE_*` are dropped.
- Per-pipe byte caps with a reader that stops and signals the parent.
- Canonicalized module paths that cannot escape the scope root.
- No shell interpolation; arguments are passed as separate `argv` entries.
- Strict envelope parsing.

**Not implemented and not claimed:**

- Filesystem read/write confinement or network isolation in the default process lane.
- seccomp/namespaces/VM isolation.
- A hard Windows memory cap; the Job Object ceiling is best-effort after spawn.
- Defense against in-process tampering by the target itself.

`FNSCOPE_SANDBOX=docker|podman|auto` provides opt-in container containment; see
`docs/features/container-sandbox/`. Certified vulnerability testing still needs a
VM-grade runner.

## CLI and UI

- `--invoke` accepts `simulate|node|python|go|rust`.
- Workspace config `invoke` accepts the same strings through serde.
- `ScopeDescriptor.invokeMode` keeps its wire name and now carries the new
  lowercase values.
- The invoke drawer shows `Live Node`, `Live Python`, `Live Go` or `Live Rust`
  and states the containment limit in plain English.

## Fixtures and tests

`tests/fixtures/python_runner` (separate from the parser fixture
`tests/fixtures/python_app`):

- `runner_app.py`: sync `add`, `async greet`, `raises`, `unserializable`, `read_env`,
  and a `Greeter` with instance, static and class methods.
- `noisy.py`: `print`, `sys.stdout.write` and `os.write(1, ...)`.
- `missing_dep.py`: module-level import of a package that is not installed.
- `loop.py`: an infinite loop for the timeout path.

Coverage: sync, async, class method, noisy stdout, bad signature, missing
dependency (unit + handler fallback), timeout, target exception,
unserializable return, environment scrub, output-cap kill, Go/Rust refusal.

## Non-goals

- A generic Go/Rust harness.
- Per-request mode switching.
- A container runtime.
- Changing `InvokeRequest`, `InvokeResponse`, `FnGraph` or `TraceEntry`.

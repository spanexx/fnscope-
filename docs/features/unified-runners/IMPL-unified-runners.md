# IMPL — unified language runners (0.9.0)

## Model

`crates/fnscope-model/src/lib.rs`

- `InvokeRequest` gains optional `class_name` and `receiver_args`, serialized as
  `className` and `receiverArgs` and skipped when absent.
- The existing `fnId`/`args` wire shape stays valid; older requests decode with
  both new fields as `None`.

## Server

`crates/fnscope-server/src/runner/mod.rs` (new)

- `InvokeMode`-keyed `Runner` trait with `preflight` and `execute`.
- `RunTarget` resolves one manifest function into a canonical, contained target.
- `RunLimits` holds the server-owned timeout, pipe cap and memory cap.
- `Envelope` is the only accepted stdout shape; `From<Envelope>` builds the
  existing `InvokeResponse`.
- `Failure { stage, reason }` distinguishes preflight from execution so the
  handler can word the fallback correctly.
- `invoke()` creates the scratch directory, runs preflight, then execution.
- `apply_clean_env()` whitelists `PATH`, locale/timezone and the Windows loader
  variables; `HOME`/`TMPDIR`/`TEMP`/`TMP` point at scratch.
- `TempDirGuard` uses a private 0700 directory on Unix and removes it on drop.
- `RunTarget` carries optional `class_name` and `receiver_args`, copied from the
  optional `InvokeRequest.className`/`receiverArgs` fields.
- `UnsupportedRunner` now only covers the defensive Simulate path; Go and Rust
  have real runners.

`crates/fnscope-server/src/runner/exec.rs` (new)

- `execute_bounded()` moved from `lib.rs`.
- Adds `max_output_bytes`: a reader stops at the cap, sets a flag, and the wait
  loop kills the process tree. Both stdout and stderr share the same cap.
- Keeps the process-group setup, timeout, and descendant kill.

`crates/fnscope-server/src/runner/node.rs` (new)

- Existing Node template and export/method calling moved here.
- Preflight checks `node --version` and requires major 22+.
- Uses `execute_bounded` and `apply_clean_env`; passes
  `--max-old-space-size` from `max_memory_bytes`.
- Captures `console.*` and `process.stdout.write` into a `trace.stdout` entry,
  and emits the envelope through the saved original write.
- Resolves an explicit `className` first, then a dotted `Class.method`, then a
  bare exported function, then a unique exported class method. A shared bare
  method is an ambiguity error that names every class.
- Constructs an instance receiver from `receiverArgs`: an array is spread, an
  object contributes its values in key order, a scalar is passed once, and an
  absent value calls `new Class()`. Static methods run on the constructor and
  ignore receiver arguments. Constructor failures are returned as `ok:false`.
- When the executable is a Windows `.exe` on Unix, translates the runner, args,
  receiver and module argv paths with `wslpath -w`; the Unix `current_dir` stays
  native.
- Error and fallback wording is unchanged for Node.

`crates/fnscope-server/src/runner/python.rs` (new)

- `PythonRunner` selects `FNSCOPE_PYTHON`, then `python3`, then `python`, and
  requires major version 3.
- Writes `python_harness.py` into scratch, runs `preflight` then `run` with
  `-I -B -u`, a clean environment, and `execute_bounded`.
- Writes `receiver.json` when constructor arguments are present and passes
  `--class-name` / `--receiver` only when supplied.
- Parses `PreflightReport` and `Envelope` strictly.

`crates/fnscope-server/src/runner/python_harness.py` (new, embedded)

- `preflight`: AST parse, module-level import resolution, advisory function
  lookup. Does not import the target.
- `run`: fd-level stdout capture through a bounded pipe, module loading by name
  or file location, function/class-method resolution, signature-guided argument
  binding, async support, JSON serialization check, bounded traceback.
- `resolve_function` honors an explicit `--class-name`, falls back to a unique
  bare method, and reports ambiguity by class names.
- `construct_receiver` uses `inspect.signature(cls.__init__).bind` for object
  arguments, passes a non-object value positionally, and defaults to `cls()`.
- Envelope is written to a saved fd and the process exits with `os._exit`.

`crates/fnscope-server/src/runner/go.rs` (new)

- `GoRunner` verifies `go version` and statically analyses the target file:
  module root, package import path, exported free function or method, grouped
  primitive parameters, single return.
- Generates a temporary module with `require` + local `replace` and a `main.go`
  that decodes JSON into typed locals, constructs a method receiver from
  `receiverArgs` when needed, calls the function, captures `os.Stdout` through a
  bounded pipe, and emits the standard envelope.
- Builds the harness with a 60s budget, then runs the binary under the caller's
  timeout. Host Go caches are passed; `GOTOOLCHAIN=local`.
- Refuses `package main`, generics, variadics, unsupported parameter types,
  multiple returns and error returns with exact reasons. A method target without a
  class name is refused before compilation.

`crates/fnscope-server/src/runner/rust.rs` (new)

- `RustRunner` verifies cargo/rustc, finds the nearest crate manifest, requires a
  library target, and statically validates a public synchronous non-generic free
  function with simple parameters.
- Generates a temporary crate with a path dependency on the target and a `main.rs`
  that decodes typed JSON, calls the function inside `catch_unwind`, captures
  stdout through Unix file descriptors or the Windows stdout handle, and emits the
  standard envelope.
- Builds with a 120s budget and runs under the caller's timeout; host cargo/rustup
  caches and a shared target directory are reused with `--offline`.
- Refuses private/`pub(crate)`, methods, async, unsafe, generic, `Result`/multiple
  returns and unsupported types. Supported scalars span 128-bit integers,
  `usize/isize` and `char`.

`crates/fnscope-server/src/lib.rs`

- `InvokeMode` gains `Python`, `Go`, `Rust` (lowercase serde names).
- The invoke handler dispatches every non-simulate mode through `runner::invoke`
  on a blocking task, under the renamed `runner_slots` semaphore.
- Fallbacks now use `runner::failure_message(mode, failure)`.
- The simulated trace is always merged under the harness trace.
- `resolve_module_path` becomes `pub(crate) resolve_module` returning
  `(project_root, module_path)`.
- Old Node-only helpers (`run_node`, `RUNNER_TEMPLATE`, `TempDirGuard`,
  `run_bounded`, `js_string`, `node_executable`) were removed from `lib.rs`.

`crates/fnscope-server/src/workspace.rs`

- `MAX_NODE_RUNS` becomes `MAX_RUNNER_RUNS`; the limit is still four.

## CLI

`crates/fnscope-cli/src/cli.rs`

- `InvokeKind` gains `Python`, `Go`, `Rust`; the mapping covers all five.
- The rejection test now uses `ruby`; a new test proves every accepted value.
- Workspace config needs no extra change because `InvokeMode` owns the serde
  names.

## UI

`ui/src/lib/types.ts`, `ui/src/api.ts`

- `InvokeMode` is `simulate | node | python | go | rust`; the normalizer accepts
  all five lowercase values.
- `InvokeRequest` gains optional `className`/`receiverArgs`; `invokeFunction`
  only adds them when supplied.
- `InvokeReceiver` names the optional class/constructor pair.

`ui/src/invoke/InvokeDrawer.tsx`

- A collapsed **Receiver (optional)** row holds the class name and constructor
  JSON. Invalid JSON is a local error and never reaches the server.
- The row is closed by default and resets with the function.

`ui/src/invoke/useInvoke.ts`

- `run` accepts an optional receiver and forwards it to `invokeFunction`.

`ui/src/lib/invokeMode.ts` (new)

- `isLiveMode`, `liveRunnerLabel`, `responseLabel` replace the repeated
  `=== 'node'` branches.

`ui/src/invoke/InvokeDrawer.tsx`, `InvokeEmpty.tsx`, `TraceOutput.tsx`

- The live button is enabled for every live mode and carries the right label.
- Python copy says explicitly that the process is not a filesystem/network
  sandbox.
- Go/Rust copy says the harness is not implemented and a run falls back.

`ui/src/components/ProvenanceStrip.tsx`

- Footer mode label follows the shared helper.

`ui/dist` rebuilt.

## Fixtures and tests

`tests/fixtures/python_runner/` adds `runner_app.py`, `noisy.py`, `missing_dep.py`,
`loop.py`; it is separate from the parser fixture `tests/fixtures/python_app/` so
the two do not share a top-level module name.

`tests/fixtures/go_runner/` adds `go.mod` and `math.go` with a working `Add`,
noisy `Noisy`, bool/int64 functions, an unexported function, an unsupported
`map[string]int` parameter, a panicking function and an infinite loop.

`tests/fixtures/node_runner/` adds `classes.mjs` with a stateful `Counter`, a
constructor that throws when its factor is missing, `Alpha`/`Beta` sharing
`run`, and a noisy `shout`.

`tests/fixtures/rust_runner/` adds a library crate with a public `add`, noisy
`shout`, bool `flag`, private `hidden`, `Vec<i64>` `bad`, async `later`, generic
`generic`, panicking `boom` and infinite `spin`.

New coverage:

- `runner::python::tests`: sync, async, `Class.method`, bare method-name
  resolution, no-argument receiver, constructor-required receiver error,
  `NeedsFactor(factor=3).scale(4) -> 12`, bad constructor kwargs, shared-method
  ambiguity with `class_name` disambiguation, unknown class name, noisy fd
  stdout, bad signature, missing dependency, timeout, target exception,
  unserializable return, environment scrub.
- `tests`: real Python handler run, stateful receiver through `className` /
  `receiverArgs`, missing-dependency handler fallback with the exact package
  name, output-cap kill.
- `runner::go::tests`: exported Add, bool/int64, noisy stdout, unexported
  refusal, unsupported signature, panic, timeout.
- `runner::rust::tests`: public Add, bool, noisy stdout, private, unsupported
  `Vec<i64>`, async, generic, panic, timeout.
- `runner::node::tests`: stateful Counter, static method, missing constructor,
  shared-method ambiguity, noisy stdout.
- `tests`: Python and receiver handler coverage; the old Go/Rust refusal test is
  gone because both lanes now execute.
- `runner_app.py` adds `NeedsFactor`, `Alpha` and `Beta` (the last two share
  `run`).

## Decisions

- **Server-owned limits.** `timeoutMs`/`maxOutputBytes` live in `RunLimits`, not
  `InvokeRequest`; a browser cannot raise them.
- **Preflight does not import.** Static AST/import checks avoid running target
  top-level code twice or before the deadline.
- **Target errors stay target errors.** A `ValueError` is returned as `ok:false`
  with the simulated trace, not disguised as a successful simulation.
- **Explicit class wins.** `className` bypasses bare-method guessing; without it,
  a shared method name is an error naming every candidate.
- **Receiver args are constructor-only.** They are never merged into the called
  function's arguments, and static/class methods ignore them.
- **Honest containment wording.** The UI and docs say process containment, not
  sandbox.
- **Node parity.** Node keeps its scratch-adjacent location for the WSL/Windows
  path constraint (D-1) and its existing error prefixes.

## Version

Released as `0.9.0`. `InvokeRequest`,
`InvokeResponse`, `FnGraph`, `TraceEntry` and the route shapes are unchanged.

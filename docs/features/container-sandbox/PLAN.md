# Container sandbox — architecture and implementation plan

**Status:** implemented on `feature/container-sandbox`; the plan below remains the
architecture reference. See `IMPL-container-sandbox.md` and
`VERIFY-container-sandbox.md`.

## Why

The current runners are **process containment**, not a security sandbox:

- a private scratch directory and working directory;
- a stripped environment;
- a timeout with process-tree kill;
- stdout/stderr caps;
- best-effort Python address-space limits;
- canonicalized target paths.

Repository code can still read the host filesystem, read host environment values
that survive the allow-list, and use the network. That is not acceptable for
certified vulnerability testing. The container runner is the next layer.

## Goals

- No network from target code (`--network=none`).
- Read-only project and image root.
- A small writable `/tmp` only, with a hard size cap.
- CPU, memory and PID limits.
- Non-root UID/GID.
- All Linux capabilities dropped, `no-new-privileges`.
- A hard wall clock, output cap and cleanup that also kills the container when
  the Rust-side deadline expires.
- Honest fallback when Docker/Podman is unavailable; never silently claim a
  sandbox that did not run.

## Non-goals

- A VM boundary, gVisor or Kata. Docker shares the host kernel.
- A network proxy or package installation during a run.
- Windows containers.
- Writing into the target project.
- A per-request sandbox toggle; the sandbox is server configuration.

## Runtime choice

Support **Docker or Podman** through one CLI adapter:

```text
FNSCOPE_SANDBOX=auto|docker|podman|off     (default: auto)
FNSCOPE_SANDBOX_IMAGE_NODE=fnscope/node:1
FNSCOPE_SANDBOX_IMAGE_PYTHON=fnscope/python:1
FNSCOPE_SANDBOX_IMAGE_GO=fnscope/go:1
FNSCOPE_SANDBOX_IMAGE_RUST=fnscope/rust:1
FNSCOPE_SANDBOX_REQUIRED=0|1                (default: 0)
```

`auto` probes `docker version` then `podman version`, with a short bounded
timeout. `off` uses the current process runner. `required=1` turns a missing
runtime into a preflight refusal instead of a warning fallback.

## Container contract

Each live run becomes one `run` invocation. The host scratch directory holds the
harness, args and receiver JSON. It is mounted **read-only** at `/work`; the
project root is mounted **read-only** at `/workspace`; `/tmp` is a tmpfs.

```text
runtime run --rm --name fnscope-run-<id> --cidfile <scratch>/cid
  --network=none
  --read-only
  --tmpfs /tmp:rw,noexec,nosuid,nodev,size=64m,mode=1777
  --user 65534:65534
  --cap-drop=ALL
  --security-opt=no-new-privileges
  --pids-limit=64
  --memory=512m --memory-swap=512m
  --cpus=1
  --ulimit nofile=64:64
  --workdir=/tmp
  --mount type=bind,src=<project_root>,dst=/workspace,readonly
  --mount type=bind,src=<scratch>,dst=/work,readonly
  --env HOME=/tmp --env TMPDIR=/tmp
  --env PYTHONDONTWRITEBYTECODE=1
  --env GOCACHE=/tmp/go-cache --env GOMODCACHE=/tmp/go-mod
  --env CARGO_HOME=/tmp/cargo --env CARGO_NET_OFFLINE=true
  <image> <runner command>
```

Path mapping:

| Host | Container |
| --- | --- |
| project root | `/workspace` |
| target module | `/workspace/<relative file>` |
| scratch | `/work` |
| harness / args / receiver | `/work/...` |
| writable cwd | `/tmp` |

The runners receive container paths in their `RunTarget`/argv. The existing Node
Windows-Node path translation is not used inside a Linux container.

## Runner abstraction

Add `crates/fnscope-server/src/runner/sandbox.rs`:

```rust
pub(crate) struct SandboxSpec {
    pub runtime: RuntimeKind,          // Docker | Podman
    pub image: String,
    pub project_root: PathBuf,
    pub scratch: PathBuf,
    pub limits: RunLimits,
    pub entrypoint: Vec<OsString>,
    pub env: Vec<(String, String)>,
}

pub(crate) struct Sandbox {
    runtime: RuntimeKind,
    container_id: Option<String>,
}

impl Sandbox {
    pub(crate) fn detect(mode: SandboxMode) -> Result<Option<Self>, String>;
    pub(crate) fn command(&self, spec: &SandboxSpec) -> Command;
    pub(crate) fn cleanup(&mut self);
}
```

The flow inside `runner::invoke` becomes:

1. Create the private scratch directory (unchanged).
2. Run the existing preflight.
3. If a sandbox is configured and available, rewrite `RunTarget` paths to
   `/workspace/...` and pass the harness paths as `/work/...`.
4. Run `runtime run ...` through `execute_bounded`.
5. On timeout/output overflow, the `Sandbox` guard calls
   `runtime rm -f <cid>` (or `kill` then `rm -f`) because killing the Docker CLI
   does not stop the daemon-side container.
6. Parse the one-object envelope exactly as today.
7. Record a `trace["sandbox"]` entry with `status: "container"` and a short
   runtime/image label; on fallback use `status: "process"` plus the reason.

`execute_bounded` stays the single time/output authority. The sandbox adds a
second cleanup path; it does not duplicate the timeout loop.

## Images

Build one small image per language, pinned by digest:

| Image | Base | Contains |
| --- | --- | --- |
| `fnscope/node` | `node:22-bookworm-slim` | node only |
| `fnscope/python` | `python:3.13-slim` | python only |
| `fnscope/go` | `golang:1.25-bookworm` | go toolchain + module cache |
| `fnscope/rust` | `rust:1.99-slim` | cargo/rustc + registry cache |

Rules:

- Create a dedicated non-root user in the image, but run with `--user 65534` so a
  project file owner cannot be impersonated.
- No package manager calls at runtime; no network.
- Pre-populate Go/Rust dependency caches only for the fixture images. Real
  projects must either vendor dependencies or accept an honest offline build
  failure.
- Images carry `LABEL org.fnscope.sandbox=1` and the runner verifies it before
  use, so a random image cannot be passed as a trusted sandbox.
- `scripts/build-sandbox-images.sh` builds locally; CI publishes tagged images.
  The default image names are stable; digests are pinned in a generated file.

## Fallback rules

| Situation | Behaviour |
| --- | --- |
| `FNSCOPE_SANDBOX=off` | Current process runner; no warning. |
| `auto`, no runtime | Current process runner + `trace.sandbox` warning `container runtime unavailable: ...`. |
| `required=1`, no runtime | Preflight refuses: `Live X unavailable: container sandbox required but docker/podman was not found`. |
| Image missing and `sandbox build` not enabled | Fallback with `container image ... is not present`. |
| Container exits non-zero | Execution failure with the container stderr; no simulated success. |
| Timeout | Kill container, return `Live X execution failed: did not finish within ...`. |

The UI keeps the existing live-run labels; the trace shows `container` vs
`process` so the user can see which boundary ran the code.

## Security invariants

- `--network=none`, no DNS, no host network namespace.
- Project and scratch mounts are read-only; only `/tmp` is writable, capped.
- Root filesystem is read-only.
- Non-root user, all capabilities dropped, no new privileges.
- PID, memory and CPU limits; OOM kills the container, not the host.
- No host environment, no Docker socket, no SSH agent, no cloud metadata.
- The container name/ID is unique; cleanup always runs, including on panic.
- The Rust-side timeout must kill the container even if the CLI is killed.
- Docker daemon membership is root-equivalent; document that the sandbox protects
  against repository code, not against a malicious local user with daemon access.
- Kernel exploits are out of scope; use a VM/gVisor for that threat model.

## Implementation steps

1. **Detection + command builder** (`sandbox.rs`): runtime probe, image label
   check, `SandboxSpec`, `Command` assembly, unique name, cidfile, cleanup guard.
2. **Path translation**: a small `SandboxPaths` helper mapping host project,
   module and scratch paths to `/workspace`, `/work` and `/tmp`. Keep the process
   runner path unchanged when the sandbox is off.
3. **Cleanup on timeout**: extend the blocking task to hold the guard; on `Err`
   from `execute_bounded`, call `cleanup()` before returning the failure.
4. **Runner adaptation**: `node.rs`, `python.rs`, `go.rs`, `rust.rs` build the
   container command instead of the host command when a sandbox is active. The
   harness scripts are unchanged except for path roots.
5. **Trace metadata**: add a `sandbox` trace entry (`container`/`process` and the
   runtime/image/reason). No `InvokeResponse` schema change.
6. **Configuration**: CLI flags or env only; no browser control. Add
   `--sandbox auto|docker|podman|off` and `--sandbox-required` to `fnscope open`
   after the contract is reviewed.
7. **Images + CI**: Dockerfiles, build script, digest pinning, a CI job that only
   builds images on release tags.
8. **UI**: a tiny `container`/`process` badge in the trace header; the existing
   live mode label stays.

## Test plan

Unit tests (no daemon):

- command builder contains every invariant flag;
- path mapping never escapes `/workspace`;
- missing runtime produces the exact fallback reason;
- `required=1` refuses in preflight;
- unique container names/cidfiles;
- cleanup guard calls `rm -f` on drop.

Integration tests (`FNSCOPE_SANDBOX_TEST=1`, Docker required):

- Python `add(2,5)` returns 7 inside the container;
- a target that tries `socket.connect` fails with the network error;
- a target that writes `/workspace/x` fails; `/tmp/x` succeeds;
- a target that forks more than the PID limit fails cleanly;
- a target that allocates more than the memory limit is OOM-killed;
- an infinite loop is killed at the deadline and the container is gone;
- stdout noise is still captured in `trace.stdout`;
- fallback path is recorded when the runtime is stopped.

Gate: `cargo test --workspace`, `bash scripts/test-all.sh`,
`bash scripts/check-culture.sh`, UI checks. Integration tests are opt-in and
must not run on machines without a daemon.

## Open decisions

- Single multi-language image vs one image per language. Per-language is smaller
  and simpler to pin; multi-language is one pull.
- Whether to allow a user-supplied image at all. Recommendation: no, only the
  labelled fnscope images.
- Go/Rust dependency caches: pre-populate per fixture vs require vendoring.
  Recommendation: fixture caches in the image, vendoring for real projects.
- Whether `required=1` should be the default for `--invoke go|rust` once the
  images exist. Recommendation: keep `auto` until the integration matrix is green
  on Windows/WSL, Docker and Podman.

## Acceptance criteria

A run is only called sandboxed when all of these are true:

- the runtime probe succeeded;
- the image label was verified;
- the command contains `--network=none`, read-only mounts, tmpfs, non-root,
  cap-drop, no-new-privileges and the CPU/memory/PID limits;
- the container exited (or was removed) before the response;
- `trace.sandbox.status == "container"`.

Otherwise the response says `process` and names the fallback reason. No silent
upgrade of a process run to a sandbox claim.

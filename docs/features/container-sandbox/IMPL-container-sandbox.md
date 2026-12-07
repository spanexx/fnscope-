# IMPL — container sandbox (0.10.0)

## Runtime

`FNSCOPE_SANDBOX=docker|podman|auto|off` (default `off`). `auto` probes Docker
then Podman. Images:

| Mode | Default image |
| --- | --- |
| Node | `node:22-bookworm-slim` |
| Python | `python:3.13-slim` |
| Go | `golang:1.25-bookworm` |
| Rust | `fnscope/rust-sandbox:0.10` |

Each has an `FNSCOPE_SANDBOX_IMAGE_<MODE>` override. `scripts/sandbox-images.sh`
pulls the official images and builds the Rust image with vendored
`serde_json`/`libc`, so the harness builds offline.

## Code

`crates/fnscope-server/src/runner/sandbox.rs`

- `active()` reads the mode; `image_available()` verifies the image locally.
- `run_bounded()` wraps the host command built by each runner:
  - `docker run --rm --name ... --cidfile ...`
  - `--network=none`
  - `--read-only`
  - `--tmpfs /tmp:rw,noexec,nosuid,nodev,size=256m,mode=1777`
  - `--user <host uid>:<host gid>` so the non-root container can read the project
    and write the private scratch
  - `--cap-drop=ALL`, `--security-opt=no-new-privileges`
  - `--pids-limit=64`, `--memory=512m`, `--memory-swap=512m`, `--cpus=1`
  - project mounted read-only at `/workspace`
  - scratch mounted read-write at `/work`
  - `timeout --kill-after=1s <limit> <program>` inside the container, so container
    startup does not consume the target's deadline
- Host paths are rewritten: project → `/workspace`, scratch → `/work`. The host
  program becomes the image runtime (`node`, `python3`, `go`, `cargo`) or the
  mounted compiled binary.
- A `cidfile` and unique container name drive cleanup. `execute_bounded` keeps
  the outer wall-clock; on timeout it kills the CLI, then `docker rm -f` removes
  the daemon-side container.
- Exit code 124 from the inner `timeout` becomes the standard
  `did not finish within ...` failure.
- `image_available()` is used by the Node preflight so a host without Node 22 can
  use the image; other preflights still check the host toolchain.

`node.rs`, `python.rs`, `go.rs`, `rust.rs`

- All execution goes through `sandbox::run_bounded`.
- Go/Rust generated `go.mod`/`Cargo.toml` use `sandbox::project_path` for the
  `/workspace` mount.
- Rust uses `scratch/rust-target` and a `.cargo/config.toml` pointing at
  `/opt/fnscope/vendor` when sandboxed.

`crates/fnscope-server/Cargo.toml`

- Unix-only `libc` for the host UID/GID.

## Safety

- Network none, read-only project/root, private writable scratch and a
  size-limited `/tmp`.
- Non-root, no capabilities, no new privileges, PID/memory/CPU limits.
- No host environment; only the language cache variables the harness needs.
- Cleanup runs on success, failure and timeout.
- Docker shares the host kernel; this is not VM-grade isolation.
- The Docker daemon is root-equivalent; this protects against repository code,
  not a hostile local user with daemon access.
- The container image is server configuration; the browser cannot choose one.

## Limits

- `FNSCOPE_SANDBOX` is opt-in; the default remains the process runner.
- Go/Rust preflight still checks the host toolchain; the container handles the
  actual build/run.
- Go/Rust dependencies must be available offline in the image; the fixture has
  none. Rust's harness dependencies are vendored; arbitrary project dependencies
  are not.
- Windows container paths were not exercised; live Rust on the Windows host now
  captures stdout, but the sandbox lane uses Linux containers.
- Official images are not label-verified; the image names are configuration.

## Version

Additive to `0.9.0`; released as `0.10.0`.

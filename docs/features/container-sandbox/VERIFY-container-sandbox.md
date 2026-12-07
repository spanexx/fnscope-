# VERIFY — container sandbox (0.10.0)

**Status:** implemented and released as `0.10.0` from `release/0.10.0`; opt-in via
`FNSCOPE_SANDBOX=docker`.

## Evidence

| Check | Command | Result |
| --- | --- | --- |
| Rust unit tests | `cargo test -p fnscope-server runner::sandbox` | 4 passed: path mapping, argv mapping, program mapping, command invariants |
| Python in container | `FNSCOPE_SANDBOX=docker cargo test -p fnscope-server runner::python -- --test-threads=1` | **17 passed**, including network/read-only probes |
| Node in container | `FNSCOPE_SANDBOX=docker cargo test -p fnscope-server runner::node -- --test-threads=1` | **8 passed**, including named constructor keys |
| Go in container | `FNSCOPE_SANDBOX=docker cargo test -p fnscope-server runner::go -- --test-threads=1` | **10 passed**, including a pointer-receiver method |
| Rust in container | `FNSCOPE_SANDBOX=docker cargo test -p fnscope-server runner::rust -- --test-threads=1` | **8 passed**, including 128-bit/usize/char parameters |

## Security probes

`tests/fixtures/python_runner/sandbox.py`:

- `write_tmp()` -> `"wrote"` inside the writable `/tmp` tmpfs.
- `write_project()` -> an `OSError`/`PermissionError`, never `"wrote"`; the project
  mount is read-only.
- `network()` -> an `OSError`, never `"connected"`; `--network=none` is enforced.

## Images

`scripts/sandbox-images.sh` pulls `python:3.13-slim`, `node:22-bookworm-slim`,
`golang:1.25-bookworm` and builds `fnscope/rust-sandbox:0.10` from
`sandbox/rust.Dockerfile`. The Rust image vendors `serde_json` and `libc` for
offline harness builds.

## Limits

- The sandbox is opt-in; default `off` keeps the process runner.
- Docker shares the host kernel; use gVisor/Kata/VM for certified isolation.
- Arbitrary project dependencies must be available offline in the image.
- Windows containers were not tested.
- Official images are not label-verified; image names are server configuration.

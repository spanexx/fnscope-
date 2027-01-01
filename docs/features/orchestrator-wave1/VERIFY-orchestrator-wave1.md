# VERIFY — Wave 1 orchestrator foundation

Pack: `orchestrator-wave1`
Date: 2027-01-02
Baseline: `main` at `cd9751c` (v0.40.0, schema 38) plus Wave 1 changes (schema 39)

## Checks recorded

| Check | Command (WSL Debian repo root) | Result |
| --- | --- | --- |
| Format | `cargo fmt --all -- --check` | pass (formatted with `cargo fmt --all`; check rerun in final gate) |
| Store suite | `CARGO_BUILD_JOBS=1 CARGO_INCREMENTAL=0 RUST_TEST_THREADS=1 CARGO_TARGET_DIR=target cargo test -p fnscope-store --lib -- --test-threads=1` | 138 passed, 0 failed |
| Server suite | `CARGO_BUILD_JOBS=1 CARGO_INCREMENTAL=0 RUST_TEST_THREADS=1 CARGO_TARGET_DIR=target cargo test -p fnscope-server --lib -- --test-threads=1` | 715 passed, 0 failed |
| Culture gate | `bash scripts/check-culture.sh` | `CULTURE_OK` |
| Modularity gate | `bash scripts/check-modularity.sh` | rerun after tightening `lib.rs` debt to 911 |
| Agent crate tests | `cargo test -p fnscope-agent --lib -- --test-threads=1` | pending final gate |

## Focused coverage added/changed

- Store: `clock_tests.rs` receipts/counters/snapshot/age/global counters/forget cleanup;
  `target_session_tests.rs` wait/question `owner_key` derivation for main/watcher/legacy;
  schema version assertions updated from 38 to 39; `durability.rs` checkpoint summary fallback.
- Server recovery: `tests/part26.rs::suspended_turn_stays_parked_after_router_start`,
  `suspended_routes_surface_checkpoint_and_discard_explicitly`,
  `user_stopped_interrupted_turn_is_not_auto_resumed`; `agent/recovery_tests.rs` checkpoint
  shape and no-startup-resume assertions; sidecar retry tests still pass with
  `MAX_SIDECAR_RETRY_ATTEMPTS`.
- Server engine/prompt: `guidance_tests.rs` Shared/Project Conductor/FnscopeTools/Native rules;
  `prompt_assembler.rs` shared rules and advertised-tool conductor rules; engine descriptor
  test asserts built-in/OpenCode `subagents` and image flags; external adapter test asserts
  `image` request field; `code_mode_instructions_stay_small_and_reference_the_scale` passes
  after excluding shared/conductor rules from Code Mode.
- Server clock: `agent/clock_tool.rs` snapshot test; `assistant_context` clock section compiles
  into prompt assembly without breaking context tests.

## Notes / deferred items

- Startup auto-resume is gone; explicit routes and UI cards remain the only recovery path.
- Sidecar health incident reported separately in chat while this pack was in progress is tracked
  outside this Wave 1 verification table by the delegated sidecar investigation.
- Full local verification (`scripts/verify-local.sh`), release rebuild/install and surface
  verification are orchestrator-level gates after review; no surfaces were rebuilt in this
  implementation pass.

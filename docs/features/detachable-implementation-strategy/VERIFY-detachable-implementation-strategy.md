# VERIFY: Detachable Implementation Strategy

**Slug:** detachable-implementation-strategy
**Status:** Verification pending orchestrator gates
**Date:** 2027-01-01
**Contract:** `docs/contract/rust-api.md` §64
**Drift:** D-145

## Implemented checks to run (orchestrator)

- [ ] `cargo fmt --all -- --check` (new/changed Rust files and `crates/fnscope-model/src/lib.rs`
      must stay at 3155 lines; `routing.rs` at 450; all scanned files under 450).
- [ ] `cargo test -p fnscope-model` — strict manifest validation, default manifest,
      bundled asset body/byte equality, dependency resolution (20 builtins / 16 bundled).
- [ ] `cargo test -p fnscope-store` — schema 38 migrations (`part16` updated), manifest
      lifecycle/precedence/error, archive markers + hidden active list + inspect + explicit
      delete, detach fallback, legacy JSON plans, route-aware plan validation.
- [ ] `cargo test -p fnscope-server` — strategy routes `part29`, strategy tools/context,
      plan traceability/guidance updated, watcher flow checks.
- [ ] `node --test ui/scripts/test-lib.mjs` — strategy normalizers/drafts/route selection/
      Plan UI source wiring (plus existing suite).
- [ ] `bash ui/build.sh` and `node ui/scripts/check-ui.mjs` — rebuild `ui/dist` so
      embedded server assets and check-ui pass.
- [ ] `bash scripts/check-modularity.sh` — new files under 450 lines; no debt ceiling raised
      (`crates/fnscope-model/src/lib.rs` 3155, `ui/src/api.ts` 2811, `ui/src/goals/goals.ts`
      450, server `lib.rs` 931, `routing.rs` 450).
- [ ] `bash scripts/check-culture.sh` — GRILL `Status: Locked` + `[agent decision]` WHY/SOURCE,
      new feature pack files present, no absolute paths, LF endings, CR clean (bundled
      Markdown assets checked too).
- [ ] Verify `Cargo.lock` updates with `serde_yaml` + `unsafe-libyaml` after cargo gate.
- [ ] Browser/desktop/CLI surfaces per `docs/workflows/surface-checklist.md` (Plan UI
      manifest/routes/form/detach/archived controls and "Ask assistant to plan" route
      skill selection) and `bash scripts/check-surfaces.sh`.
- [ ] Optional: add a post-impl simulation script per PRD-TRD Simulation Contract and
      reconcile with pre-impl if required by release workflow.

## Evidence added by implementation

- Local anchor/dependent skill assets copied byte-for-byte with `cmp` verification against
  the local skill library (16 skill folders; 28 bundled files; feature-pipeline SKILL.md
  15231 bytes, PRD-TRD-FORMAT 2657, IMPL-FORMAT 2640, surgical-change 13150).
  One deliberate sanitization: `agent-notify/references/delivery-poke-format.md` replaced
  the example absolute user-home path with `~/.agent-notify/...` so the culture
  absolute-path gate passes; all other bytes match local content. Anchor
  `feature-pipeline` (including both FORMAT files) and `surgical-change` bytes are exact.
- New model tests `bundled_skills_preserve_local_bodies_and_dependencies_resolve`,
  `strategy_manifest_defaults_and_strict_validation`, updated builtin strategy tests.
- Store tests `crates/fnscope-store/src/tests/part22.rs`.
- Server test `crates/fnscope-server/src/tests/part29.rs`.
- UI test `strategy manifest normalizers, drafts, route selection and Plan controls` in
  `ui/scripts/test-lib.mjs`.
- Docs: contract §64, goal-concepts addenda, `docs/concepts/detachable-strategy.md`,
  drift D-145, this pack.

## Targeted implementation checks run in the worktree (2027-01-01)

- `cargo check -p fnscope-model --tests`, `cargo check -p fnscope-store --tests`,
  `cargo check -p fnscope-server --tests` -> all exit 0 (warnings only).
- `cargo test -p fnscope-model` -> 40 passed, 0 failed.
- `cargo test -p fnscope-store --lib part22 -- --test-threads=1` -> 5 passed, 0 failed
  (manifest lifecycle, invalid errors, archive + explicit delete, detach archive, legacy
  JSON). Also `part09` 4 passed, `part17` 8 passed, `part19` 4 passed.
- `cargo test -p fnscope-server --lib part29 -- --test-threads=1` -> 1 passed; strategy
  tool test passed; `part11` passed; `plan_traceability` 2 passed; `goal_context` 2
  passed; `part27` 1 passed; CLI guidance budget test passed after trimming guidance to
  fit the 6800-char ceiling.
- `node --test ui/scripts/test-lib.mjs` -> 300 passed, 0 failed (temporary symlink to
  main-tree `node_modules` used for esbuild, removed afterwards).
- `node ui/scripts/check-ui.mjs --source` -> `UI_CHECK_OK (377 source files, source only)`.
- `bash scripts/check-culture.sh` -> `CULTURE_OK`; `bash scripts/check-modularity.sh` ->
  `MODULARITY_OK: scanned 945 files, 57 debt entries (hard cap 450 lines)`.
- `rustfmt --edition 2021 --check` on every changed/new Rust file -> exit 0; model
  `lib.rs` remains 3155 lines and `routing.rs` remains 450 lines.
- A deadlock in `set_goal_state` / `set_goal_state_with_strategy` (calling effective
  strategy resolution while still holding the store mutex) was caught by the new store
  test and fixed by dropping the connection guard before resolution.

## Integration verification (2027-01-01)

- The orchestrator merged the branch into the final stack and ran the full local gate:
  `cargo fmt --all -- --check` and desktop rustfmt clean; full workspace tests green
  (including server `part30` strategy route/archival test and store `part22` manifest tests);
  `bash ui/build.sh`; `UI_CHECK_OK (394 source files)`; `npm --prefix ui test` → 310 pass;
  `MODULARITY_OK: scanned 979 files, 57 debt entries`; `CULTURE_OK`; desktop ACL/Tauri
  Windows-target check; `LOCAL_VERIFY_OK` recorded before push.
- `Cargo.lock` includes `serde_yaml 0.9.34+deprecated` + `unsafe-libyaml 0.2.11`; the
  standalone desktop crate lockfile was refreshed for the same path-dependency graph.
- Browser/WSL CLI/Windows CLI/Tauri surface verification is recorded by the stack's
  `check-surfaces.sh` run after installer refresh.
- `crates/fnscope-model/src/lib.rs` stayed at 3155 lines and `routing.rs` under its cap.

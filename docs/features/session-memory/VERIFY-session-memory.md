# VERIFY — 50K session memory and recall

## Layer 2 — archive and `m<N>` ids

Worktree `feat-session-archive`, base `main` (rebased onto the HUD layer before the PR). No UI
change in this layer; no action verb, `FnGraph` or existing table changed.

### Commands (real output)

- `cargo test --workspace` (WSL, `TMPDIR` on C:) -> exit 0; `cargo test --workspace -- --list`
  reports **546 tests**.
- Scoped worker run: `cargo test -p fnscope-store -p fnscope-server` -> **170 server + 36 store
  passed, 0 failed**.
- `cargo fmt --all -- --check` -> clean.
- `bash scripts/check-culture.sh` -> `CULTURE_OK`.

Environment note: WSL `/tmp` is a 1.9 GB tmpfs. The first full run filled it with the Rust
runner's `fnscope-rust-target` and produced SQLite `database or disk is full` failures. The gate
now sets `TMPDIR` to a C:-drive scratch directory; the isolated Python preflight test passes and
the full suite is green. This is a test-environment fix, not a code change.

### Store evidence

- `STORE_SCHEMA_VERSION=8`; `assistant_sessions` has a UNIQUE `scope_id`, culture/mode/ceiling and
  `focus_seq`; `assistant_messages` has `UNIQUE(session_id, seq)` and the session/seq index.
- Tests cover monotonic `seq` per session, independent scopes, status updates, list order, reset
  (`focus_seq` advances, messages remain), forget cascade, schema-7 migration, and seed-once.
- `forget` deletes messages then the session in the same transaction; a re-scan never drops the
  archive.

### Route/ask evidence

- `POST /api/assistant` persists the user turn as `m1` and a streaming assistant placeholder as
  `m2`, then updates status/content; the response carries `sessionId`, `userSeq`, `assistantSeq`,
  `assistantStatus`.
- `GET /api/assistant/session?scopeId=…` and `GET /api/scopes/{id}/assistant/session` return the
  session and every message with `ref: "mN"`; 400 blank, 404 unknown.
- `POST /api/assistant/session/reset` advances focus and clears culture without deleting history.
- `awaiting_confirmation` is set for the same destructive set the UI uses (blueprint deletes and
  terminal run/send); a `generateCode` action is **not** destructive, matching
  `isDestructiveEnvelope`.
- A failing backend marks the placeholder `interrupted` and the error response still names the
  persisted turns.

### Contract and drift

- Contract §28 (store types, routes, response fields, prompt/recall layout, settings) is additive.
- D-31 closes the stale §10/§11 reference to the vision/action fields.

### Risks stated honestly

- This layer still sends the browser's `history` to the model; layer 3 replaces it with the archive
  hot window. The archive is the source of truth for hydration already.
- A successful model answer whose archive update fails returns 500: a silent archive gap would
  violate the 100% persistence promise.
- Recall and per-session settings helpers are intentionally not stubbed in this layer; layers 3–4
  add them with real behavior.
- The full-suite count is 546 test functions; UI gates are layer 5's responsibility.

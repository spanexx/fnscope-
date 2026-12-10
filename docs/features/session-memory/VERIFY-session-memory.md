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

## Layer 3 — deterministic index, Memory Hints, cache-ordered builder

Worktree `feat-session-prompt-builder`, base `feat/session-archive`. No UI change; no new route
beyond the scoped session settings route already documented in contract §28.

### Commands (real output)

- Scoped: `cargo test -p fnscope-store -p fnscope-server` -> **189 server + 39 store passed, 0
  failed**.
- Full: `cargo test --workspace` -> exit 0; `cargo test --workspace -- --list` reports the count
  recorded in the run log (the gate script prints `RUST_TEST_COUNT`).
- `cargo fmt --all -- --check` -> clean.
- `bash scripts/check-culture.sh` -> `CULTURE_OK`.
- Tests run with `TMPDIR` on C: because WSL `/tmp` is a 1.9 GB tmpfs.

### Builder evidence

- Constant order: `STATIC_TOKEN_CAP=2000` + `CULTURE_TOKEN_CAP=3000` in the system prefix,
  `HOT_WINDOW_TOKEN_CAP=20000`, `RECALL_TOKEN_CAP=15000`; the session ceiling is 16K/50K/100K and
  the builder enforces the total by trimming hints, context, digest, question, recall, then oldest
  hot turns.
- `select_hot_window` starts after `focus_seq`, excludes the current user turn, streaming and
  interrupted placeholders; `actions_json` is never serialized (explicit test).
- `scan_memory_hints` scans only `seq <= hot_window_start`, dedupes and caps at five; one line
  with `mN` and the recall call.
- `update_culture` extracts identifiers, errors and directives into JSON capped at 80 entries and
  8K chars; `turn_map` keeps the newest turns and renders the newest 12.
- `compact_culture` only calls the model in `llm` mode above the culture cap; failure returns the
  deterministic notes.

### Settings and integration evidence

- `AiSettingsUpdate` fields are optional: an older client omitting them preserves the saved values
  (tests).
- A global `PUT /api/ai/settings` no longer mutates any project session.
- A new session inherits the effective AI ceiling/mode; an existing session keeps its own values.
- `POST /api/assistant/session/settings?scopeId=…` and the scoped alias update only that scope and
  reject blank/invalid input.
- `answer_in_scope` builds `(system, history, prompt)` from the archive and passes it to the
  backend; the route test asks twice and proves the second model history comes from the archive,
  not `request.history`.
- `AssistantRequest.terminalDigest` is accepted and placed in the dynamic tail; the UI starts
  sending it in layer 5.

### Risks stated honestly

- Culture is rebuilt from all archived messages on each successful ask, so a very long thread costs
  linear scanning within the 8K cap; it is deterministic and bounded.
- LLM compaction is detached and best-effort; it can be overwritten by a later deterministic
  rebuild. The deterministic index remains authoritative.
- The settings dialog must call the scoped settings route after saving the global AI settings; layer
  5 wires that. Until then the global values only seed new sessions.
- Token counts use `chars/4`, not a provider tokenizer, as documented.

## Layer 4 — `session.recall` and the invisible loop

Worktree `feat-session-recall`, base `feat/session-prompt-builder`. No UI change.

### Commands (real output)

- Scoped: `cargo test -p fnscope-store -p fnscope-server` -> **195 server + 43 store passed, 0
  failed**.
- Full: `cargo test --workspace` -> exit 0; **578** test functions listed.
- `cargo fmt --all -- --check` clean; `CULTURE_OK`.

### Evidence

- Store `recall_assistant_messages` supports ids+radius (radius clamped 0..10), inclusive
  `mN` ranges, and case-insensitive query+limit (1..50, oldest-first); `includeActions` decides
  whether `actions_json` survives; the payload is capped at ~15K tokens; invalid refs are skipped.
- `parse_session_recalls` reads only `session.recall` envelopes from the action fence. Malformed
  envelopes are ignored, and the UI allowlist/catalog still has no `session` verb.
- The loop re-invokes the model at most twice, accumulating distinct recalled turns in the recall
  slot while system and tail stay byte-identical. A third request is dropped; only the final
  answer's UI actions are returned. A recall/store failure marks the turn `interrupted` with ids.
- Tests cover ids+radius, range, query, includeActions, missing ids, parser mixed/malformed,
  one/two/third round, no UI action leak, and interruption.

### Risks stated honestly

- Without a store (stateless compatibility path) recall envelopes are dropped; there is no archive
  to query.
- Text recall is ASCII-case-insensitive SQLite `LIKE`; Unicode folding is not applied.
- `inHotWindow` is tagged by the builder from the computed hot seqs, not by the store.

## Layer 5 — hydration, `@m<N>`, settings, Clear Working Focus

Worktree `feat-session-ui`, base `feat/session-recall`. UI only.

### Commands (real output)

- `npm --prefix ui test` -> **113 passed, 0 failed**.
- `node ui/scripts/check-ui.mjs --source` -> `UI_CHECK_OK (136 source files, source only)`.
- `bash ui/build.sh` -> `Done`; `dist/app.js` **1,160,617** bytes, `dist/app.css` **56,874**
  bytes; full `check-ui` -> `UI_CHECK_OK (136 source files)`.
- `bash scripts/check-culture.sh` -> `CULTURE_OK`.
- Rust is unchanged from layer 4 (578 tests, exit 0 on the identical backend tree).

### Browser evidence

A real Windows browser against the final `dist` on the store-backed `default` scope:

- Seeded two turns through the real assistant route (mock model): `m1` user, `m2` assistant with a
  completed `upsertSchema`, `m3` user, `m4` assistant `awaiting_confirmation` with a destructive
  delete.
- Full reload + opener: the drawer hydrated all four turns and both chips — `Saved schema User`
  (done) and the delete chip with **Allow/Cancel** restored. Screenshot:
  `.reports/session-memory/hydration.jpeg`.
- `#m1` badge appended `@m1 ` to the shared composer.
- HUD toggle + expand + `↗` opened the drawer and highlighted `[data-seq="4"]` (ring) without
  touching terminal focus.
- AI setup: 16K + LLM saved to `ai.json` (`tokenCeiling=16000`, `compactionMode=llm`) and the
  scoped session route returned the same values. Screenshot:
  `.reports/session-memory/settings.jpeg`.
- Clear Working Focus: the view emptied, the session route still returned **4 messages** and
  `focusSeq=4`. The archive was not deleted.
- **Zero console errors** for the full run.

### Cross-layer correction

The HUD layer skipped the synthetic `default` id in the schema/draft polls. On a single-project
server `default` is a real store-backed scope with every scoped route (verified `200` for schemas,
links, drafts and the session), so the final layer gates on `scope.compatibility` only. This keeps
the legacy 404s out while restoring hydration and polling for the single-project server.

### Risks stated honestly

- The smoke used a local mock model; no live provider call or TTS/voice path was re-tested here.
- Scoped session-settings failure after the global save is logged, not shown; `ai.json` remains
  saved.
- The hydrated chip heuristic cannot know which non-destructive chips actually completed; it marks
  them done in `complete` turns and assumes the first destructive one stopped the turn.
- `@m<N>` is text insertion; the model still decides whether to call `session.recall`.

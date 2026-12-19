# VERIFY — token quick wins

Pack: `token-quick-wins`
Branch: `feature/token-quick-wins` (stacked on `feature/watcher-orchestration`)
Date: 2026-12-19

## Gates

| Gate | Result |
| --- | --- |
| `cargo fmt --all -- --check` | `FMT_EXIT:0` |
| `cargo test --workspace` | `TESTS_EXIT:0` — 856 tests: server 344, parser 185, store 93, agent 67, CLI 67, core 50 + scan 7, enrich 12, model 31 |
| `npm --prefix ui test` | 186 passed |
| `npm --prefix ui run check` | `UI_CHECK_OK (179 source files)` |
| `bash ui/build.sh` | dist rebuilt (`app.js` 1,498,880 bytes) |
| `node docs/features/token-quick-wins/simulate.mjs` | `SIM_OK` |
| `node docs/features/assistant-reply-meta/simulate.mjs` | `SIM_OK` (updated tooltip expectation) |
| `bash scripts/check-culture.sh` | `CULTURE_OK` |

One intermediate full run was killed when the WSL `/tmp` tmpfs filled (SQLite
`database or disk is full`); 1.4 GB of leftover scratch was removed and the clean
rerun above passed. No code changed because of it.

## Payload sizes (serialized JSON, bytes unless noted)

- `goal.get` on a 135,856-char goal payload: full document 135,856 chars (the old
  generic spill returned 12,000 head + 4,000 tail; the recorded m6 session saw
  17,177 chars inline for a 135,813-char goal) -> **3,067 chars** compact
  (metadata + outline + 2,000-char preview + INCOMPLETE warning + paging recipe).
- `blueprint.upsertSchema`: 331 -> **109**
- `blueprint.upsertDraft`: 450 -> **98**
- `blueprint.wireEdge`: 315 -> **162**
- `plan.upsert`: 650 -> **92**

`tools/list` count did not increase: normalization never adds aliases to the
registry, asserted by `mcp.rs` (spec count unchanged) and `mcp_bridge.rs`
(catalog count unchanged before/after dispatch).

## Behavior evidence

- `oversized_goal_get_spills_with_an_outline_warning_and_paging_recipe`: outline
  entry for `# Background`, `truncated: true`, `INCOMPLETE:` prefix, paging text
  contains the spill path, spill file exists and holds the full document.
- `small_goal_get_returns_the_unchanged_payload_without_a_spill`: normal goal
  inline, no `truncated`/`spillPath`.
- `project_spill_removal_deletes_archived_agent_scope_folders` and the process
  registry test (`written_scopes_are_removed_once_by_the_created_registry`).
- `mutation_echoes_stay_compact`, `a_relation_target_given_as_a_name_fails_with_the_real_id`,
  `an_edge_target_given_as_a_name_suggests_the_real_id`.
- `discovery_resolves_tool_name_aliases_without_duplicating_schemas` (live
  `DiscoverHandler`), plus resolver tests in `tool_names.rs`, `discovery.rs`,
  `mcp.rs` and the `mcp_bridge.rs` dispatch test.
- UI headline: `72.3k in · 285k cached · 8.8k out` for the investigated session,
  `1.2k in · 400 out` without cache, `469 in · 23.8k cached · 646 out` with
  reasoning, `24.9k tokens` for total-only usage; tooltip keeps exact integers.

## Surface delivery

Desktop workflow run `50493449431` succeeded (CI run `50493408007` also succeeded).
WSL CLI reinstalled from this tree (`~/.local/bin`; a stale duplicate at
`~/.cargo/bin/fnscope` was removed), Windows CLI installed from `cli-windows-x64`,
NSIS bundle installed over the per-user desktop install and reopened. The WSL
browser server on 4310 and the Tauri app (health port 58322) both report
`ui_hash: 9541104d97643074`, and `bash scripts/check-surfaces.sh` prints
`SURFACES_OK` for browser, WSL CLI, Windows CLI and Tauri desktop.

## Live browser run (installed stack top)

A 30,809-char goal ("Room service overhaul", 10 markdown sections) was created in the
browser workspace on the WSL server (4310) and one read-only assistant turn asked the
model to page through a truncated goal before summarizing it.

- Archive usage for the turn (m6): 43,873 uncached input + 204,416 cached + 1,236 output +
  8,502 reasoning = 258,027 total in 2m 22s (model `fnscope/deepseek-v4.1-flash`).
- Hover headline: `fnscope/deepseek-v4.1-flash · 2m 22s · 43.9k in · 204k cached · 9.7k out`.
- `goal.get` returned a 4,803-char compact observation for a 62,488-char payload (7.7%):
  `truncated: true`, 22 outline entries, the INCOMPLETE warning and the spill paging recipe.
  The model then read the spill file in two pages (5,465 + 5,402 chars), so it covered the
  whole goal - the investigated failure (planning from ~12% of the document) did not recur.
- The turn made 12 tool calls (1 `goal.get`, 11 `workspace.read_file`, 9 of them small
  chunked re-reads of `.agents/goals/GOAL.md` - model behavior, not server) and produced
  47,082 observation chars. Most prompt cost is still prefix re-send per step; 79% of the
  turn's tokens were cache reads.
- The UI's Export session control produced the JSON transcript (1,361,672 bytes), which was
  retrieved and analyzed. Minor follow-up candidate: the outline shows each heading twice
  because the payload contains both the goal and its revision snapshot.

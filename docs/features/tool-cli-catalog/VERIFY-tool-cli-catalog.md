# VERIFY - tool CLI catalog, batched describe and two-tier guidance

Pack: `tool-cli-catalog`
Branch: `feature/tool-mode-switch` (PR #69)
Date: 2026-12-20
Contract: no HTTP change (`docs/contract/rust-api.md` untouched)

## Gates

| Gate | Result |
| --- | --- |
| `cargo fmt --all -- --check` | `FMT_OK` |
| `cargo test --workspace` | Green with `--test-threads=1` (15 bins). Two parallel runs hit the known-flaky live Node runner tests (2-4 failures); the same 9 tests pass isolated, so the failures are load-related, not regressions |
| `npm --prefix ui test` | 189 passed |
| `npm --prefix ui run check` | `UI_CHECK_OK (180 source files)` |
| `bash ui/build.sh` | `app.js` 1,501,872 bytes |
| `bash scripts/check-culture.sh` | `CULTURE_OK` |
| `bash scripts/check-surfaces.sh` | `SURFACES_OK` at UI stamp `82a3e4fe4b03880c` (browser, WSL CLI, Windows CLI, Tauri desktop) |

Surfaces came from Desktop workflow run `50687117692` and were reinstalled: WSL CLI via
`cargo install`, Windows CLI via `cli-windows-x64`, Tauri desktop via the NSIS installer.

## Live browser A/B (SubQ Savant 1.4 Free, same fixture/goal/prompt/model)

| Metric | Previous MCP | Previous CLI | New MCP | New CLI |
| --- | --- | --- | --- | --- |
| Completed | yes | yes | yes | yes |
| Steps | 7 | 19 | 7 | 14 |
| Tool calls | 12 | 25 | 10 | 21 |
| Uncached input | 23,943 | 32,090 | 24,064 | 21,335 |
| Cache read | 139,648 | 416,256 | 138,880 | 246,656 |
| Output | 1,345 | 3,103 | 1,366 | 2,582 |
| Reasoning | 1,095 | 6,052 | 1,284 | 973 |
| Total | 166,031 | 457,501 | 165,594 | 271,546 |
| Wall time | 43 s | 145 s | 62 s | 127 s |
| System prompt | 7,102 | 8,301 | 7,308 | 6,694 |
| Tool schemas sent | 20,310 | 0 | 20,310 | 0 |

CLI total tokens fell 41%, `--help` probes from ~10 to 0, `tools.discover` calls from 2 to 0,
and the four mutation specs were fetched in one batched `tool describe`. The CLI/MCP ratio
narrowed from 2.75x to 1.64x. Both arms produced the full User/Wallet blueprint, draft, edge
and plan without touching source files.

Diagnostics: `fnscope-cli` was loaded at step 1 in the CLI arm; `fnscope-mcp` was **not**
loaded in the MCP arm (the selective pointer was not followed, so its effect is unmeasured).
No reasoning spike over 1,000 tokens in either new arm.

## Size targets

| Item | Result |
| --- | --- |
| `fnscope tool list` default, full 59-tool catalog | 2,986 chars (target <= 3,000, asserted) |
| `fnscope tool list` in CLI mode | 2,417 chars, 14 UI-only tools hidden |
| `fnscope tool list --json` | 20,310 chars, unchanged |
| Batched `tool describe` (4 wallet mutations) | 2,305 chars vs 4,744 chars of raw schemas |
| CLI system prompt | 6,694 chars (target <= 6,800, asserted) |
| `fnscope-cli` cookbook | 3,009 chars (budget 4,500, asserted) |
| `fnscope-mcp` cookbook | 1,662 chars (budget 3,200, asserted) |

## Checks

- CLI compact list: namespace grouping, `[mut]` markers, `--group`, `--search`, UI hiding with a
  footer count, `--json` byte-identical to the served catalog, hint line.
- Batched describe: dot/underscore/`fnscope_`/suffix normalization through the shared resolver,
  `--json`, partial success (exit 0), zero-resolved exit 1, fuzzy suggestions, no full-catalog
  dump, `anyOf` option line, compact fields, curated examples executed against the real
  `blueprint.upsertSchema` / `upsertDraft` / `wireEdge` / `plan.upsert` / `goal.proposeEdit`
  handlers.
- `tool call` prints one compact JSON line and keeps the server's error hint
  (`target Token must be a schema id (sch_...). Did you mean sch_...?`).
- Built-in skills: served by `skill.get` and `fnscope skill get`, `builtin: true`, mode-filtered
  (`cli` -> fnscope-cli, `mcp` -> fnscope-mcp, `both` -> both), update/delete rejected,
  `fnscope-` prefix reserved for custom skills, budgets asserted, zero MCP terms in the CLI
  cookbook and CLI guidance.
- Guidance: CLI prompt <= 6,800 chars with the exact selective-load sentence, MCP pointer to
  `fnscope-mcp`, Both references both without inlining, no verbatim cookbook duplication.

## Notes

- The A/B sidecar config/trace files lived in `/tmp` and were lost to a machine restart; the
  archived evidence was rebuilt from the persistent OpenCode session DB and fnscope
  `assistant_messages.usage_json`, which agree exactly. The full single-file analysis is
  `ANALYSIS-tool-cli-catalog.md` in the Downloads archive.
- Paging artifact observed: one `goal show` page lost the first character of the goal id
  (`oal_...`), costing one recovery step. Fixed in `56d96da`: `--offset` is 1-based (`0` is
  clamped to 1) and outline offsets follow it, so `--offset 1` keeps the full `goal_...` header.

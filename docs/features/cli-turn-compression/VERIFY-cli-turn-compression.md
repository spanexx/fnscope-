# VERIFY - CLI turn compression

Pack: `cli-turn-compression`
Branch: `feature/tool-mode-switch` (PR #69)
Date: 2026-12-21
Contract: no HTTP change (`docs/contract/rust-api.md` untouched)

## Gates

| Gate | Result |
| --- | --- |
| `cargo fmt --all -- --check` | `FMT_OK` |
| `cargo test --workspace -- --test-threads=1` | All green: CLI 102, server 364, store 93, model 34, parser 185, agent 67, core 50 + scan 7, enrich 12 |
| `npm --prefix ui test` | Not re-run: no `ui/` change in this pack (last result 189 passed) |
| `npm --prefix ui run check` / `bash ui/build.sh` | Not re-run: no `ui/` change (last result `UI_CHECK_OK (180 source files)`) |
| `bash scripts/check-culture.sh` | `CULTURE_OK` |
| `bash scripts/check-surfaces.sh` | `SURFACES_OK` at UI stamp `82a3e4fe4b03880c` (browser, WSL CLI, Windows CLI, Tauri desktop) |

Surfaces came from Desktop workflow run `50718586709` and were reinstalled: WSL CLI via
`cargo install`, Windows CLI via `cli-windows-x64`, Tauri desktop via the NSIS installer.

## Browser CLI arm (SubQ Savant 1.4 Free, same fixture/goal/prompt, build + full access)

| Metric | Previous CLI arm | New CLI arm |
| --- | --- | --- |
| Completed | yes | yes |
| Steps | 14 | **11** |
| Tool calls | 21 | 14 |
| Uncached input | 21,335 | 35,511 |
| Cache read | 246,656 | 166,400 |
| Output | 2,582 | 1,785 |
| Reasoning | 973 | 1,208 |
| Total tokens | 271,546 | **204,904 (-25%)** |
| Wall time | 127 s | 75 s |
| Tool-output chars | 14,202 | 13,182 |
| System prompt | 6,694 | 6,791 |
| Tool schemas sent | 0 | 0 |
| Step-1 uncached input | 12,684 | 12,754 |

The 5-7 step target was **not** reached: 14 -> 11. Total tokens fell 25%, wall time 41%,
output tokens 31%; uncached input rose (35,511 vs 21,335) because this run reused less
prompt cache, so the cheaper total comes from fewer steps, not from a lower per-step input.

## CLI diagnostics

| Question | Result |
| --- | --- |
| `fnscope-cli` loaded? | No. The fast path in guidance was enough, so the demotion worked |
| `--help` call count | 0 |
| `tool describe` calls | 2: one batched (5 tools), one for `tools.discover` |
| `tool batch` calls | 0 - the model did not adopt the batch |
| `tools.discover` calls | 2 (one `describe`, one `call`) |
| Empty-payload probes | 0 |
| Reasoning spikes > 1,000 | 0 |

Why the target was missed: the model used `fnscope snapshot` and one batched `describe`, but
then executed the four mutations one call at a time instead of one `tool batch`, and spent
two extra turns on a redundant `tools.discover`. The batch lever is implemented and works
(below), but this model did not choose it from the guidance.

## Batch live check (installed CLI against a live server)

```text
[1/4] blueprint.upsertSchema ok saved schema BatchProbe (as user)
[2/4] blueprint.upsertDraft ok saved draft batchProbe (as draft)
[3/4] blueprint.wireEdge ok linked batchProbe to schema sch_18f3262e639d01b50024
[4/4] plan.list ok 1 plan(s)
batch_exit=0
--- a bad ref stops the batch
[1/2] goal.list ok 1 goal(s) (as x)
Error: unknown reference `$x.nope`; `x` returned: goals, state
bad_exit=1
```

## Char sizes

| Artifact | Size |
| --- | --- |
| `fnscope tool list` default (59 tools) | 2,986 (target <= 3,000) |
| `fnscope tool list` in CLI mode | 2,417, 14 UI-only tools hidden |
| `fnscope tool list --json` | 20,310, unchanged |
| Batched `tool describe` (4 wallet mutations) | 2,305 vs 4,744 raw schema chars |
| MCP system prompt | 7,308 |
| CLI system prompt | 6,791 (target <= 6,800) |
| `fnscope-cli` cookbook | 3,859 (budget 4,500) |
| `fnscope-mcp` cookbook | 1,662 (budget 3,200) |

## Notes

- `fnscope skill list` filters the cookbooks live: `FNSCOPE_TOOL_MODE=cli` shows
  `fnscope-cli`, `mcp` shows `fnscope-mcp`, `both` shows both, all with `[read-only]`;
  `fnscope skill get fnscope-cli` serves the cookbook.
- The installed OpenCode model list offers SubQ Savant 1.4 Free as
  `opencode/subq-savant-1.4-free`; both arms used it.
- One run per arm; the numbers are single samples and not a benchmark.

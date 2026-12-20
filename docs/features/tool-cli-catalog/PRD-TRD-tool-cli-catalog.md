# PRD-TRD - tool CLI catalog, batched describe and two-tier guidance

Pack: `tool-cli-catalog`
Route: feature-pipeline
GRILL: `docs/features/tool-cli-catalog/GRILL-tool-cli-catalog.txt`
Contract: no HTTP change; `docs/contract/rust-api.md` is untouched.

## Outcome

The CLI tool interface becomes cheap to discover and cheap to describe: a compact grouped
`fnscope tool list`, one batched `fnscope tool describe`, a single canonical 3-step workflow,
and two read-only built-in cookbooks (`fnscope-cli`, `fnscope-mcp`) that carry the detailed
recipes instead of the always-on system prompt.

## 1. Compact `fnscope tool list`

- Default text output groups by namespace, one line per tool:
  `  <name>[ [mut]] - <terse summary>`, no JSON schemas or boilerplate.
- Full 59-tool catalog is at or below 3,000 chars (asserted against the real catalog).
- Ends with `Use: fnscope tool describe <name...> | fnscope tool call <name> --json '<json>|@file|-'`.
- `--group <namespace>` keeps one namespace; `--search <term>` matches name or description
  case-insensitively.
- `--json` keeps the full machine-readable catalog including input schemas.
- In `FNSCOPE_TOOL_MODE=cli`, `ui.*`/`app.*` are omitted from the text list and counted in one
  footer line; `--json` is unchanged.

## 2. `fnscope tool describe <name...>`

- Variadic: one or many names in one call.
- Accepts canonical dotted names, underscore forms, `fnscope_`-prefixed names and unambiguous
  short suffixes through the shared `resolve_tool_name`.
- Compact text per tool: header with group and status (`read-only`, `mutating · blocked in plan
  mode`, `unavailable in CLI`), a short description, required and optional fields with compact
  types/enums/formats/defaults, one minimal example, one call line.
- `--json` returns `{tools:[{name,group,mutating,cliAvailable,description,inputSchema}], unknown:[...]}`.
- Partial success prints every resolved tool plus one warning per unknown name with up to three
  suggestions; the exit code is non-zero only when zero names resolve.
- Examples come from `catalog::example_for` for the core chain and are executed against the real
  handlers in tests.

## 3. One canonical CLI path

1. `fnscope tool list` only when names are unknown.
2. `fnscope tool describe <name1> <name2> ...` batched.
3. `fnscope tool call <name> --json '<json>'` (or `@file`, `--file <path>`, `--json -`).

Native subcommands stay as read/paging shortcuts (`goal show --offset/--limit`,
`skill get <slug>`). Guidance forbids `--help` probing of schema/draft/plan payloads and empty
`{}` probes.

## 4. Two-tier guidance and built-in skills

- `fnscope-cli` (≤ 4,500 chars) and `fnscope-mcp` (≤ 3,200 chars) are code-owned read-only
  `SkillRecord`s served by `skill.get` and `fnscope skill get`, listed with `builtin: true`,
  filtered by tool mode, and protected from update/delete.
- CLI guidance keeps only transport facts, scoping, the 3-step loop, shortcuts, anti-probe rules
  and the selective load sentence; total CLI system prompt ≤ 6,800 chars and zero MCP terms.
- MCP guidance adds only the selective `skill.get` pointer for `fnscope-mcp`; Both mode prefers
  MCP and references both cookbooks without inlining either.
- Shared semantic rules stay unchanged in every mode.

## Tests

- CLI: compact list budget/format/filters/UI hiding, batched describe resolution, aliases,
  partial success, suggestions, JSON mode, example generation, compact call output.
- Server: cookbook surfacing per mode, handler-valid examples, guidance budgets and zero MCP
  terms.
- Model/store: cookbook budgets, built-in resolution, read-only protection, slug reservation.
- UI: skills panel shows a Built-in badge and keeps delete hidden (existing `builtin` guard).

# PRD-TRD — token quick wins

Pack: `token-quick-wins`
Route: feature-pipeline
GRILL: `docs/features/token-quick-wins/GRILL-token-quick-wins.txt`
Contract: `docs/contract/rust-api.md` §54

## Outcome

Four bounded fixes from the 365,821-token investigation: honest bounded goal.get
payloads and spill hygiene, compact mutation echoes with actionable id errors, one
tool-name resolver with safe aliases, and a split token headline.

## 1. Goal payloads and spill

- `crates/fnscope-agent/src/spill.rs`: `HEAD_PREVIEW_CHARS = 4_000`,
  `TAIL_PREVIEW_CHARS = 1_000`; a process-created scope registry
  (`record_scope`, `remove_created_dirs`) and `remove_scope_dir` reuse.
- `crates/fnscope-agent/src/tool.rs`: the metadata keeps `truncated`, `fullChars`,
  `totalLines`, `spillPath` and the hint; previews use the new constants.
- `goal.get` (`crates/fnscope-server/src/agent/tools/goal.rs`): serialize the current
  payload; when it exceeds `fnscope_agent::tool::MAX_OBSERVATION_CHARS`, spill it and
  return the documented compact payload with `outline`, `preview`, `incomplete`
  warning and `paging` recipe. A small goal returns the current payload unchanged.
- `plan.upsert` returns `{planId, title, patchCount}` instead of the full plan.
- Cleanup: `WorkspaceServer::shutdown` calls `spill::remove_created_dirs`; the project
  delete route removes the spill dirs of that project's execution scopes; startup keeps
  `cleanup_stale`.

## 2. Compact mutation echoes and id hints

- `blueprint.upsertSchema` -> `{status, schemaId, name, fieldCount, relationCount}`;
  `blueprint.upsertDraft` -> `{status, fnId, name, stepCount, edgeCount}`;
  `blueprint.wireEdge` -> `{fnId, name, edgeId, targetKind, targetId, kind}`.
- A relation or edge target that is not a schema id but matches a schema name fails
  with `... must be a schema id (sch_...). Did you mean sch_x?` instead of a store error.

## 3. Tool-name resolver

`crates/fnscope-agent/src/tool_names.rs`:

```rust
/// Resolves a canonical, MCP-prefixed or underscore tool name against known names.
pub fn resolve_tool_name(raw: &str, known: &[String]) -> Option<String>;
```

Rules: exact match; strip `fnscope_`; if no dot, replace the first `_` with `.`; then an
unambiguous case-insensitive suffix match (`upsertDraft` -> `blueprint.upsertDraft`);
ambiguous suffixes return `None`. Used by `tools.discover`, the MCP dispatch in
`crates/fnscope-server/src/agent/mcp.rs`, and OpenCode's canonical label helper.
`tools/list` keeps only canonical names.

## 4. Token headline

`ui/src/assistant/replyMeta.ts`: `replyMetaItems` shows
`{in} in · {cached} cached · {out} out` when cached > 0 (out = output + reasoning), and
`{in} in · {out} out` otherwise; `replyMetaTitle` keeps exact integers for input,
cached, output, reasoning and total processed.

## Simulation contract

`simulate.mjs` over the bundled replyMeta helpers shows cached > 0, cached = 0 and
reasoning > 0 headlines plus the tooltip breakdown.

## Non-goals

See GRILL.

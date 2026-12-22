# Scout 3 audit - call sites, implementation plan, context/compaction evidence

Date: 2026-12-22 · Read-only · Worktree `feature-builtin-assistant-parity`. DB evidence (read-only): `/home/spanexx/.local/share/fnscope/fnscope.db`, session `as_000000000000000018f330fd74599da10000`, scope `s2` (hotel-5, sealed `step_limit` at 24 steps).

## WP-1  Inline persistence confirmation (harness-agnostic)

- **One seam.** `ToolObservation::from_result_in_scope` (`crates/fnscope-agent/src/tool.rs:153-212`) is the only place an executed call becomes an observation; both harnesses use it: built-in `ToolDispatcher::dispatch` (`tool.rs:606-635`) and MCP `call_tool` (`crates/fnscope-server/src/agent/mcp_bridge.rs:127-153`). Model-facing text is `ToolObservation::transcript()` (`tool.rs:233-263`), pushed into the built-in transcript at `crates/fnscope-agent/src/controller/mod.rs:680-683`; the MCP arm serializes `observation_json` (`mcp_bridge.rs:96-124`) inside `tool_call_result` (`mcp_bridge.rs:156-165`), consumed by the OpenCode arm at `crates/fnscope-server/src/agent/opencode.rs:2408-2449`.
- **Where.** At the end of `from_result_in_scope`, when `result.ok && !result.simulated && persists(&call.name, &call.args)`, push one `ToolContent::Text("Persisted (<detail>). Do not call get*/list*/read_file to re-verify unless recovering from an error.")`. Leave `summary` alone (it is the UI scope row, `controller/mod.rs:540-552`); `content` is already the model channel (`docs/contract/rust-api.md:2147-2150,2321-2324`), so no struct/API change. `<detail>` = summary + first id in data (`schemaId|fnId|edgeId|path|planId|goalId`), clipped ~160 chars. Nuance: `blueprint.wireEdge` returns `ok` with "the edge already exists" (`agent/tools/blueprint.rs:356-377`) - render `Persisted (no change: ...)` for it.
- **One classifier.** Canonical list today: `opencode.rs:1638-1661` (`tool_is_mutating`), wrapped by `agent/catalog.rs:49-55`; partial copies at `controller/labels.rs:187-201` and `fnscope-agent/src/diagnostics.rs:38-43`. Move the name list into `fnscope-agent` (new `mutation.rs` or `tools.rs`); keep OpenCode host-spelling normalization in `opencode.rs` and delegate. `persists` = the brief's seven (`blueprint.upsertSchema|upsertDraft|wireEdge`, `workspace.write_file|patch_file`, `plan.upsert`, `goal.proposeEdit`) + `workspace.generateCode` only when `data.dryRun != true`; add `blueprint.delete*`/`plan.delete` if wanted.

## WP-2  Discovery idempotency + crisp validation errors

- **Paths.** Non-executable `controller/mod.rs:455-478` -> `controller/discovery.rs:56-102`; executable `DiscoverHandler` `fnscope-agent/src/tool.rs:697-755`, driven by `controller/mod.rs:479-495,520,533-565` (registered at `agent/run/mod.rs:502-505`).
- **Bug.** Both resend full schemas for already-advertised tools: `discovery.rs:92-99` dedupes `advertised` but still pushes to `found`; `tool.rs:741-748` has no advertised state. Run 5: #09 loaded 5 tools when 3 were loaded, #11/#12 repeated `listDrafts`, #13 was blocked only when the third identical call hit `guard.rs:32-41` (threshold 3, `contract.rs:182`).
- **Plan.** In `controller/mod.rs`, after dispatch and before the `Observation` emit (line 540), when `call.name == "tools.discover" && observation.ok`, partition `data.tools` against `advertised`; rewrite summary to `loaded N new tool schema(s)` + `; already loaded: a, b` (or `already loaded: a, b - call them directly` when none is new). `discover_schemas` returns the same partition for the early path; `missing` unchanged; no second catalog. Batching hint: extend `DiscoverHandler::spec` (`tool.rs:710-714`) with "Batch every name you need in one call; already-loaded names are skipped."
- **Validation.** `blueprint.upsertDraft: missing required field \`draft\`` is `tools.rs:268-275` via `ToolDispatcher::validate_call` (`tool.rs:537-561`): one line but shape-blind - append `; expected {"draft": {"name": ..., "kind": ...}}` (per-tool `shape_hint`, or put `catalog::example_for` text in the advertised description). `invalid schema: duplicate field \`sourceField\`` (`agent/tools/blueprint.rs:42-45`): `SchemaRelation.source_field` is `rename="sourceField", alias="field"` (`fnscope-model/src/lib.rs:752-758`), while the advertised `BlueprintRelationInput` declares `sourceField` and `field` as independent properties (`fnscope-agent/src/tool.rs:791-805`), so sending both makes serde reject. Pre-scan raw relations in `UpsertSchemaTool`: both present and equal -> drop `field`; different -> fail `relations[i]: \`field\` and \`sourceField\` are the same attribute; pass only \`sourceField\``. Mark `field` deprecated in the typed schema description.

## WP-3  Comment-stub `generateCode`

`GenerateTool::execute` (`agent/tools/workspace.rs:106-212`); language comes only from `GenerateInput.blueprint` (`fnscope-core/src/codegen.rs:786-792`), `stack_for` (`codegen.rs:52-60`), unknown -> `Stack::Other` (`codegen.rs:737-753`), comments only, ignores `step.code`; extension `.txt` (`codegen.rs:62-76,825-831`). DB proof: `blueprints` has **no row for hotel-5 (none of the 11 projects)**, so `Store::blueprint` (`fnscope-store/src/lib.rs:2059-2080`) returns None -> language "text". The run's drafts also had title/detail steps but no `step.code`, so even a TypeScript stack would have emitted empty shells (`codegen.rs:612-614,619-625`); `step.language` is stored but never read by codegen.

**Verdict.** Root cause is the missing project language, not draft wiring. Small/self-contained: `GenerateTool` refuses when `plan.language` maps to `Stack::Other` and drafts exist: `no project language set; set it in project settings (nothing was written)`. Inferring from step language needs a `language` override on `GenerateInput` (medium). Never write `.txt` stubs.

## WP-4  Context / compaction audit (~200k)

| Knob | Value | file:line |
|---|---|---|
| Session ceiling | 200,000 tokens default; {16k,50k,200k} | `ai_settings.rs:22,26,367-378`; `fnscope-store/src/lib.rs:785-786,3156-3163,3505-3528` |
| Ceiling read/passed | `ai.settings.token_ceiling` -> ask archive | `lib.rs:2999-3014,3189-3199` |
| Memory layers | system 2k / culture 3k / hot 20k / recall 15k tokens | `assistant_memory.rs:15-29,55-65`; trim order `:222-310` |
| ReAct transcript clip | 240,000 chars, tail kept | `agent/model.rs:12,278-280,339-354` |
| Workspace context clip | 40,000 chars, head kept | `agent/model.rs:14,278,356-370` |
| Step/loop caps | 24 steps, repeat 3, alternate 4 | `contract.rs:178-189` |
| Empty-reply retries | 3 | `controller/mod.rs:721-724` |

**Evidence.** Session row: `token_ceiling=200000`, `compaction_mode=deterministic`, `culture_notes=''` (0 chars). Only 2 `assistant_messages`: 1,898-char question + 132-char answer (2,030 chars) - the ReAct transcript is never archived there. Scope `s2`: 235 events, 104,544 payload chars; observation summaries 1,483 + outputs 38,892 + interim 3,991 = **~44,366 chars ~ 11,100 tokens**; largest observation 5,300 chars, below the 24,000-char spill threshold (`spill.rs:16`). `agent_traces` has **0 rows** (tracing landed in W7-B, commit `9878431`, Dec 22; the run is Dec 21), so no prompt-token trace exists.

**Answer.** No clipping and no compaction fired; nothing dropped - but nothing remembered either. `token_ceiling` governs only `assistant_memory` layers, which saw two messages; the ReAct loop has no token-based compaction, only the 240k-char tail clip. **Keep** the 200k ceiling; **tune** one thing: make the tail clip observable (emit a `ThoughtSummary`/trace with dropped chars when `clip_keep_tail` cuts - it is silent today). 240k chars ~ 60k tokens = 30% of the ceiling while this run used ~5.5%, so raising the cap changes nothing for this data. **Redesign or document** the memory gap: the agent path returns at `lib.rs:3528` before the culture update at `lib.rs:3593-3670`, so `culture_notes` stays empty for every agent session in the DB.

## Dependency conflicts (Scout 2 owns controller/mod.rs, agent/tools/*, store)

- `controller/mod.rs` is Scout 2's serial lock: WP-1 needs no edit there (seam is `tool.rs`); WP-2's discovery filter does - sequence after Scout 2 or hand it the patch.
- `agent/tools/blueprint.rs` (WP-2) and `agent/tools/workspace.rs` (WP-3) are Scout 2-owned; stack after it per the board. `store` is read-only for WP-4.
- Not in Scout 2's brief, so S3 can own: `fnscope-agent/src/tool.rs`, `controller/discovery.rs`, `fnscope-core/src/codegen.rs`, `agent/model.rs`, `opencode.rs`, `catalog.rs`.

## Test plan names

`persisted_hint_is_attached_once_to_a_successful_mutation`, `persisted_hint_is_absent_for_read_only_failed_and_simulated_calls`, `persisted_hint_is_absent_for_a_generate_code_dry_run`, `persists_covers_the_brief_mutating_set`, `a_schema_upsert_transcript_ends_with_the_persisted_line`, `mcp_tool_call_json_carries_the_persisted_text`, `discover_reports_already_loaded_names_without_resending_schemas`, `discover_partitions_new_and_already_loaded_in_one_call`, `a_relation_with_both_field_and_source_field_fails_with_one_crisp_line`, `an_upsert_draft_without_draft_names_the_expected_shape`, `a_project_without_a_language_writes_no_comment_stubs`, `step_code_is_emitted_for_every_supported_stack`.

## Risks

- Golden traces in `tool.rs` / `run/tests.rs` may assert exact observation text; update them in the same change as the new tests.
- `tool_is_mutating` is `pub(crate)` and tested (`opencode.rs:3834-3860`); moving the list risks a second copy - keep exactly one and make `diagnostics::is_mutation` delegate too.
- The persisted line must be deterministic, clipped and never added on failures (the model must not skip recovery reads after an error).
- WP-3's "infer language" variant changes generated paths (`.txt` -> `.ts`) and can collide with hand-written files; refuse-with-message is safer. WP-4 prompt-token numbers are reconstructed from event payloads, not measured (no trace rows).

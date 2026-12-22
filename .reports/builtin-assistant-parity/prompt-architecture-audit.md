# Prompt architecture audit - built-in assistant vs OpenCode v1.19.5

Worktree: `feature-builtin-assistant-parity`, HEAD `9878431` (Scout 1). OpenCode reference:
`/home/spanexx/opencode-ref` v1.19.5 @ `810c0eba1a`. Read-only audit; no code changed.

In-progress divergence observed while reading: `crates/fnscope-agent/src/controller/contract.rs`
has uncommitted native-replay fields (`tool_call_id`, `tool_calls`), while `controller/mod.rs` and
`agent/model.rs` at HEAD still flatten the transcript. Treat native replay as in flight, not shipped.
Also: `GET /api/scopes/{id}/agent/instructions` is not present in this worktree; instructions reach
engines via `lib.rs:3128-3134` (goal/skill/plan pointer) and `guidance.rs` (OpenCode/external only).

## 1. Current Injection Map - built-in, Step 1, in wire order

| # | Block | file:line | Size (measured unless marked) | Static? | Cache-breaking? | Survives compaction? |
|---|---|---|---|---|---|---|
| 1 | System: base rulebook | `assistant.rs:807-839` via `assistant_memory.rs:336-339` | **2,572 ch / 643 tok** | static | no (prefix) | yes, pinned (system never trimmed, `assistant_memory.rs:225-310`) |
| 2 | System: session memory/culture | `assistant_memory.rs:341-345`, rendered `502-538`, updated `541-570` | JSON cap 8,000 ch (`:29`), budget 3,000 tok (`:19`) | **dynamic per turn** | **YES - first change after base** | yes in system; entries trimmed oldest-first (`:483-491`) |
| 3 | History: hot window | `assistant_memory.rs:171-181`, `350-384` | <=20k tok (`:21`) | dynamic between turns | between turns | oldest dropped first (`:302-310`) |
| 4 | History: recall slot | `assistant_memory.rs:184-200` | 0 - recall hardcoded `&[]` at `lib.rs:3258` | dynamic | n/a | dropped before hot turns (`:302-306`) |
| 5 | Prompt: workspace/context head (goal pointer, breadcrumbs, snapshot, refs, hidden focus) | `model.rs:284`; `lib.rs:3049-3134`, `3085-3118`, `3120-3126`, `3136-3169`, `3289-3304`; `goal_context.rs:10-48` | <=40,000 ch (`model.rs:14`) | dynamic per turn | **YES - head of prompt** | clipped head-first (`model.rs:363-376`) |
| 6 | Prompt: mode rules | `model.rs:248-255` | 148 ch build / 216 ch plan | semi-static | no within turn | yes |
| 7 | Prompt: capability directory (all registry specs) | `model.rs:237-241`; `controller/mod.rs:209` | **~5,249 ch catalog** (60 `def()` specs) + adapter specs | semi-static | no within turn | yes (regenerated) |
| 8 | Prompt: long instruction paragraph | `model.rs:256-288` | **2,122 ch** | static | no | yes |
| 9 | Prompt: conversation transcript | `model.rs:286`, `322-328`, clip `345-360` | grows; hard cap **240,000 ch** (`model.rs:12`) | dynamic | after cap: prefix shifts every step | tail kept; **first user question can be clipped** |
| 10 | Prompt: task tail | `tasks.rs:46-64`; appended `controller/mod.rs:195` | ~14 ch + ~50/task | dynamic on todo_write | tail only | yes (tail) |
| 11 | Prompt: `Callable now` | `model.rs:242-246`, `282-283` | ~500 ch for 29 names | dynamic on discover | **tail only - W7 fix** (`board.md:53`) | yes (tail) |
| 12 | Tools payload | `assistant.rs:1457-1460`; core 29 `discovery.rs:8-38` | ~8,090 bytes for 27 core specs (`.reports/builtin-assistant-parity/scout-1-transport.md:65`) + discovered | dynamic on discover | separate from prompt | re-sent every step |
| 13 | Terminal digest | built `lib.rs:3255`; discarded for built-in `3501-3518`; delivered only `3323-3332` (OpenCode), `3414-3423` (external) | variable | dynamic | n/a | **never reaches built-in** |
| 14 | Memory hints | `assistant_memory.rs:3749-3756` (only into the discarded `layers.prompt`) | <=5 hints | dynamic | n/a | not delivered to built-in |

Order: `system(base -> culture)` -> `history(hot -> recall)` -> `prompt(context -> rules -> directory
-> paragraph -> conversation -> tasks -> Callable now)`. Fixed core before the directory is
2,572 + 148 + 2,122 + ~500 = ~5.3k ch; the directory alone adds ~5.2k+.

Cache findings: culture in system (`assistant_memory.rs:336-347`) and context at prompt head
(`model.rs:284`) invalidate the cross-turn prefix; within a turn only the two tail blocks change.
Once the 240k clip engages the "prefix" moves each step (`model.rs:345-360`). Measured cache share
92.5% built-in (`scout-1-transport.md:63`); OpenCode MCP arm 89.6% (`:64`).

## 2. Parity Gap Table (fnscope built-in vs OpenCode v1.19.5)

| Rule / pattern | fnscope built-in | OpenCode v1.19.5 | Impact |
|---|---|---|---|
| Shared runtime rulebook | Only `assistant::system_prompt()` (`assistant_memory.rs:338`) | `native_guidance_for` incl. `SHARED_RULES` (`opencode.rs:3741-3745`; `guidance.rs:37-67`) | built-in misses permissions, goal/skill rules, codegen dry-run, transport, progress etiquette. Drift vs `PRD-TRD-agent-os.md:208` ("used by built-in and external engines") |
| Project memory (AGENTS.md / CLAUDE.md / CONTEXT.md) | never read (no match in `crates/`) | auto-read from cwd (`instruction.ts:59-67`, `154-168`; cwd `opencode.rs:1110`) | built-in ignores project conventions |
| Native assistant/tool replay | flattened `role: content` text (`model.rs:322-328`; `assistant.rs:1098-1107`) | assistant `tool-call` + `tool` result messages (`request.ts:100-111`; `message-v2.ts:300-329`, `419-427`) | model cannot pair calls/results; reasoning overhead. In-progress fix in uncommitted `contract.rs` |
| Transport guidance | none | MCP/CLI/Both section (`guidance.rs:70-126`, `176`) | built-in guesses bridge/CLI behavior |
| Orchestrator rules | none (though `task` is core, `discovery.rs:37`, registered `run/mod.rs:489-496`) | "subagents true" (`opencode.rs:3742`); external gets false (`engine.rs:898`) | capability statement inconsistent: descriptor says false (`engine.rs:427`) while a real task tool exists (also `goal-builtin-assistant-parity.md:159`) |
| Mode rules | once, per-step prompt (`model.rs:248-255`) | system (`guidance.rs:178-190`) **and** user prompt (`opencode.rs:3786-3790`) | OpenCode sees duplication; built-in sees it only inside the giant user message |
| Final answer contract | base demands `Follow-up:` (`assistant.rs:811-814`) while `model.rs:281-283` says "only the answer" | one concise answer rule (`guidance.rs:66-67`) | contradiction only in built-in; can extend or truncate turns |
| Batch independent calls | no instruction | explicit (`default.txt:82`, `anthropic.txt:83`) | serial single-tool turns, extra steps |
| No re-verify after mutation | no rule | only CLI section (`guidance.rs:109-110`) | redundant get*/list*/read_file |
| Terminal digest | dropped (`lib.rs:3501-3518`) | delivered (`lib.rs:3323-3332`) | built-in blind to shell tail unless it calls `terminal.read` |
| Session memory | culture in system (`assistant_memory.rs:336-347`) | none; own compaction (`compaction.ts:28-31`, `271-311`) | built-in gets stale entities/errors and loses prefix cache |
| Compaction | tail-char clip (`model.rs:12`, `345-360`) | prune tool outputs + summarize head, keep tail turns (`compaction.ts:271-311`) | can lose the first user question; no observation aging |
| Tool catalog | 29 core + progressive discover (`discovery.rs:8-38`, `56-102`) | full 59-tool MCP catalog every step (`scout-1-transport.md:50,65`) | opposite costs: built-in spends steps, OpenCode spends tokens |
| Discover echo | full `{name,description,parameters}` written into transcript (`discovery.rs:95-99` -> `controller/mod.rs:461-475`) | tool schemas sent once as definitions | same schema re-sent in every later step |
| Empty-reply retry | consumes a step (`controller/mod.rs:242-245`) | session-level retry (`retry.ts`) | step-limit burn |

## 3. Proposed Robust Architecture (better than OpenCode)

### 3.1 Layered structure with one enforced cache boundary

```
L0 CORE      static, engine-agnostic, versioned           ~900 ch
   identity · grounding · permissions · tool etiquette · completion · answer shape
L1 TONE      static per model family                      ~150-250 ch
   reasoning-model vs chat · verbosity · batching
L2 PROJECT   stable per project/session                   variable
   root · AGENTS.md · goal/skill pointers · transport · mode/access
   ===== CACHE BOUNDARY (asserted by test): system message = L0+L1+L2 =====
MESSAGES     native history (assistant tool_calls / tool results)
TAIL         regenerated every step
   question · tasks · Callable now · memory hints · terminal digest
```

L0/L1 never change; L2 changes only on project/goal/settings change. Everything volatile is last, so
discovery and task updates invalidate only the tail. This is OpenCode's static-header-then-dynamic
pattern (`request.ts:57-77`) plus its dynamic-reminder pattern (`reminders.ts:26-47`) and max-step
tail (`prompt.ts:1281`), without its one-giant-system-message cache coupling.

### 3.2 Compaction-survival rules

- L0-L2 live in system and are never clipped (today already true for the base: `assistant_memory.rs:225-310`).
- Culture leaves system: append as a post-history system message or tail block; change it only between turns.
- Native history: age tool outputs before dropping turns (mirror `compaction.ts:28-31`, `271-311`).
- Flattened fallback: pin the first user question and current tasks, then keep the newest tail.
- Enforce `min(session ceiling, model window)` in the built-in request; the 240k-char clip
  (`model.rs:12`) is either 4x over a 16k ceiling or 3x under a 200k one.

### 3.3 One source of truth across Built-in / OpenCode / future fnscope-agent-v1

```rust
// crates/fnscope-agent/src/prompt.rs (pure, no IO)
pub struct PromptFacts<'a> { /* mode, access, tool_mode, subagents, family,
                               project, goal, skill, callable, tasks, memory, question */ }
pub fn system(facts: &PromptFacts) -> SystemLayers   // core, tone, project
pub fn tail(facts: &PromptFacts) -> String           // tasks, callable, hints
```

- `assistant::system_prompt()` becomes `prompt::core()` (locked name kept).
- `guidance::native_guidance_for()` = `system()` + transport section; `engine.rs:898` must pass the
  real `ToolMode`, not always MCP.
- `assistant_memory::build_system()` = `system()` with no culture.
- `FenceModel::prompt()` = `tail()` only; delete the duplicated rules.
- Golden tests hash L0/L1 bytes and assert every engine sends the same prefix.

### 3.4 Wording cuts/additions (before -> after)

1. `assistant.rs:809` "Use only the supplied context." -> "Ground every claim in the supplied
   context or a tool observation; if neither has it, say so."
2. `assistant.rs:811-814` "under 120 words ... End with one line beginning `Follow-up:`" -> "For a
   pure explanation: under 120 words, then one `Follow-up:` line grounded in a real caller, callee
   or step. For a task: skip Follow-up; report what changed and what was verified."
3. `model.rs:280-281` second discover rule -> fold into the directory header: "Loaded now:
   {active}. Call `tools.discover` once, only for a tool you need that is not loaded."
4. `model.rs:281-282` "never emit a fenced action block" -> "Use the native tool interface." (do not
   name a legacy format the model never saw).
5. `model.rs:271-275` "...because the scope cannot seal clean while they fail." -> "Fix
   external-caller or test errors the impact check reports before you finish." (sealing is not
   gated on diagnostics: `controller/mod.rs:354-367`).
6. Add: "Batch independent calls in one reply; sequence only when a later call needs an earlier
   result." (pattern: `default.txt:82`).
7. Add: "After a mutation, trust its observation; re-read or list again only when the observation is
   ambiguous or an error says the state changed."
8. `tasks.rs:54` "Active tasks:" -> "Active tasks (authoritative; older todo_write echoes may be
   stale):"; drop `| data={tasks}` at `controller/mod.rs:425-427`.
9. Culture: drop marker-word "Errors" (`assistant_memory.rs:725-732` extracts `error`, `failed`,
   `panic`, `409`, `nil`), render summary + 3 newest turns.
10. Delete duplicate trace/app/impact/invoke rules from `model.rs:263-276`; keep each once in L0.
11. `goal_context.rs:24,30,34,38,43-46` names `skill.get`, `plan.get`, `goal.get`, `plan.upsert`,
    `goal.proposeEdit`, none in `CORE_TOOLS` (`discovery.rs:8-38`): add them to core or say
    "discover it once".

## 4. Concrete Implementation Plan

| Slice | Change | Files | Measure |
|---|---|---|---|
| A | Add `prompt` module + golden layer tests; move culture out of system to post-history/tail | `assistant_memory.rs`, `model.rs`, `guidance.rs`, `assistant.rs` tests | cache-read share over a 3-turn session should rise; reasoning unchanged |
| B | Wording dedupe/cuts, batch + no-reverify + completion rules, task echo removal | `model.rs`, `assistant.rs`, `tasks.rs`, `controller/mod.rs`, `guidance.rs` | reasoning/step and steps |
| C | Project memory parity: server reads AGENTS.md once into L2 for every engine (or add the instructions endpoint) | `lib.rs` context assembly, `assistant_memory.rs` | task accuracy, prompt chars |
| D | Real budget: ceiling-aware pruning + tool-output aging + pin first question, replacing the fixed 240k clip | `model.rs`, `assistant_memory.rs`, `lib.rs` | max input tokens vs ceiling, no lost question |
| E | Integrate native replay when the in-progress `contract.rs` work lands (keep `FNSCOPE_NATIVE_MESSAGES` A/B) | `contract.rs`, `controller/mod.rs`, `model.rs`, `assistant.rs` | provider acceptance, reasoning/step |

Measurement: `agent_traces` already records `model.step` reasoning tokens (`model.rs:104-125`) and
`turn.finish` totals (`run/mod.rs:337-360`). Add `prompt.version` and `system.hash` to `turn.start`
(`run/mod.rs:282-301`). Run the same fixture on the same model at `thinking: max`, 3+ runs per arm
(one-run noise is a recorded risk, `goal-builtin-assistant-parity.md:177`). Primary: median
reasoning tokens/step **983 -> <=477** (`scout-1-transport.md:19-20`) and steps 24 -> <=20;
secondary: total tokens, cache-read share, task completion, tool-error rate, permission prompts.
Current W7 hotel-10 was 24,522 reasoning vs the ~9,500 target (`goal-builtin-assistant-parity.md:185-187`).

Risks: prompt cuts may shift reasoning into more steps (measure per completed task); culture removal
may hurt recall; AGENTS.md injection grows L2; native replay may be rejected by some providers (keep
flattened fallback); wording changes can silently weaken permission behavior.

Do NOT change: `Callable now` tail position (W7 fix); permission policy, plan-mode isolation,
destructive-shell guard; goal/skill pointers and the never-edit-goal rule (move, never delete);
locked names `system_prompt` / `native_guidance_for` / `ToolMode` (`rust-api.md:3172-3182`); the tool
registry/progressive-discovery mechanism (fix wording and schema echo, not the mechanism);
OpenCode's own provider-prompt and AGENTS.md loading; the uncommitted `contract.rs` native-replay
work owned by another writer.

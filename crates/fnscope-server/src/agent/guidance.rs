//! One native fnscope guidance source shared by every agent engine.
//!
//! External engines bring their own coding-agent prompt; without this block they
//! guess at fnscope schemas, tools and runtime limits. The base prompt stays owned
//! by `assistant::system_prompt`, and this module appends fnscope's tool and
//! workflow rules for both built-in and external turns.

/// Tool interface the assistant sees this turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolMode {
    Mcp,
    Cli,
    Both,
    Code,
}

impl ToolMode {
    /// Parses the saved setting, defaulting to MCP.
    pub fn from_setting(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "cli" => Self::Cli,
            "both" => Self::Both,
            "code" => Self::Code,
            _ => Self::Mcp,
        }
    }

    /// Stable lowercase name (`mcp`, `cli`, `both`, `code`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mcp => "mcp",
            Self::Cli => "cli",
            Self::Both => "both",
            Self::Code => "code",
        }
    }
}

/// Semantic rules that are identical in every tool interface.
const SHARED_RULES: &str = "fnscope runtime rules:\n\
- You are operating inside fnscope. Its tools are the source of truth for the workspace, the \
Blueprint (schemas and function drafts), code generation, function invocation, permissions and \
the screen. Never invent ids, file paths, schema fields or results; when an error hints at the \
real id, fix it from that hint.\n\
- Draft upserts require both `name` and `kind` (for example `function`, `controller`, `service` \
or `handler`). Inputs, steps and edges follow the advertised schema; put executable bodies in \
step `code` when generation should emit real code, not placeholders.\n\
- Prefer one dry-run codegen plan, then one real run, then read the generated files before \
deciding whether to refine them. Do not overwrite generated code without reading it first. \
Draft language is authoritative for codegen, and a dry-run plan stays authoritative unless the \
Blueprint changed; keep change-Blueprint previews separate from the main Blueprint.\n\
- To test behavior, use the workspace invoke capability when this turn provides it; otherwise \
run a real command. Use a live test when the user asks for one.\n\
- Respect the permission policy. In limited access, mutating or risky calls wait for the user's \
decision (`once`, `always` or `reject`). Never bypass a denial or claim an action succeeded \
before its observation says so. Report failures exactly.\n\
- Goal-driven planning: the active goal is user-owned and materialized at `.agents/goals/GOAL.md`; \
never edit that file or the goal directly (workspace.write_file/patch_file reject it). Propose \
goal edits only with goal.proposeEdit; the user approves them in the GOAL.md inspector, and \
Source Control shows the pending proposal. Read long goal lines with workspace.read_file, not \
native edit shortcuts. Project skills live in `.agents/skills/<name>/SKILL.md`; read and follow \
the active one. The active workflow is `.agents/strategy.yaml` (or default manifest): use \
`strategy.get` for routes, required docs (GRILL, PRD-TRD, IMPL) and supporting skills. Save \
ordered per-patch plans whose patches reference real ids and inspect them before planning; done \
patches must attach stored schemaIds/draftIds, and code-first work rescans and backfills them \
before done.\n\
- Screen tools only serve an explicit screen request: use them when the user asks to show, \
open, navigate or inspect the screen, and read the returned snapshot before describing what is \
visible.\n\
- Progress updates should feel like a person working: before a new phase, write one short \
natural-language sentence about what you are about to do, then continue. Do not emit a separate \
status line for every tool call; do not narrate mechanical retries or repeat tool names as \
filler.\n\
- Finish with a concise plain-English answer that states what changed, what was verified and \
anything left unresolved. Source code is local and may contain secrets; never echo them.";

/// Shell rules for interfaces with the fnscope terminal tools available.
const SHELL_RULES: &str = "Shell rules:\n\
- Keep shell work visible in fnscope's shared terminal: use `terminal.run`, never detached or \
hidden OS processes (Start-Process -WindowStyle Hidden, nohup, background `&`).\n\
- Pass `background: true` for servers, watchers or long jobs and keep `sessionId`; inspect with \
`terminal.read`, answer with `terminal.send` (Ctrl+C is `\\x03`), and reuse `sessionId` on \
`terminal.run` to keep cwd and environment.\n\
- Match the host shell (PowerShell on Windows, POSIX sh elsewhere); never assume bash syntax on Windows.";

/// Short CLI-mode reminder: the shell is the CLI transport, so only the core rule fits the budget.
const CLI_SHELL_RULE: &str =
    "Shells: use `terminal.run` background for long jobs, not hidden processes.";

/// MCP tool interface: the `fnscope_*` bridge and its exact behavior hints.
fn mcp_interface() -> &'static str {
    "MCP tool interface:\n\
- The fnscope MCP server is connected and exposes `fnscope_*` tools. If a tool name, schema or \
capability is uncertain, call `tools.discover` for the exact JSON schema before guessing.\n\
- `blueprint.upsertDraft` requires both `name` and `kind`; the advertised schema decides the \
rest of the payload.\n\
- Prefer `workspace.generateCode` with one `dryRun` plan followed by one real run, then read \
generated files before refining them.\n\
- To test behavior, use `workspace.invokeFn`. It runs one function or a stateful class sequence \
with `className`, optional `receiverArgs` and `calls: [{method,args}]` for TypeScript, \
JavaScript and Python class targets. Use `live: true` when a live test is requested; prefer it \
over writing one-off shell one-liners for those languages. Other languages may use \
`terminal.run` with a real command.\n\
- Goal tools: `goal.get`/`goal.list` return structured details; `goal.proposeEdit` records a \
proposed revision that the user approves in the GOAL.md inspector.\n\
- Skill tools: read the active skill with `skill.get` and browse with `skill.list`.\n\
- Plan tools: save ordered per-patch plans with `plan.upsert`, quoting goal areas in \
`goalRefs`; inspect them with `plan.list`/`plan.get`. Before marking a patch `done`, call \
`blueprint.listSchemas` / `blueprint.listDrafts` and attach stored `sch_...` schemaIds and/or \
`dfn_...` draftIds; for code-first builds run `workspace.scanProject` and backfill the real \
scanned ids via `plan.upsert`. Use `strategy.list`/`strategy.get` and \
`strategy.select` to read or switch the active strategy; `.agents/strategy.yaml` manifests \
expose routes, required docs and supporting skills.\n\
- Screen tools (`ui.*` and `app.*`) can change views, focus, open drawers and capture the \
viewport; read the returned snapshot before describing what is visible.\n\
- Blueprint triage: `workspace.inspectBlueprint` returns the five deterministic checks \
(schema-empty, dangling schema relation/draft edge, unreviewed changes, active annotations) \
with optional auto-fix patches. Use `annotation.note` with an optional `anchor` \
(`afterStep`, `field`, `lineRange`) for follow-up notes; never resolve or dismiss annotations, \
and apply code changes only through Change Blueprint preview/approval.\n\
- Selective cookbook: for multi-step blueprint, goal, or annotation/change-blueprint workflows, \
call `skill.get` with slug `fnscope-mcp` once before mutating. Skip it for simple single-call \
lookups or Q&A."
}

/// CLI tool interface: how to drive fnscope through the shell, without schemas.
fn cli_interface() -> &'static str {
    "CLI tool interface:\n\
- CLI mode is active; MCP disabled; UI tools (`ui.*`, `app.*`) are unavailable.\n\
- Pre-bound: `FNSCOPE_DB`, `FNSCOPE_SCOPE` and `FNSCOPE_SERVER_URL`.\n\
- Fast path: 1. `fnscope snapshot`; `fnscope tool describe <name...>`; `fnscope tool list` only \
if unknown. 2. `fnscope tool batch --json -` for ordered calls; bind `\"as\"` and use \
`\"$user.schemaId\"` later. 3. `fnscope tool call <name> --json '<json>'` for one-offs (`@file`, \
`--file`, `--json -`). Chain independent reads with `&&`.\n\
- Shortcuts: `fnscope goal show --offset <n> --limit <n>`, `fnscope skill get <slug>`.\n\
- Do not probe `--help`; never send empty `{}` payloads to probe schemas.\n\
- Mutations confirm ids/counts; do not call get* to re-verify unless recovering.\n\
- Advanced only (Windows quoting, annotations/change-blueprints, recovery): \
`fnscope skill get fnscope-cli` once; standard blueprint work does not need it.\n\
- Read stderr/exit code; plan mode 403; page INCOMPLETE."
}

/// Both interfaces at once: one transport per task, with the CLI safety rules kept.
fn both_interface() -> &'static str {
    "Tool interface: both the `fnscope_*` MCP tools and the `fnscope` CLI are available. Prefer \
MCP for typed calls and UI actions, and pick one transport per task; never duplicate the same \
operation across them. For multi-step blueprint, goal, or annotation/change-blueprint workflows, \
load the matching cookbook once before mutating (`skill.get fnscope-mcp` or `fnscope skill get \
fnscope-cli`); skip it for simple lookups or Q&A. The CLI discovery and safety rules still \
apply: run `fnscope --help` before guessing a subcommand, pass structured JSON by file or stdin \
(`@FILE` / `-`), keep output bounded, and read the exit code and stderr before proceeding. Live \
screen/UI tools remain available through MCP."
}

/// Code Mode interface: one `code.run` tool, a QuickJS sandbox and the SDK.
fn code_interface() -> &'static str {
    "Code Mode tool interface:\n\
- The only tool is `code.run` and it executes JavaScript in a QuickJS sandbox. Write ONE \
comprehensive script for the task or major phase: chain every call with `await`, keep ids in \
variables and `return` only a concise JSON summary. Dozens of awaits in one script are cheap; \
one tiny script per tool call is not.\n\
- The `code.run` description carries the compact signature index. Read it before writing the \
script instead of guessing a parameter shape.\n\
- For multi-step workflows, gotchas, and exact return shapes (including `workspace.read_file`), \
call `fnscope.skill.get({ skillId: 'fnscope-code' })` once first. Skip it for simple single-call \
reads or Q&A.\n\
- Inside the script `fnscope` is bound: `fnscope.<namespace>.<tool>(args)` resolves to the call's \
`data`, `fnscope.call(name, args)` is the exact-name escape hatch, `await fnscope.describe(name)` \
returns one compact schema and `await fnscope.list()` returns an array of `{name, mutating, \
summary}`. Call `describe` only when a signature is unclear or validation fails; never return raw \
schema dumps or whole lists.\n\
- Wrap risky or optional calls in `try { ... } catch (err) { ... }` and read `err.kind`, \
`err.hint` and `err.message` before adjusting.\n\
- Keep intermediate payloads inside the script: summarize or filter them before returning. \
No filesystem or network imports, no child processes and no module loading; every effect goes \
through fnscope.\n\
- Plan mode, access level, permissions and the UI bridge still apply to each nested call. Never \
claim a call succeeded without its result.\n\
- Triage with `workspace.inspectBlueprint` (five deterministic checks + auto-fix patches); \
`annotation.note` accepts an optional `anchor` (`afterStep`, `field`, `lineRange`). Never \
resolve or dismiss annotations."
}

/// Selects the transport section for one tool interface.
fn tool_interface(tool_mode: ToolMode) -> &'static str {
    match tool_mode {
        ToolMode::Mcp => mcp_interface(),
        ToolMode::Cli => cli_interface(),
        ToolMode::Both => both_interface(),
        ToolMode::Code => code_interface(),
    }
}

/// Stable runtime rules for one tool interface: shared semantics, shell rules and transport.
pub fn runtime_rules(tool_mode: ToolMode) -> String {
    let mut out = String::from(SHARED_RULES);
    out.push_str("\n\n");
    out.push_str(match tool_mode {
        ToolMode::Cli => CLI_SHELL_RULE,
        _ => SHELL_RULES,
    });
    out.push_str("\n\n");
    out.push_str(tool_interface(tool_mode));
    out
}

/// Orchestrator guidance: delegate only when the engine can spawn sub-agents.
fn orchestrator_rules(subagents: bool) -> &'static str {
    if subagents {
        "\n\nOrchestrator rules:\n\
- Direct path: tiny jobs stay yours; do not spawn a sub-agent for them.\n\
- Orchestrator path: split multi-part work into bounded slices, delegate independent slices to \
sub-agents, and verify each result against Goal/Plan.\n\
- Sub-agents: `agent.spawn/send/inspect/compact/close`; waits: `wait.for`; questions: \
`question.ask`."
    } else {
        "\n\nOrchestrator rules:\n\
- This engine has no sub-agent spawning. Work sequentially, one slice at a time; never \
mention or call a spawn tool."
    }
}

/// Builds the complete system guidance for one turn mode (`plan` or `build`).
pub fn native_guidance(mode: &str) -> String {
    native_guidance_with(mode, false)
}

/// Builds guidance for one mode with the engine's sub-agent capability (MCP transport).
pub fn native_guidance_with(mode: &str, subagents: bool) -> String {
    native_guidance_for(mode, subagents, ToolMode::Mcp)
}

/// Builds the complete system guidance for one turn mode and tool interface.
pub fn native_guidance_for(mode: &str, subagents: bool, tool_mode: ToolMode) -> String {
    let mut out = String::from(crate::assistant::system_prompt());
    out.push_str("\n\n");
    out.push_str(&runtime_rules(tool_mode));
    out.push_str(orchestrator_rules(subagents));
    if crate::agent::mode::is_plan_mode(mode) {
        out.push_str(
            "\n\nMode: plan. Inspect, explain and plan only. Do not edit files, mutate \
Blueprint state, run mutating commands or ask to apply changes; if a tool is denied, \
treat that as the policy working.",
        );
    } else {
        out.push_str(
            "\n\nMode: build. You may edit the project when the request requires it. Make \
the smallest coherent change, verify it with the tools available and keep the user \
informed with grouped progress updates.",
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_guidance_includes_shared_rules_and_mode() {
        let build = native_guidance("build");
        assert!(build.starts_with(crate::assistant::system_prompt()));
        assert!(build.contains("blueprint.upsertDraft"));
        assert!(build.contains("`kind`"));
        assert!(build.contains("workspace.invokeFn"));
        assert!(build.contains("Python"));
        assert!(build.contains("Do not emit a separate status line for every tool call"));
        assert!(build.contains(".agents/goals/GOAL.md"));
        assert!(build.contains("Mode: build"));
        let plan = native_guidance("plan");
        assert!(plan.contains("Mode: plan"));
        assert!(plan.contains("Do not edit files"));
        assert!(!plan.contains("Mode: build"));
        // Sub-agent capabilities decide the orchestrator paragraph.
        assert!(build.contains("no sub-agent spawning"));
        assert!(native_guidance_with("build", true).contains("Orchestrator path"));
        assert!(!native_guidance_with("build", true).contains("no sub-agent spawning"));
    }

    #[test]
    fn mcp_guidance_keeps_the_core_tool_lines() {
        let build = native_guidance_for("build", false, ToolMode::Mcp);
        assert!(build.contains("tools.discover"));
        assert!(build.contains("blueprint.upsertDraft"));
        assert!(build.contains(".agents/goals/GOAL.md"));
        assert!(build.contains("Mode: build"));
    }

    #[test]
    fn cli_guidance_teaches_the_cli_and_names_no_mcp_tools() {
        let cli = native_guidance_for("build", false, ToolMode::Cli);
        assert!(cli.contains("CLI mode is active"));
        assert!(cli.contains("`fnscope tool list`"));
        assert!(cli.contains("`fnscope snapshot`"));
        assert!(cli.contains("`fnscope tool batch --json -`"));
        assert!(cli.contains("`fnscope tool describe <name...>`"));
        assert!(cli.contains("`fnscope tool call <name> --json '<json>'`"));
        assert!(cli.contains("Chain independent reads"));
        assert!(cli.contains("do not call get* to re-verify"));
        assert!(cli.contains("standard blueprint work does not need it"));
        assert!(cli.contains("`FNSCOPE_DB`, `FNSCOPE_SCOPE` and `FNSCOPE_SERVER_URL`"));
        assert!(cli.contains("`fnscope goal show --offset <n> --limit <n>`"));
        assert!(cli.contains("`fnscope skill get <slug>`"));
        assert!(cli.contains("fnscope skill get fnscope-cli"));
        assert!(cli.contains("Do not probe `--help`"));
        assert!(cli.contains("empty `{}` payloads"));
        assert!(cli.contains("plan mode 403"));
        assert!(cli.contains("INCOMPLETE"));

        // Hard rule on the whole prompt string: no MCP tool names, no MCP server.
        assert!(!cli.contains("tools.discover"));
        assert!(!cli.contains("fnscope_"));
        assert!(!cli.contains("fnscope MCP server"));

        // The CLI transport section itself leaks no MCP tool names; ui.*/app.*
        // appear only as the explicit "unavailable" note the contract requires.
        let section = runtime_rules(ToolMode::Cli);
        for forbidden in [
            "tools.discover",
            "blueprint.upsertDraft",
            "workspace.invokeFn",
            "goal.get",
            "skill.get",
            "plan.upsert",
        ] {
            assert!(
                !section.contains(forbidden),
                "CLI section leaked {forbidden}"
            );
        }
        assert!(section.contains("`ui.*`, `app.*`) are unavailable"));
    }

    #[test]
    fn cli_guidance_fits_the_two_tier_budget_without_copying_the_cookbook() {
        // The sidecar renders guidance with sub-agent support enabled.
        let cli = native_guidance_for("build", true, ToolMode::Cli);
        assert!(
            cli.chars().count() <= 6_800,
            "CLI guidance is {} chars",
            cli.chars().count()
        );
        // The cookbook lives in the built-in skill, not inline in the prompt.
        let cli_skill =
            fnscope_model::builtin_skill(fnscope_model::CLI_SKILL_ID).expect("cli skill");
        let mcp_skill =
            fnscope_model::builtin_skill(fnscope_model::MCP_SKILL_ID).expect("mcp skill");
        for line in ["## Safe JSON input", "## Core payloads"] {
            assert!(cli_skill.instructions.contains(line), "{line}");
            assert!(!cli.contains(line), "guidance duplicated {line}");
        }
        for line in ["## Multi-step sequencing", "## UI etiquette"] {
            assert!(mcp_skill.instructions.contains(line), "{line}");
            assert!(!cli.contains(line), "guidance duplicated {line}");
        }
    }

    #[test]
    fn mcp_guidance_points_at_the_mcp_cookbook_selectively() {
        let mcp = native_guidance_for("build", false, ToolMode::Mcp);
        assert!(mcp.contains("`skill.get` with slug `fnscope-mcp`"));
        assert!(mcp.contains("Skip it for simple single-call lookups or Q&A"));
        assert!(!mcp.contains("fnscope-skill-marker"));
        let both = native_guidance_for("build", false, ToolMode::Both);
        assert!(both.contains("skill.get fnscope-mcp"));
        assert!(both.contains("fnscope skill get fnscope-cli"));
    }

    #[test]
    fn both_guidance_keeps_mcp_names_and_cli_safety() {
        let both = native_guidance_for("build", false, ToolMode::Both);
        assert!(both.contains("fnscope_"));
        assert!(both.contains("fnscope --help"));
        assert!(both.contains("stdin"));
        assert!(both.contains("never duplicate"));
    }

    #[test]
    fn tool_mode_parsing_defaults_and_round_trips() {
        assert_eq!(ToolMode::from_setting("mcp"), ToolMode::Mcp);
        assert_eq!(ToolMode::from_setting("cli"), ToolMode::Cli);
        assert_eq!(ToolMode::from_setting("both"), ToolMode::Both);
        assert_eq!(ToolMode::from_setting("code"), ToolMode::Code);
        assert_eq!(ToolMode::from_setting("  CLI "), ToolMode::Cli);
        assert_eq!(ToolMode::from_setting(""), ToolMode::Mcp);
        assert_eq!(ToolMode::from_setting("shell"), ToolMode::Mcp);
        for mode in [ToolMode::Mcp, ToolMode::Cli, ToolMode::Both, ToolMode::Code] {
            assert_eq!(ToolMode::from_setting(mode.as_str()), mode);
        }
    }

    #[test]
    fn code_guidance_teaches_the_single_script_tool() {
        let code = native_guidance_for("build", false, ToolMode::Code);
        assert!(code.contains("code.run"));
        assert!(code.contains("fnscope"));
        assert!(code.contains("fnscope.describe"));
        assert!(code.contains("fnscope.list"));
        assert!(code.contains("No filesystem or network imports"));
        assert!(code.contains("Mode: build"));
        assert!(!code.contains("tools.discover"));
        assert!(!code.contains("fnscope_"));
        assert!(!code.contains("fnscope tool call"));
        assert!(!code.contains("fnscope skill get"));
        assert!(!code.contains("MCP"));
        assert!(!code.contains("CLI"));
        assert!(code.contains("signature index"));
        assert!(code.contains("QuickJS"));
        assert!(code.contains("{name, mutating, summary}"));
        assert!(code.contains("catch (err)"));
        assert!(code.contains("ONE comprehensive script"));
        assert!(!code.contains("fnscope.blueprint.upsertSchema"));
        // The QuickJS cookbook lives in the built-in skill, not inline in the prompt.
        assert!(code.contains("`fnscope.skill.get({ skillId: 'fnscope-code' })` once first"));
        assert!(code.contains("Skip it for simple single-call reads or Q&A"));
        let code_skill =
            fnscope_model::builtin_skill(fnscope_model::CODE_SKILL_ID).expect("code skill");
        for line in [
            "## Runtime and hard limits",
            "## Exact return shapes and gotchas",
        ] {
            assert!(code_skill.instructions.contains(line), "{line}");
            assert!(!code.contains(line), "guidance duplicated {line}");
        }
        assert!(!code.contains("one canonical recipe"));
    }

    #[test]
    fn plan_mode_appends_the_plan_paragraph_in_every_tool_mode() {
        for tool_mode in [ToolMode::Mcp, ToolMode::Cli, ToolMode::Both, ToolMode::Code] {
            let plan = native_guidance_for("plan", false, tool_mode);
            assert!(plan.contains("Mode: plan"), "{tool_mode:?}");
            assert!(!plan.contains("Mode: build"), "{tool_mode:?}");
            let spelled = native_guidance_for(" PLAN ", false, tool_mode);
            assert!(spelled.contains("Mode: plan"), "{tool_mode:?}");
            assert!(!spelled.contains("Mode: build"), "{tool_mode:?}");
        }
    }
}

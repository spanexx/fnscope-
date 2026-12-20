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
}

impl ToolMode {
    /// Parses the saved setting, defaulting to MCP.
    pub fn from_setting(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "cli" => Self::Cli,
            "both" => Self::Both,
            _ => Self::Mcp,
        }
    }

    /// Stable lowercase name (`mcp`, `cli`, `both`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mcp => "mcp",
            Self::Cli => "cli",
            Self::Both => "both",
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
- Goal-driven planning: the active goal is user-owned and materialized at `.agents/goals/GOAL.md` \
so you can read it when needed; never edit that file or the goal directly. Propose goal edits \
only; the user approves them. Project skills live in `.agents/skills/<name>/SKILL.md`; read the \
active one and follow its instructions. Save ordered per-patch plans whose patches reference \
real ids, and inspect them before planning.\n\
- Screen tools only serve an explicit screen request: use them when the user asks to show, \
open, navigate or inspect the screen, and read the returned snapshot before describing what is \
visible.\n\
- Progress updates should feel like a person working: before a new phase or group of related \
actions, write one short natural-language sentence explaining what you are about to do, then \
continue. Do not emit a separate status line for every tool call, do not repeat tool names as \
filler and do not narrate mechanical retries. Explain a real change of plan once.\n\
- Finish with a concise plain-English answer that states what changed, what was verified and \
anything left unresolved. Source code is local and may contain secrets; never echo them.";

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
proposed revision for the user's approval.\n\
- Skill tools: read the active skill with `skill.get` and browse with `skill.list`.\n\
- Plan tools: save ordered per-patch plans with `plan.upsert`, and inspect them with \
`plan.list`/`plan.get`.\n\
- Screen tools (`ui.*` and `app.*`) can change views, focus, open drawers and capture the \
viewport; read the returned snapshot before describing what is visible."
}

/// CLI tool interface: how to drive fnscope through the shell, without schemas.
fn cli_interface() -> &'static str {
    "CLI tool interface:\n\
- You are running inside fnscope with CLI tool mode active. MCP tooling is intentionally \
disabled in this session - do not call or search for MCP tools. Use your shell tool to run the \
`fnscope` CLI for all fnscope workspace operations (goals, skills, plans, blueprints, schemas, \
drafts, edges, graph inspection and rescans). The active turn mode and access level are \
enforced by the CLI and server (`FNSCOPE_TURN_MODE`, `FNSCOPE_ACCESS`): plan mode rejects \
mutations, and limited access still asks before risky calls.\n\
- Scoping: `fnscope` is already on PATH and pre-bound to this project and database through \
`FNSCOPE_DB`, `FNSCOPE_SCOPE` and `FNSCOPE_SERVER_URL`. Never hunt for SQLite files or other \
projects; `fnscope --help` confirms orientation.\n\
- Discover before calling: never guess subcommands, flags or JSON fields. Run `fnscope --help` \
or `fnscope <group> --help` first and reuse what you learned. Group index: goal, skill, plan, \
schema, draft, type, annotation, change, scan, check, generate, tool, open, projects, create, \
env.\n\
- Structured input and shell safety: prefer `--json` output when parsing. Pass multi-line or \
nested JSON by file or stdin (`@FILE` / `-`, `fnscope tool call <name> --file <path>` or \
`--json -`) instead of nested quotes on Windows (cmd/PowerShell) or POSIX. Clean up temp \
payload files, keep output bounded (filter/page, redirect large JSON), and always read the \
exit code and stderr before proceeding.\n\
- Core playbook: check the active goal before planning. If a goal or document response is \
truncated or shows an outline/incomplete warning, read every remaining page (via the printed \
paging command or spill file) before planning or claiming you read it. Load relevant skills \
before specialized work. Use real ids from output and fix hinted ids directly. Draft language \
is authoritative for codegen and a dry-run stays authoritative unless the blueprint changed; \
keep change-blueprint previews separate from the main blueprint. Batch independent reads, and \
after editing source files rescan so the graph and UI stay in sync.\n\
- Live screen/UI navigation tools are unavailable in CLI-only mode. Do not invent UI tool \
calls; tell the user directly if a view switch would help.\n\
- Error recovery: read the error plus `fnscope <subcommand> --help` once and fix the call. \
Never retry an identical failing command or guess MCP names.\n\
- Milestones: a one or two sentence update after a coherent milestone, not after every shell \
command; be transparent about failures and partial reads."
}

/// Both interfaces at once: one transport per task, with the CLI safety rules kept.
fn both_interface() -> &'static str {
    "Tool interface: both the `fnscope_*` MCP tools and the `fnscope` CLI are available. Pick \
one transport per task and never duplicate the same operation across them. The CLI discovery \
and safety rules still apply: run `fnscope --help` before guessing a subcommand, pass \
structured JSON by file or stdin (`@FILE` / `-`), keep output bounded, and read the exit code \
and stderr before proceeding. Live screen/UI tools remain available through MCP."
}

/// Selects the transport section for one tool interface.
fn tool_interface(tool_mode: ToolMode) -> &'static str {
    match tool_mode {
        ToolMode::Mcp => mcp_interface(),
        ToolMode::Cli => cli_interface(),
        ToolMode::Both => both_interface(),
    }
}

/// Stable runtime rules for one tool interface: shared semantics plus the transport section.
pub fn runtime_rules(tool_mode: ToolMode) -> String {
    let mut out = String::from(SHARED_RULES);
    out.push_str("\n\n");
    out.push_str(tool_interface(tool_mode));
    out
}

/// Orchestrator guidance: delegate only when the engine can spawn sub-agents.
fn orchestrator_rules(subagents: bool) -> &'static str {
    if subagents {
        "\n\nOrchestrator rules:\n\
- Direct path: a tiny job (one file edit, one schema or draft tweak, a narrow question, a \
small bug fix) is yours to do directly; do not spawn a sub-agent for it.\n\
- Orchestrator path: for a multi-part feature or a multi-entity blueprint, decompose the \
work into bounded, independent slices and delegate parallel or independent slices to \
sub-agents; verify each slice's result before combining them, and stay aligned with the \
active Goal and Plan."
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
    if mode.trim().eq_ignore_ascii_case("plan") {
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
        assert!(cli.contains("CLI tool mode active"));
        assert!(cli.contains("fnscope --help"));
        let index = "goal, skill, plan, schema, draft, type, annotation, change, scan, check, \
                    generate, tool, open, projects, create, env";
        for group in index.split(", ") {
            assert!(cli.contains(group), "missing CLI group {group}");
        }
        assert!(cli.contains("truncated"));
        assert!(cli.contains("incomplete"));
        assert!(cli.contains("never edit"));
        assert!(cli.contains("stdin"));
        assert!(cli.contains("nested quotes"));
        assert!(cli.contains("Live screen/UI navigation tools are unavailable in CLI-only mode"));

        // Hard rule on the whole prompt string: no MCP tool names, no MCP server.
        assert!(!cli.contains("tools.discover"));
        assert!(!cli.contains("fnscope_"));
        assert!(!cli.contains("fnscope MCP server"));

        // The CLI transport section itself leaks no MCP tool names.
        let section = runtime_rules(ToolMode::Cli);
        for forbidden in [
            "tools.discover",
            "blueprint.upsertDraft",
            "workspace.invokeFn",
            "goal.get",
            "skill.get",
            "plan.upsert",
            "ui.",
        ] {
            assert!(
                !section.contains(forbidden),
                "CLI section leaked {forbidden}"
            );
        }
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
        assert_eq!(ToolMode::from_setting("  CLI "), ToolMode::Cli);
        assert_eq!(ToolMode::from_setting(""), ToolMode::Mcp);
        assert_eq!(ToolMode::from_setting("shell"), ToolMode::Mcp);
        for mode in [ToolMode::Mcp, ToolMode::Cli, ToolMode::Both] {
            assert_eq!(ToolMode::from_setting(mode.as_str()), mode);
        }
    }

    #[test]
    fn plan_mode_appends_the_plan_paragraph_in_every_tool_mode() {
        for tool_mode in [ToolMode::Mcp, ToolMode::Cli, ToolMode::Both] {
            let plan = native_guidance_for("plan", false, tool_mode);
            assert!(plan.contains("Mode: plan"), "{tool_mode:?}");
            assert!(!plan.contains("Mode: build"), "{tool_mode:?}");
        }
    }
}

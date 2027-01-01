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
    assert!(build.contains("Project Conductor rules"));
    let plan = native_guidance("plan");
    assert!(plan.contains("Mode: plan"));
    assert!(plan.contains("Do not edit files"));
    assert!(!plan.contains("Mode: build"));
    assert!(build.contains("no sub-agent spawning"));
    assert!(native_guidance_with("build", true).contains("Delegation path"));
    assert!(native_guidance_with("build", true).contains("agent.spawn"));
    assert!(!native_guidance_with("build", true).contains("no sub-agent spawning"));
    let native = native_guidance_for_engine("build", SubagentMode::Native, ToolMode::Mcp);
    assert!(native.contains("native sub-agent tools"));
    assert!(native.contains("not exposed to this engine"));
    assert!(!native.contains("Sub-agents: `agent.spawn"));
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

    assert!(!cli.contains("tools.discover"));
    assert!(!cli.contains("fnscope_"));
    assert!(!cli.contains("fnscope MCP server"));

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
    let cli = native_guidance_for("build", true, ToolMode::Cli);
    assert!(
        cli.chars().count() <= 6_800,
        "CLI guidance is {} chars",
        cli.chars().count()
    );
    let cli_skill = fnscope_model::builtin_skill(fnscope_model::CLI_SKILL_ID).expect("cli skill");
    let mcp_skill = fnscope_model::builtin_skill(fnscope_model::MCP_SKILL_ID).expect("mcp skill");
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

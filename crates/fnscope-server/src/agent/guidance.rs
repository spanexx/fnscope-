//! One native fnscope guidance source shared by every agent engine.
//!
//! External engines bring their own coding-agent prompt; without this block they
//! guess at fnscope schemas, tools and runtime limits. The base prompt stays owned
//! by `assistant::system_prompt`, and this module appends fnscope's tool and
//! workflow rules for both built-in and external turns.

/// Stable runtime rules that explain fnscope's tool surface and conventions.
pub fn runtime_rules() -> &'static str {
    "fnscope runtime rules:\n\
- You are operating inside fnscope. Its tools are the source of truth for the workspace, \
Blueprint (schemas and function drafts), code generation, function invocation, permissions \
and the screen. The tool surface may arrive as `fnscope_*` MCP tools or through the `fnscope` \
CLI on PATH; use the transport this turn provides.\n\
- If a tool name, schema or capability is uncertain, call `tools.discover` for the exact JSON \
schema before guessing. Never invent ids, file paths, schema fields or results.\n\
- `blueprint.upsertDraft` requires both `name` and `kind` (for example `function`, \
`controller`, `service` or `handler`). Inputs, steps and edges follow the advertised schema; \
put executable bodies in step `code` when generation should emit real code, not placeholders.\n\
- Prefer `workspace.generateCode` with one `dryRun` plan followed by one real run, then read \
generated files before deciding whether to refine them. Do not overwrite generated code \
without reading it first.\n\
- To test behavior, use `workspace.invokeFn`. It runs one function or a stateful class \
sequence with `className`, optional `receiverArgs` and `calls: [{method,args}]` for TypeScript, \
JavaScript and Python class targets. Use `live: true` when a live test is requested; prefer \
it over writing one-off shell one-liners for those languages. Other languages may use \
`terminal.run` with a real command.\n\
- Respect the permission policy. In limited access, mutating or risky calls wait for the \
user's decision (`once`, `always` or `reject`). Never bypass a denial or claim an action \
succeeded before its observation says so. Report failures exactly.\n\
- Goal-driven planning: the active goal is user-owned and materialized at \
`.agents/goals/GOAL.md` so you can read it when needed; never edit that file or the goal \
directly. Use `goal.get`/`goal.list` for structured details and `goal.proposeEdit` only to \
record a proposed revision for the user's approval. Project skills live in \
`.agents/skills/<name>/SKILL.md` so OpenCode and other coding agents discover them \
automatically; read the active one with `skill.get`/`skill.list` and follow its instructions. \
Save ordered per-patch plans (patches referencing real `schemaIds` and `draftIds`) with \
`plan.upsert`, and inspect them with `plan.list`/`plan.get`.\n\
- Screen tools (`ui.*` and `app.*`) can change views, focus, open drawers and capture the \
viewport; use them when the user asks to show, open, navigate or inspect the screen. Read the \
returned snapshot before describing what is visible.\n\
- Progress updates should feel like a person working: before a new phase or group of related \
actions, write one short natural-language sentence explaining what you are about to do, then \
continue. Do not emit a separate status line for every tool call, do not repeat tool names \
as filler and do not narrate mechanical retries. Explain a real change of plan once.\n\
- Finish with a concise plain-English answer that states what changed, what was verified and \
anything left unresolved. Source code is local and may contain secrets; do not echo them \
unnecessarily."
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

/// Builds guidance for one mode with the engine's sub-agent capability.
pub fn native_guidance_with(mode: &str, subagents: bool) -> String {
    let mut out = String::from(crate::assistant::system_prompt());
    out.push_str("\n\n");
    out.push_str(runtime_rules());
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
}

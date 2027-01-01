//! Cache-friendly layered system prompt assembly.
//!
//! Provider prompt caches key on the longest unchanged prefix. The static base
//! (identity, safety and mode rules) stays first; volatile environment state,
//! project instructions and the callable tool directory are appended after it.

use std::path::Path;
use std::process::Command;

use fnscope_agent::ToolSpec;

/// Maximum characters read from one project instruction file.
const MAX_INSTRUCTION_CHARS: usize = 6_000;

/// Stable identity and mode rules that never depend on workspace state.
pub fn static_header(base: &str, mode: &str, code_mode: bool) -> String {
    let rules = if crate::agent::mode::is_plan_mode(mode) {
        "Mode: plan. Read, list, search, get, listSchemas, discover, todo_write and invoke are \
         allowed. File writes, code generation, blueprint mutations and terminal run/send are \
         denied. Explain the plan instead of mutating."
    } else {
        "Mode: build. File writes, code generation and blueprint mutations are allowed. \
         Destructive terminal commands and blueprint deletes require approval."
    };
    let mut out = String::from(base.trim());
    if !out.is_empty() {
        out.push_str("\n\n");
    }
    if !code_mode {
        out.push_str(crate::agent::guidance::shared_rules());
        out.push_str("\n\n");
    }
    out.push_str(rules);
    if code_mode {
        out.push_str(
            "\n\nCode Mode: this turn exposes only `code.run`. Its description carries the \
             compact signature index and points to the built-in `fnscope-code` skill for the \
             cookbook - read it before writing. Write ONE comprehensive JavaScript script per \
             task or phase: chain calls with `await`, keep ids in local variables, and `return` \
             one concise JSON summary (key ids, counts, verified test result); never return raw \
             schema dumps or full lists. Inside the script `fnscope` is bound: \
             `fnscope.<namespace>.<tool>(args)` resolves to `data`, `fnscope.call(name, args)`, \
             `await fnscope.describe(name)` only when a signature is unclear or validation fails, \
             `await fnscope.list()` -> `[{name, mutating, summary}]`, `await fnscope.index`, \
             `fnscope.log(value)`. Wrap risky or optional calls in `try { ... } catch (err) { ... }` \
             and read `err.kind`/`err.hint`/`err.message`. The sandbox is QuickJS: no filesystem, \
             network, process or import APIs; every effect goes through fnscope and obeys the same \
             plan/access permission rules. If a call fails mid-script, read the call log, fix the \
             failing call and continue the remaining steps in the next script instead of redoing \
             completed work.",
        );
    } else {
        out.push_str(
            "\n\nFor multi-step requests, first call `todo_write` with a short task list, and \
             update it (in_progress then completed) as you work. When the user asks to focus on, \
             isolate or switch to a function, class, file, module or the whole project, call \
             `workspace.setFocus` with the name they said and the matching kind; call \
             `workspace.clearFocus` when they ask to leave that focus. Use `app.navigate`, \
             `app.focus`, `app.openPanel`, `app.highlight`, `app.selectNode` and \
             `app.setInvokeMode` to move the user's screen when a visual explanation is clearer; \
             read the returned ScreenSnapshot before describing what is now visible. After any \
             file mutation, a pre-seal impact check runs automatically; fix reported errors \
             before finishing. Use only the native tool-calling interface; never emit a fenced \
             action block. The final answer must be only the answer; do not repeat the plan, \
             numbered steps or internal notes in it. State results only from tool observations.",
        );
    }
    out
}

/// Volatile footer: environment, project instruction files and callable tools.
pub fn dynamic_footer(
    context: &str,
    workspace_root: Option<&Path>,
    capabilities: &[ToolSpec],
    advertised: &[ToolSpec],
    code_mode: bool,
) -> String {
    let mut out = String::new();
    let context = context.trim();
    if !context.is_empty() {
        out.push_str(context);
        out.push_str("\n\n");
    }
    out.push_str("Environment state (may change between turns):\n");
    out.push_str(&environment_block(workspace_root));
    let instructions = project_instructions(workspace_root);
    if !instructions.is_empty() {
        out.push_str("\n\nProject instruction files:\n");
        out.push_str(&instructions);
    }
    if !code_mode {
        let subagent_mode = if advertised.iter().any(|tool| tool.name == "agent.spawn") {
            crate::agent::guidance::SubagentMode::FnscopeTools
        } else {
            crate::agent::guidance::SubagentMode::None
        };
        out.push_str(crate::agent::guidance::conductor_rules(subagent_mode));
    }
    if !code_mode {
        out.push_str(
            "\n\nCapability directory (call `tools.discover` when a signature is unclear):\n",
        );
        for tool in capabilities {
            out.push_str("- ");
            out.push_str(&tool.name);
            out.push_str(": ");
            out.push_str(&tool.description);
            out.push('\n');
        }
        let active = advertised
            .iter()
            .map(|tool| tool.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        out.push_str("\nCallable now: ");
        out.push_str(&active);
    }
    out
}

fn environment_block(workspace_root: Option<&Path>) -> String {
    let cwd = std::env::current_dir()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|_| "<unknown>".to_owned());
    let mut out = format!(
        "- cwd: {}\n- os: {}\n- date: {}\n",
        cwd,
        std::env::consts::OS,
        chrono::Utc::now().format("%Y-%m-%d")
    );
    if let Some(root) = workspace_root {
        out.push_str(&format!("- workspace root: {}\n", root.display()));
        if let Some(git) = git_summary(root) {
            out.push_str("- git: ");
            out.push_str(&git);
            out.push('\n');
        }
    }
    out
}

fn git_summary(root: &Path) -> Option<String> {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(root)
        .args(["status", "--short", "--branch"]);
    crate::agent::process::hide_console(&mut command);
    let output = command.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<&str> = text.lines().take(12).collect();
    if lines.is_empty() {
        None
    } else {
        Some(lines.join(" | "))
    }
}

/// Reads the small set of project-bound instruction files, capped per file.
pub fn project_instructions(workspace_root: Option<&Path>) -> String {
    let Some(root) = workspace_root else {
        return String::new();
    };
    let mut out = String::new();
    for relative in ["AGENTS.md", ".agents/goals/GOAL.md", "GOAL.md"] {
        let path = root.join(relative);
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let clipped: String = text.chars().take(MAX_INSTRUCTION_CHARS).collect();
        if clipped.trim().is_empty() {
            continue;
        }
        out.push_str("## ");
        out.push_str(relative);
        out.push('\n');
        out.push_str(clipped.trim());
        out.push('\n');
    }
    out.trim_end().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn static_header_stays_stable_and_mode_aware() {
        let build = static_header("BASE", "build", false);
        let plan = static_header("BASE", "plan", false);
        assert!(build.starts_with("BASE"));
        assert!(build.contains("Mode: build"));
        assert!(build.contains("fnscope runtime rules"));
        assert!(plan.contains("Mode: plan"));
        assert_ne!(build, plan);
    }

    #[test]
    fn dynamic_footer_places_environment_and_tools_after_context() {
        let root = std::env::temp_dir().join(format!(
            "fnscope-prompt-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        std::fs::create_dir_all(root.join(".agents/goals")).expect("temp project");
        std::fs::write(root.join("AGENTS.md"), "AGENT RULE").expect("agents file");
        std::fs::write(root.join(".agents/goals/GOAL.md"), "GOAL RULE").expect("goal file");
        let caps = vec![ToolSpec::object("workspace.read_file", "Read a file", &[])];
        let advertised = vec![ToolSpec::object("workspace.read_file", "Read a file", &[])];
        let footer = dynamic_footer("CONTEXT", Some(&root), &caps, &advertised, false);
        assert!(footer.starts_with("CONTEXT"));
        assert!(footer.contains("Environment state"));
        assert!(footer.contains("AGENT RULE"));
        assert!(footer.contains("GOAL RULE"));
        assert!(footer.contains("workspace.read_file"));
        assert!(footer.contains("Project Conductor rules"));
        assert!(footer.contains("no sub-agent spawning"));
        assert!(footer.find("Environment state").unwrap() > footer.find("CONTEXT").unwrap());
        assert!(footer.contains("Callable now:"));
        let spawn = vec![
            ToolSpec::object("workspace.read_file", "Read a file", &[]),
            ToolSpec::object("agent.spawn", "Spawn a sub-agent", &[]),
        ];
        let with_subagents = dynamic_footer("CONTEXT", Some(&root), &caps, &spawn, false);
        assert!(with_subagents.contains("Delegation path"));
        assert!(with_subagents.contains("agent.spawn/send/inspect/compact/close"));
        let _ = std::fs::remove_dir_all(root);
    }
}

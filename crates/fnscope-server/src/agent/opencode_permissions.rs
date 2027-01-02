//! Generated OpenCode v2 permission rules for main and watcher sidecars.

use serde_json::{json, Value};

use super::tool_is_mutating;

fn rule(action: &str, effect: &str) -> Value {
    json!({ "action": action, "resource": "*", "effect": effect })
}

/// OpenCode permission rules: read-only tools stay allowed, mutating/risky tools ask.
///
/// The driver answers each ask through fnscope's own `ServerPermission` policy
/// (`full`/`limited`/`plan`), so OpenCode never gets blanket `allow` for mutations.
pub(super) fn opencode_permission_config(tool_mode: &str) -> Value {
    let mut rules = vec![rule("*", "allow"), rule("question", "deny")];
    let shell = if tool_mode == "cli" { "ask" } else { "deny" };
    for (action, effect) in [
        ("shell", shell),
        ("edit", "ask"),
        ("write", "ask"),
        ("patch", "ask"),
        ("webfetch", "ask"),
        ("subagent", "ask"),
        ("task", "ask"),
    ] {
        rules.push(rule(action, effect));
    }
    // One ask per mutating fnscope tool, derived from the catalog so a new
    // mutating tool can never silently fall back to `*: allow`.
    for spec in crate::agent::catalog::tools() {
        if crate::agent::catalog::is_mutating(&spec.name) {
            rules.push(rule(
                &format!("fnscope_{}", spec.name.replace('.', "_")),
                "ask",
            ));
        }
    }
    Value::Array(rules)
}

/// OpenCode permission rules for an isolated watcher sidecar.
///
/// The main session starts `*: allow` and asks on every mutating tool. A
/// watcher sidecar is deny-by-default: only read-only native tools and the
/// watcher's own non-mutating fnscope allowlist are allowed, so bypassing the
/// MCP policy still cannot edit or run a shell.
pub(super) fn opencode_watcher_permission_config(
    tool_mode: &str,
    allowed_tools: &[String],
) -> Value {
    let mut rules = vec![rule("*", "deny")];
    for action in ["read", "glob", "grep", "list", "ls"] {
        rules.push(rule(action, "allow"));
    }
    for action in [
        "shell",
        "bash",
        "edit",
        "write",
        "patch",
        "apply_patch",
        "webfetch",
        "task",
        "subagent",
        "todowrite",
        "question",
    ] {
        rules.push(rule(action, "deny"));
    }
    if tool_mode == "code" {
        // Code Mode's nested calls are still bounded by the MCP watcher policy.
        rules.push(rule("fnscope_code_run", "allow"));
    } else {
        for tool in allowed_tools {
            let trimmed = tool.trim();
            if trimmed.is_empty() || trimmed == "__watcher_no_tools__" {
                continue;
            }
            if tool_is_mutating(trimmed, &Value::Null) {
                continue;
            }
            let normalized = trimmed
                .strip_prefix("fnscope_")
                .unwrap_or(trimmed)
                .replace('.', "_");
            rules.push(rule(&format!("fnscope_{normalized}"), "allow"));
        }
    }
    Value::Array(rules)
}

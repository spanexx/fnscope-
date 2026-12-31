//! Generated OpenCode permission rules for main and watcher sidecars.

use serde_json::{json, Value};

use super::tool_is_mutating;

/// OpenCode permission rules: read-only tools stay allowed, mutating/risky tools ask.
///
/// The driver answers each ask through fnscope's own `ServerPermission` policy
/// (`full`/`limited`/`plan`), so OpenCode never gets blanket `allow` for mutations.
pub(super) fn opencode_permission_config(tool_mode: &str) -> Value {
    let mut rules = serde_json::Map::new();
    rules.insert("*".to_owned(), json!("allow"));
    rules.insert("question".to_owned(), json!("deny"));
    for native in ["bash", "edit", "write", "patch", "webfetch", "task"] {
        let deny = native == "bash" && tool_mode != "cli";
        rules.insert(native.to_owned(), json!(if deny { "deny" } else { "ask" }));
    }
    // One ask per mutating fnscope tool, derived from the catalog so a new
    // mutating tool can never silently fall back to `*: allow`.
    for spec in crate::agent::catalog::tools() {
        if crate::agent::catalog::is_mutating(&spec.name) {
            rules.insert(
                format!("fnscope_{}", spec.name.replace('.', "_")),
                json!("ask"),
            );
        }
    }
    Value::Object(rules)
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
    let mut rules = serde_json::Map::new();
    rules.insert("*".to_owned(), json!("deny"));
    for native in ["read", "glob", "grep", "list", "ls"] {
        rules.insert(native.to_owned(), json!("allow"));
    }
    for native in [
        "bash",
        "edit",
        "write",
        "patch",
        "webfetch",
        "task",
        "todowrite",
        "question",
    ] {
        rules.insert(native.to_owned(), json!("deny"));
    }
    if tool_mode == "code" {
        // Code Mode's nested calls are still bounded by the MCP watcher policy.
        rules.insert("fnscope_code_run".to_owned(), json!("allow"));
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
            rules.insert(format!("fnscope_{normalized}"), json!("allow"));
        }
    }
    Value::Object(rules)
}

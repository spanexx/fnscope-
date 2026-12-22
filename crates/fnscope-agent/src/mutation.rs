//! Canonical mutation and persistence classification for tool names.
//!
//! Hosts spell one tool several ways (`namespace.tool`, `namespace_tool`,
//! `fnscope_namespace_tool`). The table lives here so the permission, workspace
//! invalidation and inline-confirmation seams cannot drift apart.

use serde_json::Value;

/// OpenCode's MCP server prefix, stripped before classification.
const HOST_PREFIX: &str = "fnscope_";

/// Canonical `namespace_tool` spelling used by the classifier table.
///
/// Dotted catalog names and host underscore names land on the same key; only
/// the documented prefix is stripped, matching the OpenCode event strings.
fn normalized(name: &str) -> String {
    name.strip_prefix(HOST_PREFIX)
        .unwrap_or(name)
        .replace('.', "_")
}

/// True when the tool changes project state or runs a command.
///
/// Name-only, so argument-dependent tools are judged conservatively:
/// `workspace.generateCode` counts as mutating here even under `dryRun`. Use
/// [`is_mutating_call`] when the arguments are available.
pub fn is_mutating_tool(name: &str) -> bool {
    matches!(
        normalized(name).as_str(),
        "workspace_write_file"
            | "workspace_patch_file"
            | "workspace_scanProject"
            | "terminal_run"
            | "blueprint_upsertSchema"
            | "blueprint_upsertDraft"
            | "blueprint_upsertEdge"
            | "blueprint_wireEdge"
            | "blueprint_deleteSchema"
            | "blueprint_deleteDraft"
            | "goal_proposeEdit"
            | "plan_upsert"
            | "plan_delete"
            | "bash"
            | "write"
            | "edit"
            | "patch"
            | "workspace_generateCode"
    )
}

/// True when this exact call mutates: `workspace.generateCode` is read-only
/// under `dryRun: true`, every other mutating tool ignores its arguments.
pub fn is_mutating_call(name: &str, args: &Value) -> bool {
    if !is_mutating_tool(name) {
        return false;
    }
    !(normalized(name) == "workspace_generateCode"
        && args.get("dryRun").and_then(Value::as_bool) == Some(true))
}

/// True when a successful call leaves durable state behind.
///
/// The caller owns `ok`/`simulated`: a failed or simulated call never persists
/// even when its name is listed. Deletes are included because re-listing to
/// confirm a deletion wastes a step exactly like re-reading a write.
pub fn persists_after_success(name: &str, args: &Value) -> bool {
    match normalized(name).as_str() {
        "blueprint_upsertSchema"
        | "blueprint_upsertDraft"
        // `upsertEdge` is the same handler as `wireEdge` under its alias name.
        | "blueprint_wireEdge"
        | "blueprint_upsertEdge"
        | "workspace_write_file"
        | "workspace_patch_file"
        | "plan_upsert"
        | "goal_proposeEdit"
        | "blueprint_deleteSchema"
        | "blueprint_deleteDraft"
        | "plan_delete" => true,
        "workspace_generateCode" => args.get("dryRun").and_then(Value::as_bool) != Some(true),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn mutating_tool_names_keep_the_opencode_semantics() {
        for name in [
            "workspace.write_file",
            "workspace.patch_file",
            "workspace.scanProject",
            "terminal.run",
            "blueprint.upsertSchema",
            "blueprint.upsertDraft",
            "blueprint.upsertEdge",
            "blueprint.wireEdge",
            "blueprint.deleteSchema",
            "blueprint.deleteDraft",
            "goal.proposeEdit",
            "plan.upsert",
            "plan.delete",
            "bash",
            "write",
            "edit",
            "patch",
            "workspace.generateCode",
        ] {
            assert!(is_mutating_tool(name), "{name}");
        }
        // Host spellings normalize to the same entry.
        assert!(is_mutating_tool("fnscope_workspace_write_file"));
        assert!(is_mutating_tool("workspace_write_file"));
        assert!(is_mutating_tool("fnscope_blueprint_upsertSchema"));
        for name in [
            "workspace.read_file",
            "goal.get",
            "todo_write",
            "blueprint.listSchemas",
            "fnscope_workspace_read_file",
        ] {
            assert!(!is_mutating_tool(name), "{name}");
        }
        assert!(is_mutating_call(
            "workspace.generateCode",
            &json!({ "dryRun": false })
        ));
        assert!(is_mutating_call("workspace.generateCode", &json!({})));
        assert!(!is_mutating_call(
            "workspace.generateCode",
            &json!({ "dryRun": true })
        ));
        assert!(!is_mutating_call("workspace.read_file", &json!({})));
    }

    #[test]
    fn persists_covers_the_brief_mutating_set() {
        let empty = json!({});
        for name in [
            "blueprint.upsertSchema",
            "blueprint.upsertDraft",
            "blueprint.wireEdge",
            "blueprint.upsertEdge",
            "workspace.write_file",
            "workspace.patch_file",
            "plan.upsert",
            "goal.proposeEdit",
            "blueprint.deleteSchema",
            "blueprint.deleteDraft",
            "plan.delete",
        ] {
            assert!(persists_after_success(name, &empty), "{name}");
            assert!(is_mutating_tool(name), "{name} must also be mutating");
        }
        assert!(persists_after_success(
            "workspace.generateCode",
            &json!({ "dryRun": false })
        ));
        assert!(persists_after_success(
            "fnscope_workspace_generateCode",
            &empty
        ));
        assert!(!persists_after_success(
            "workspace.generateCode",
            &json!({ "dryRun": true })
        ));
        for name in [
            "workspace.read_file",
            "goal.get",
            "terminal.run",
            "workspace.scanProject",
        ] {
            assert!(!persists_after_success(name, &empty), "{name}");
        }
    }
}

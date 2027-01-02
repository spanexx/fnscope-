//! Terminal tool schemas split from the main catalog to keep both files small.

use super::catalog::{def, object};
use fnscope_agent::ToolSpec;
use serde_json::json;

/// Terminal verbs advertised to build and all non-plan catalogs.
pub(super) fn specs() -> Vec<ToolSpec> {
    vec![
        def(
            "terminal.run",
            "Run a shell command in a visible shared terminal; sessionId keeps cwd/env, background starts a long-running command and returns at once.",
            object(
                json!({
                    "command": { "type": "string" }, "sessionId": { "type": "string" },
                    "timeoutMs": { "type": "number" }, "background": { "type": "boolean" },
                    "cwd": { "type": "string" }
                }),
                &["command"],
            ),
        ),
        def(
            "terminal.send",
            "Send exact input to an existing terminal session.",
            object(
                json!({
                    "sessionId": { "type": "string" },
                    "input": { "type": "string" }
                }),
                &["sessionId", "input"],
            ),
        ),
        def(
            "terminal.read",
            "Read the tail of one terminal session.",
            object(
                json!({
                    "sessionId": { "type": "string" },
                    "lines": { "type": "number" }
                }),
                &["sessionId"],
            ),
        ),
        def(
            "terminal.open",
            "Open the terminal panel.",
            object(json!({}), &[]),
        ),
        def(
            "terminal.close",
            "Close one terminal session, killing its process tree and freeing a session slot.",
            object(
                json!({ "sessionId": { "type": "string" } }),
                &["sessionId"],
            ),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_specs_include_close_with_a_required_session_id() {
        let specs = specs();
        let close = specs
            .iter()
            .find(|spec| spec.name == "terminal.close")
            .expect("terminal.close spec");
        assert_eq!(close.parameters["required"], json!(["sessionId"]));
        assert!(crate::agent::catalog::is_mutating("terminal.close"));
    }
}

//! Validation and normalization for the browser-owned `ui.*` actions.
//!
//! Every `ui.*` call is dispatched through the UI bridge; normalization keeps
//! legacy spellings from reaching the browser action runner as unknown values.
//! Validating here turns an invalid view or block id into a repairable
//! `ActionFailed` row inside the turn instead of a silent bridge failure the
//! model never sees.

use crate::tools::ToolCall;
use serde_json::Value;

/// Canonical canvas view ids; the browser catalog accepts exactly these.
const VIEWS: &[&str] = &["story", "map", "split", "raw", "node"];
/// Block kinds the canvas can select or focus.
const BLOCK_KINDS: &[&str] = &["function", "schema", "draft"];
/// Drawers the action bus can open.
const DRAWERS: &[&str] = &["schema", "draft", "invoke", "assistant"];
/// Viewport capture targets.
const VIEWPORT_TARGETS: &[&str] = &["canvas", "drawer", "auto"];

/// Rewrites a legacy `ui.switchView` value onto the canonical view ids.
///
/// `goals`-era prompts used `graph`/`blueprint`; `blueprint` now means the Node
/// swimlane canvas, and older catalogue examples used `code`/`diff`. The action
/// runner only understands the canonical five.
pub(super) fn normalize_ui_call(call: &mut ToolCall) {
    if call.name != "ui.switchView" {
        return;
    }
    let Some(raw) = call.args.get("view").and_then(Value::as_str) else {
        return;
    };
    let lowered = raw.trim().to_ascii_lowercase();
    let canonical = match lowered.as_str() {
        "graph" => Some("map"),
        "blueprint" => Some("node"),
        "code" => Some("story"),
        "diff" => Some("split"),
        other if VIEWS.contains(&other) => Some(other),
        _ => None,
    };
    if let Some(view) = canonical {
        call.args["view"] = Value::String(view.to_owned());
    }
}

/// Returns a validation error for a malformed `ui.*` payload.
///
/// Unknown `ui.*` names are left to the action runner: only the fields with a
/// closed vocabulary are checked, so a future action does not need a controller
/// change just to pass through.
pub(super) fn validate_ui_call(call: &ToolCall) -> Result<(), String> {
    let arg = |key: &str| -> &str {
        call.args
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
    };
    match call.name.as_str() {
        "ui.switchView" => {
            let view = arg("view");
            if !VIEWS.contains(&view) {
                return Err(format!("field `view` must be one of {}", join(VIEWS)));
            }
        }
        "ui.selectBlock" | "ui.focusBlock" => {
            let kind = arg("kind");
            if !BLOCK_KINDS.contains(&kind) {
                return Err(format!("field `kind` must be one of {}", join(BLOCK_KINDS)));
            }
            if arg("id").is_empty() {
                return Err("field `id` must not be empty".to_owned());
            }
        }
        "ui.openDrawer" => {
            let drawer = arg("drawer");
            if !DRAWERS.contains(&drawer) {
                return Err(format!("field `drawer` must be one of {}", join(DRAWERS)));
            }
        }
        "ui.captureViewport" => {
            let target = arg("target");
            if !target.is_empty() && !VIEWPORT_TARGETS.contains(&target) {
                return Err(format!(
                    "field `target` must be one of {}",
                    join(VIEWPORT_TARGETS)
                ));
            }
        }
        "ui.toggleTerminal" => {
            if let Some(open) = call.args.get("open") {
                if !open.is_boolean() {
                    return Err("field `open` must be a boolean".to_owned());
                }
            }
        }
        _ => {}
    }
    Ok(())
}

/// `a, b or c` for error text.
fn join(values: &[&str]) -> String {
    match values {
        [] => String::new(),
        [only] => (*only).to_owned(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn call(name: &str, args: Value) -> ToolCall {
        ToolCall {
            id: "c".to_owned(),
            name: name.to_owned(),
            args,
        }
    }

    #[test]
    fn legacy_view_names_normalize_to_the_canonical_set() {
        let mut legacy = call("ui.switchView", json!({ "view": "blueprint" }));
        normalize_ui_call(&mut legacy);
        assert_eq!(legacy.args["view"], "node");
        let mut graph = call("ui.switchView", json!({ "view": "graph" }));
        normalize_ui_call(&mut graph);
        assert_eq!(graph.args["view"], "map");
        let mut code = call("ui.switchView", json!({ "view": "code" }));
        normalize_ui_call(&mut code);
        assert_eq!(code.args["view"], "story");
        let mut unknown = call("ui.switchView", json!({ "view": "wat" }));
        normalize_ui_call(&mut unknown);
        assert_eq!(unknown.args["view"], "wat");
    }

    #[test]
    fn an_invalid_view_is_a_validation_error() {
        let bad = call("ui.switchView", json!({ "view": "wat" }));
        assert!(validate_ui_call(&bad).is_err());
        let good = call("ui.switchView", json!({ "view": "map" }));
        assert!(validate_ui_call(&good).is_ok());
    }

    #[test]
    fn block_ids_and_kinds_are_closed_sets() {
        assert!(validate_ui_call(&call(
            "ui.selectBlock",
            json!({ "kind": "schema", "id": "Order" })
        ))
        .is_ok());
        assert!(validate_ui_call(&call(
            "ui.selectBlock",
            json!({ "kind": "schema", "id": "" })
        ))
        .is_err());
        assert!(validate_ui_call(&call(
            "ui.focusBlock",
            json!({ "kind": "widget", "id": "x" })
        ))
        .is_err());
    }

    #[test]
    fn drawer_and_viewport_vocabularies_are_checked() {
        assert!(validate_ui_call(&call("ui.openDrawer", json!({ "drawer": "assistant" }))).is_ok());
        assert!(validate_ui_call(&call("ui.openDrawer", json!({ "drawer": "x" }))).is_err());
        assert!(
            validate_ui_call(&call("ui.captureViewport", json!({ "target": "canvas" }))).is_ok()
        );
        assert!(validate_ui_call(&call("ui.captureViewport", json!({ "target": "sky" }))).is_err());
    }
}

//! `workspace.traceSymbol`: the cross-scope breadcrumb lookup.
//!
//! The graph only sees callers inside one root; this tool returns the export
//! chain, external call sites, indirect registrations and boundary flags.

use fnscope_agent::{Tool, ToolCall, ToolResult, ToolSpec};
use fnscope_model::SymbolTrace;
use fnscope_store::Store;
use serde_json::json;
use std::sync::Arc;

/// Reads the workspace-wide breadcrumb index for one symbol.
pub struct TraceSymbolTool {
    store: Arc<Store>,
}

impl TraceSymbolTool {
    /// Builds the tool over the shared store.
    pub fn new(store: Arc<Store>) -> Self {
        Self { store }
    }
}

impl Tool for TraceSymbolTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::object(
            "workspace.traceSymbol",
            "Trace a symbol across the workspace: export chain, external call sites, indirect registrations and untrusted boundaries.",
            &[("symbol", "string", true), ("file", "string", false)],
        )
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let symbol = call
            .args
            .get("symbol")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .trim();
        if symbol.is_empty() {
            return ToolResult::failed("symbol is required");
        }
        let file = call
            .args
            .get("file")
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let rows = match self.store.symbol_breadcrumbs(symbol, file) {
            Ok(rows) => rows,
            Err(error) => {
                return ToolResult::failed(format!("could not read breadcrumbs: {error}"))
            }
        };
        if rows.is_empty() {
            return ToolResult::failed(format!(
                "no breadcrumbs for {symbol}; scan the workspace first or check the spelling"
            ));
        }
        let trace = SymbolTrace::from_rows(symbol, rows);
        let exported = trace
            .definitions
            .iter()
            .any(|row| row.visibility == "exported");
        let summary = format!(
            "traced {symbol}: {} external, {} indirect{}{}",
            trace.external,
            trace.indirect,
            if exported { ", exported" } else { "" },
            if trace.untrusted {
                ", untrusted boundary"
            } else {
                ""
            }
        );
        ToolResult::done(
            summary,
            json!({
                "symbol": trace.symbol,
                "definitions": trace.definitions,
                "exports": trace.exports,
                "callers": trace.callers,
                "external": trace.external,
                "indirect": trace.indirect,
                "untrusted": trace.untrusted,
                "exported": exported,
            }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fnscope_model::SymbolBreadcrumb;
    use serde_json::json;

    fn row(kind: &str, caller: Option<(&str, usize)>) -> SymbolBreadcrumb {
        SymbolBreadcrumb {
            root: "/workspace".to_owned(),
            scope_id: "project-a".to_owned(),
            symbol: "validate".to_owned(),
            def_file: "src/lib.rs".to_owned(),
            def_line: 3,
            visibility: "exported".to_owned(),
            kind: kind.to_owned(),
            caller_file: caller.map(|(file, _)| file.to_owned()),
            caller_scope_id: caller.map(|_| "project-b".to_owned()),
            caller_root: caller.map(|_| "/workspace-b".to_owned()),
            caller_line: caller.map(|(_, line)| line),
            caller_name: caller.map(|_| "handle".to_owned()),
            caller_id: None,
            preview: caller.map(|_| "validate(input)".to_owned()),
            detail: None,
            untrusted_boundary: kind == "caller",
            boundary_kind: (kind == "caller").then(|| "http".to_owned()),
        }
    }

    #[test]
    fn trace_symbol_aggregates_exports_callers_and_boundaries() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("fnscope-trace-{stamp}"));
        std::fs::create_dir_all(&root).expect("root");
        let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
        store
            .replace_symbol_breadcrumbs(&[
                row("definition", None),
                row("export", None),
                row("caller", Some(("src/handler.rs", 42))),
                row("indirect", Some(("src/registry.rs", 7))),
            ])
            .expect("seed");
        let result = TraceSymbolTool::new(store).execute(&ToolCall {
            id: "c".to_owned(),
            name: "workspace.traceSymbol".to_owned(),
            args: json!({ "symbol": "validate" }),
        });
        assert!(result.ok, "{}", result.summary);
        assert_eq!(result.data["external"], 1);
        assert_eq!(result.data["indirect"], 1);
        assert_eq!(result.data["untrusted"], true);
        assert_eq!(result.data["callers"].as_array().map(Vec::len), Some(2));
        assert!(result.summary.contains("1 external"));
        let _ = std::fs::remove_dir_all(root);
    }
}

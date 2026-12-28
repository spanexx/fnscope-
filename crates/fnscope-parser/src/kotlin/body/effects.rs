use std::collections::BTreeSet;

use fnscope_model::{ErrorSpec, Purity, Step, StepKind};
use tree_sitter::{Node, Parser};

use crate::kotlin::kotlin_language;
use crate::types::{BodyAnalysis, DiscoveredFn};

use super::analysis::*;
use super::semantics::*;

/// Derive Kotlin purity, permissions, timeout and runtime from a function's text.
pub(super) fn classify_kotlin_effects(slice: &str) -> (Purity, Vec<String>, u64, String) {
    let lower = slice.to_ascii_lowercase();
    let mut permissions = BTreeSet::new();

    let console = lower.contains("println(") || lower.contains("print(");
    if console {
        permissions.insert("console:out".to_owned());
    }
    let filesystem = lower.contains("java.io")
        || lower.contains("file(")
        || lower.contains("files.")
        || lower.contains("fileinputstream");
    if filesystem {
        permissions.insert("fs".to_owned());
    }
    let network = lower.contains("urlconnection") || lower.contains("httpclient");
    if network {
        permissions.insert("net:outbound".to_owned());
    }
    for key in env_keys(slice) {
        permissions.insert(format!("secrets:read:{key}"));
    }

    let side_effect = !permissions.is_empty();
    let purity = if side_effect {
        Purity::SideEffect
    } else {
        Purity::Pure
    };
    // Budgets and runtime labels match the existing adapters' contract values.
    let timeout_ms = if !side_effect {
        150
    } else if network {
        5000
    } else {
        1000
    };
    let runtime = if side_effect {
        "node20".to_owned()
    } else {
        "universal".to_owned()
    };
    (
        purity,
        permissions.into_iter().collect(),
        timeout_ms,
        runtime,
    )
}

/// Uppercase environment keys read through `System.getenv("KEY")`.
pub(super) fn env_keys(text: &str) -> Vec<String> {
    let needle = "System.getenv(";
    let mut keys = Vec::new();
    let mut rest = text;
    while let Some(index) = rest.find(needle) {
        let after = &rest[index + needle.len()..];
        let end = after.find(')').unwrap_or(after.len());
        let key = after[..end]
            .trim()
            .trim_matches('"')
            .trim_matches('\'')
            .trim();
        if !key.is_empty()
            && key
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        {
            keys.push(key.to_owned());
        }
        rest = if end < after.len() {
            &after[end + 1..]
        } else {
            ""
        };
    }
    keys
}

// ---------------------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------------------

/// Descend through `-ng` wrapper/supertype nodes to the payload they contain.
pub(super) fn unwrap(node: Node<'_>) -> Node<'_> {
    let mut current = node;
    while WRAPPER_KINDS.contains(&current.kind()) {
        let child = children_vec(current)
            .into_iter()
            .find(|child| !matches!(child.kind(), "line_comment" | "block_comment"));
        match child {
            Some(child) => current = child,
            None => return current,
        }
    }
    current
}

/// Read a declaration name from its field, falling back to its first identifier child.
pub(super) fn declared_name(node: Node<'_>, source: &str) -> String {
    node.child_by_field_name("name")
        .or_else(|| node.child_by_field_name("type"))
        .map(|name| normalize_line(&node_text(name, source)))
        .filter(|name| !name.is_empty())
        .or_else(|| {
            let fallback = first_kind_text(node, "identifier", source);
            (!fallback.is_empty()).then_some(fallback)
        })
        .unwrap_or_default()
}

/// Named children of a node, collected so the walk cursor can be released.
pub(super) fn children_vec(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    let children: Vec<Node<'_>> = node.named_children(&mut cursor).collect();
    children
}

/// First named child of a given kind, if the node has one.
pub(super) fn first_kind<'tree>(node: Node<'tree>, kind: &str) -> Option<Node<'tree>> {
    let children = children_vec(node);
    let found = children.into_iter().find(|child| child.kind() == kind);
    found
}

/// Normalized text of the first named child of a given kind.
pub(super) fn first_kind_text(node: Node<'_>, kind: &str, source: &str) -> String {
    first_kind(node, kind)
        .map(|child| normalize_line(&node_text(child, source)))
        .unwrap_or_default()
}

/// Exact source text of a node, degrading to an empty string for invalid UTF-8.
pub(super) fn node_text(node: Node<'_>, source: &str) -> String {
    String::from_utf8_lossy(&source.as_bytes()[node.start_byte()..node.end_byte()]).into_owned()
}

/// Collapse every whitespace run into a single space and trim the result.
pub(super) fn normalize_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use crate::adapter::LanguageAdapter;
    use crate::kotlin::KotlinAdapter;
    use crate::types::FnKind;

    /// One function exposes call, branch, transform and return steps in order.
    #[test]
    fn analyzes_ordered_step_kinds() {
        let source = r#"fun evaluate(value: Int): Int {
    val doubled = value * 2
    if (doubled > 0) {
        return doubled
    }
    println(doubled)
    return 0
}
"#;
        let adapter = KotlinAdapter::new();
        let found = adapter.discover(source, "Evaluate.kt");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, FnKind::Declaration);
        let analysis = adapter.analyze(&found[0], source, &["helper".to_owned()]);
        let kinds: Vec<StepKind> = analysis.steps.iter().map(|step| step.kind).collect();
        assert_eq!(
            kinds,
            [
                StepKind::Transform,
                StepKind::Branch,
                StepKind::Call,
                StepKind::Return,
            ]
        );
        assert_eq!(analysis.steps[2].code, "println(doubled)");
        assert!(analysis.callee_names.contains(&"println".to_owned()));
    }

    /// A declaration with a call initializer is a Call step, not a Transform.
    #[test]
    fn declaration_with_call_initializer_is_a_call() {
        let source = "fun run(): String { val text = helper(\"x\"); return text }";
        let adapter = KotlinAdapter::new();
        let found = adapter.discover(source, "Run.kt");
        let analysis = adapter.analyze(&found[0], source, &["helper".to_owned()]);
        assert_eq!(analysis.steps[0].kind, StepKind::Call);
        assert_eq!(analysis.steps[0].calls_fn_id.as_deref(), Some("helper"));
        assert_eq!(analysis.callee_names, ["helper"]);
    }

    /// `throw X("CODE")` and `require("CODE")` produce de-duplicated error specs.
    #[test]
    fn extracts_throw_and_guard_errors() {
        let source = r#"fun check(input: Int): Int {
    require(input >= 0) { "INVALID_INPUT" }
    if (input == 0) {
        throw IllegalArgumentException("EMPTY_SENTENCE")
    }
    throw IllegalArgumentException("EMPTY_SENTENCE")
    return input
}
"#;
        let adapter = KotlinAdapter::new();
        let found = adapter.discover(source, "Check.kt");
        let analysis = adapter.analyze(&found[0], source, &[]);
        let codes: Vec<&str> = analysis
            .errors
            .iter()
            .map(|error| error.code.as_str())
            .collect();
        assert_eq!(codes, ["INVALID_INPUT", "EMPTY_SENTENCE"]);
        assert_eq!(analysis.errors[0].status, Some(422));
        assert_eq!(analysis.errors[1].status, Some(400));
        assert!(analysis.errors[0].when.contains("guard"));
    }

    /// Console, filesystem, network and secret reads map to contract permissions.
    #[test]
    fn classifies_side_effects_and_permissions() {
        let source = r#"fun report(): String {
    println("hello")
    val key = System.getenv("API_TOKEN")
    return key
}
"#;
        let adapter = KotlinAdapter::new();
        let found = adapter.discover(source, "Report.kt");
        let analysis = adapter.analyze(&found[0], source, &[]);
        assert_eq!(analysis.purity, Purity::SideEffect);
        assert_eq!(
            analysis.permissions,
            ["console:out", "secrets:read:API_TOKEN"]
        );
        assert_eq!(analysis.timeout_ms, 1000);
        assert_eq!(analysis.runtime, "node20");

        let network = "fun fetchData(): Unit { val c: java.net.URLConnection? = null }";
        let found = adapter.discover(network, "Net.kt");
        let analysis = adapter.analyze(&found[0], network, &[]);
        assert!(analysis.permissions.contains(&"net:outbound".to_owned()));
        assert_eq!(analysis.timeout_ms, 5000);
    }

    /// A pure function keeps the contract's default timeout and runtime labels.
    #[test]
    fn pure_function_keeps_contract_defaults() {
        let source = "fun identity(value: Int): Int = value";
        let adapter = KotlinAdapter::new();
        let found = adapter.discover(source, "Identity.kt");
        let analysis = adapter.analyze(&found[0], source, &[]);
        assert_eq!(analysis.purity, Purity::Pure);
        assert!(analysis.permissions.is_empty());
        assert_eq!(analysis.timeout_ms, 150);
        assert_eq!(analysis.runtime, "universal");
    }

    /// Repeated analysis of the same function returns identical facts.
    #[test]
    fn analysis_is_deterministic_on_repeat() {
        let source = r#"fun repeatable(value: Int): Int {
    val result = value + 1
    if (result > 2) {
        return result
    }
    return 0
}
"#;
        let adapter = KotlinAdapter::new();
        let found = adapter.discover(source, "Repeatable.kt");
        let first = adapter.analyze(&found[0], source, &[]);
        let second = adapter.analyze(&found[0], source, &[]);
        assert_eq!(first, second);
    }
}

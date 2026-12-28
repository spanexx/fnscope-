use std::collections::BTreeSet;

use fnscope_model::{ErrorSpec, Parameter, Purity, Step, StepKind};
use tree_sitter::{Node, Parser};

use crate::types::{BodyAnalysis, DiscoveredFn};

use super::analysis::*;
use super::semantics::*;

/// Derive Java purity, permissions, timeout and runtime from a function's text.
pub(super) fn classify_java_effects(slice: &str) -> (Purity, Vec<String>, u64, String) {
    let console = slice.contains("System.out.print") || slice.contains("System.err");
    let fs = slice.contains("java.nio.file") || slice.contains("Files.");
    let fs_write = fs
        && (slice.contains("Files.write")
            || slice.contains("Files.create")
            || slice.contains("Files.delete")
            || slice.contains("Files.copy")
            || slice.contains("Files.move")
            || slice.contains("Files.newOutputStream"));
    let network = slice.contains("java.net")
        || slice.contains("HttpClient")
        || slice.contains("HttpURLConnection")
        || slice.contains("java.net.Socket");
    let env_keys = extract_java_env_keys(slice);

    let mut permissions = BTreeSet::new();
    if console {
        permissions.insert("console:out".to_owned());
    }
    if fs {
        permissions.insert("fs:read".to_owned());
    }
    if fs_write {
        permissions.insert("fs:write".to_owned());
    }
    if network {
        permissions.insert("net:outbound".to_owned());
    }
    for key in &env_keys {
        permissions.insert(format!("secrets:read:{key}"));
    }

    let side_effect = !permissions.is_empty();
    let purity = if side_effect {
        Purity::SideEffect
    } else {
        Purity::Pure
    };
    let timeout_ms = if !side_effect {
        150
    } else if network {
        5000
    } else {
        1000
    };
    // Reuse the contract's runtime labels so core and the UI need no Java branch.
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

/// Environment variable names read through `System.getenv("KEY")`.
pub(super) fn extract_java_env_keys(slice: &str) -> Vec<String> {
    let needle = "System.getenv(";
    let mut keys = Vec::new();
    let mut offset = 0usize;
    while let Some(index) = slice[offset..].find(needle) {
        let start = offset + index + needle.len();
        let rest = &slice[start..];
        if !rest.starts_with('"') {
            offset = start;
            continue;
        }
        let after = &rest[1..];
        let end = match after.find('"') {
            Some(end) => end,
            None => break,
        };
        let key = &after[..end];
        if !key.is_empty() && !keys.contains(&key.to_owned()) {
            keys.push(key.to_owned());
        }
        offset = start + 1 + end + 1;
    }
    keys
}

// ---------------------------------------------------------------------------
// Text helpers
// ---------------------------------------------------------------------------

/// Source text of a node, degrading to an empty string for invalid UTF-8.
pub(super) fn node_text(node: Node<'_>, source: &str) -> String {
    node.utf8_text(source.as_bytes()).unwrap_or("").to_owned()
}

/// Collapse every whitespace run into a single space and trim the result.
pub(super) fn normalize_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Remove surrounding quotes from a Java string literal's source text.
pub(super) fn unquote(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        return trimmed[1..trimmed.len() - 1].to_owned();
    }
    trimmed.to_owned()
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use crate::java::discover::discover;
    use crate::types::FnKind;

    /// Call, branch, transform and return statements are ordered and classified.
    #[test]
    fn java_analyzes_call_branch_transform_return_steps() {
        let source = r#"
class Service {
    String normalize(String text) { return text.trim(); }
    String analyze(String text) {
        // Guard against empty input.
        if (text.isEmpty()) { return ""; }
        String cleaned = normalize(text);
        System.out.println(cleaned);
        int length = 1 + 2;
        return cleaned;
    }
}
"#;
        let found = discover(source, "Service.java");
        let analyze_fn = found
            .iter()
            .find(|item| item.name == "analyze")
            .expect("analyze must be discovered");
        assert_eq!(analyze_fn.kind, FnKind::Method);

        let analysis = analyze(analyze_fn, source, &["normalize".to_owned()]);
        let kinds: Vec<StepKind> = analysis.steps.iter().map(|step| step.kind).collect();
        // Spec section 4 step 3 and the locked schema example
        // `const tokens = tokenize(...)` => `call` govern the initializer call.
        // Only top-level statements count; the `return ""` inside the guard is
        // part of the branch step, not a separate step.
        assert_eq!(
            kinds,
            [
                StepKind::Branch,
                StepKind::Call,
                StepKind::Call,
                StepKind::Transform,
                StepKind::Return
            ]
        );
        assert_eq!(analysis.steps[0].title, "Guard against empty input.");
        assert!(analysis.steps[1]
            .code
            .starts_with("String cleaned = normalize(text)"));
        assert_eq!(analysis.steps[1].calls_fn_id.as_deref(), Some("normalize"));
        assert_eq!(analysis.steps[3].kind, StepKind::Transform);
        // The guard's `text.isEmpty()` is also a real method invocation, so it
        // precedes the initializer call in source order.
        assert_eq!(analysis.callee_names, ["isEmpty", "normalize", "println"]);
    }

    /// `throw new X("CODE")` produces deduplicated codes with status and `when`.
    #[test]
    fn java_extracts_throw_error_codes() {
        let source = r#"
class Check {
    String check(String text) {
        if (text.isEmpty()) { throw new IllegalArgumentException("EMPTY_TEXT"); }
        if (text.equals("x")) { throw new FunctionError("TOKEN_NOT_FOUND"); }
        if (text.equals("y")) { throw new FunctionError("TOKEN_NOT_FOUND"); }
        return text;
    }
}
"#;
        let found = discover(source, "Check.java");
        let analysis = analyze(&found[0], source, &[]);
        assert_eq!(analysis.errors.len(), 2);
        assert_eq!(analysis.errors[0].code, "EMPTY_TEXT");
        assert_eq!(analysis.errors[0].status, Some(400));
        // Spec section 4 step 4 keeps the enclosing `if (...)` text verbatim;
        // rust/python/typescript adapters report `when` the same way.
        assert_eq!(analysis.errors[0].when, "(text.isEmpty())");
        assert_eq!(analysis.errors[1].code, "TOKEN_NOT_FOUND");
        assert_eq!(analysis.errors[1].status, Some(422));
        assert!(analysis
            .steps
            .iter()
            .any(|step| step.kind == StepKind::Branch
                && step.output == "throws EMPTY_TEXT | continues"));
    }

    /// A top-level throw without an enclosing `if` uses a deterministic `when`.
    #[test]
    fn java_extracts_throw_without_guard() {
        let source = r#"class C { void fail() { throw new RuntimeException("BROKEN"); } }"#;
        let found = discover(source, "C.java");
        let analysis = analyze(&found[0], source, &[]);
        assert_eq!(analysis.errors.len(), 1);
        assert_eq!(analysis.errors[0].code, "BROKEN");
        assert_eq!(analysis.errors[0].status, Some(500));
        assert_eq!(analysis.errors[0].when, "explicit throw");
    }

    /// Console output is a side effect with the contract runtime and timeout.
    #[test]
    fn java_flags_system_out_as_console_side_effect() {
        let source = "class C { void report(String text) { System.out.println(text); } }";
        let found = discover(source, "C.java");
        let analysis = analyze(&found[0], source, &[]);
        assert_eq!(analysis.purity, Purity::SideEffect);
        assert!(analysis
            .permissions
            .iter()
            .any(|item| item == "console:out"));
        assert_eq!(analysis.timeout_ms, 1000);
        assert_eq!(analysis.runtime, "node20");
    }

    /// Filesystem, network and secret reads map to the documented permissions.
    #[test]
    fn java_maps_effects_to_permissions() {
        let source = r#"class C {
    String load() {
        String key = System.getenv("API_KEY");
        String body = Files.readString(Paths.get("data.txt"));
        HttpClient client = HttpClient.newHttpClient();
        return key + body + client;
    }
}
"#;
        let found = discover(source, "C.java");
        let analysis = analyze(&found[0], source, &[]);
        assert_eq!(analysis.purity, Purity::SideEffect);
        assert!(analysis
            .permissions
            .contains(&"secrets:read:API_KEY".to_owned()));
        assert!(analysis.permissions.contains(&"fs:read".to_owned()));
        assert!(analysis.permissions.contains(&"net:outbound".to_owned()));
        assert_eq!(analysis.timeout_ms, 5000);
    }

    /// Repeating an analysis on the same source produces byte-identical facts.
    #[test]
    fn java_analysis_is_deterministic_on_repeat() {
        let source = r#"
class C {
    int ping(int n) {
        if (n < 1) { return 0; }
        int out = n + 1;
        return out;
    }
}
"#;
        let found = discover(source, "C.java");
        let first = analyze(&found[0], source, &[]);
        let second = analyze(&found[0], source, &[]);
        assert_eq!(first, second);
        assert_eq!(first.steps.len(), 3);
        assert_eq!(first.steps[0].id, "step-1");
        assert_eq!(first.steps[2].id, "step-3");
    }

    /// A pure function keeps the contract's default timeout and runtime labels.
    #[test]
    fn java_pure_function_keeps_default_budget() {
        let source = "class C { int add(int a, int b) { return a + b; } }";
        let found = discover(source, "C.java");
        let analysis = analyze(&found[0], source, &[]);
        assert_eq!(analysis.purity, Purity::Pure);
        assert!(analysis.permissions.is_empty());
        assert_eq!(analysis.timeout_ms, 150);
        assert_eq!(analysis.runtime, "universal");
    }

    /// Interface method signatures have no body and therefore no steps.
    #[test]
    fn java_interface_signature_has_no_steps() {
        let source = "interface R { String read(int id); }";
        let found = discover(source, "R.java");
        let analysis = analyze(&found[0], source, &["read".to_owned()]);
        assert!(analysis.steps.is_empty());
        assert!(analysis.callee_names.is_empty());
        assert_eq!(analysis.purity, Purity::Pure);
    }
}

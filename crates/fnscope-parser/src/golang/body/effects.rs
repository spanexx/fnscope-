use std::collections::BTreeSet;

use fnscope_model::{ErrorSpec, Parameter, Purity, Step, StepKind};
use tree_sitter::{Node, Parser};

use crate::types::{BodyAnalysis, DiscoveredFn};

use super::analysis::*;
use super::semantics::*;

/// Derive Go purity, permissions, timeout and runtime from a function's text.
pub(super) fn classify_go_effects(slice: &str) -> (Purity, Vec<String>, u64, String) {
    let lower = slice.to_ascii_lowercase();
    let console = lower.contains("fmt.print") || lower.contains("log.");
    let write_fs = lower.contains("os.writefile")
        || lower.contains("os.create")
        || lower.contains("ioutil.writefile");
    let read_fs = lower.contains("os.open")
        || lower.contains("os.readfile")
        || lower.contains("ioutil.read")
        || (lower.contains("ioutil.") && !write_fs);
    let network = lower.contains("net/http")
        || lower.contains("http.get")
        || lower.contains("http.post")
        || lower.contains("http.head")
        || lower.contains("http.client")
        || lower.contains("http.newrequest");
    let env_keys = extract_go_env_keys(slice);

    let mut permissions = BTreeSet::new();
    if console {
        permissions.insert("console:out".to_owned());
    }
    if read_fs {
        permissions.insert("fs:read".to_owned());
    }
    if write_fs {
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
    // Reuse the contract's runtime labels so core and the UI need no Go branch.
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

/// Environment variable names read through `os.Getenv("KEY")`.
pub(super) fn extract_go_env_keys(slice: &str) -> Vec<String> {
    let mut keys = Vec::new();
    let needle = "os.Getenv(";
    let mut offset = 0usize;
    while let Some(index) = slice[offset..].find(needle) {
        let start = offset + index + needle.len();
        let rest = &slice[start..];
        let quote = match rest.chars().next() {
            Some(quote @ ('"' | '`')) => quote,
            _ => {
                offset = start;
                continue;
            }
        };
        let after = &rest[quote.len_utf8()..];
        let end = match after.find(quote) {
            Some(end) => end,
            None => break,
        };
        let key = &after[..end];
        if !key.is_empty() && !keys.contains(&key.to_owned()) {
            keys.push(key.to_owned());
        }
        offset = start + quote.len_utf8() + end + quote.len_utf8();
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

/// Remove surrounding quotes from a Go string literal's source text.
pub(super) fn unquote(text: &str) -> String {
    let trimmed = text.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && matches!(bytes[0], b'"' | b'`') && bytes[bytes.len() - 1] == bytes[0] {
        return trimmed[1..trimmed.len() - 1].to_owned();
    }
    trimmed.to_owned()
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use crate::golang::discover::discover;
    use crate::types::FnKind;

    /// Call, branch, transform and return statements are ordered and classified.
    #[test]
    fn go_analyzes_call_branch_transform_return_steps() {
        let source = r#"package p
func normalize(text string) string { return text }
func analyze(text string) string {
	// Guard against empty input.
	if text == "" {
		return ""
	}
	cleaned := normalize(text)
	fmt.Println(cleaned)
	return cleaned
}
"#;
        let found = discover(source, "p.go");
        let analyze_fn = found
            .iter()
            .find(|item| item.name == "analyze")
            .expect("analyze must be discovered");
        assert_eq!(analyze_fn.kind, FnKind::Declaration);

        let analysis = analyze_body(analyze_fn, source, &["normalize".to_owned()]);
        let kinds: Vec<StepKind> = analysis.steps.iter().map(|step| step.kind).collect();
        // Spec §4 step 3 and the locked schema example
        // `const tokens = tokenize(...)` => `call` govern the initializer call.
        // Only top-level statements count; the `return ""` inside the guard is
        // part of the branch step, not a separate step.
        assert_eq!(
            kinds,
            [
                StepKind::Branch,
                StepKind::Call,
                StepKind::Call,
                StepKind::Return
            ]
        );
        assert_eq!(analysis.steps[0].title, "Guard against empty input.");
        assert!(analysis.steps[1]
            .code
            .starts_with("cleaned := normalize(text)"));
        assert_eq!(analysis.steps[2].kind, StepKind::Call);
        assert_eq!(analysis.callee_names, ["normalize", "Println"]);
    }

    /// `panic` and `errors.New` produce deduplicated codes with status and `when`.
    #[test]
    fn go_extracts_panic_and_error_constructor_codes() {
        let source = r#"package p
import "errors"
func check(text string) string {
	if text == "" {
		panic("EMPTY_TEXT")
	}
	if text == "x" {
		return "", errors.New("EMPTY_TEXT")
	}
	return text
}
"#;
        let found = discover(source, "p.go");
        let analysis = analyze_body(&found[0], source, &[]);
        assert_eq!(analysis.errors.len(), 1);
        assert_eq!(analysis.errors[0].code, "EMPTY_TEXT");
        assert_eq!(analysis.errors[0].status, Some(400));
        assert_eq!(analysis.errors[0].when, "text == \"\"");
        assert!(analysis
            .steps
            .iter()
            .any(|step| step.kind == StepKind::Branch
                && step.output == "throws EMPTY_TEXT | continues"));
    }

    /// A propagated `err` is reported with a stable fallback code.
    #[test]
    fn go_extracts_propagated_error_return() {
        let source = "package p\nfunc load() (string, error) { value, err := read(); if err != nil { return \"\", err }; return value, nil }";
        let found = discover(source, "p.go");
        let analysis = analyze_body(&found[0], source, &[]);
        assert!(analysis.errors.iter().any(|error| error.code == "ERR"));
    }

    /// `go` and `defer` call statements are Call steps with raw callee names.
    #[test]
    fn go_classifies_go_and_defer_as_calls() {
        let source = "package p\nfunc work() { go run(); defer stop() }";
        let found = discover(source, "p.go");
        let analysis = analyze_body(&found[0], source, &["run".to_owned(), "stop".to_owned()]);
        assert_eq!(analysis.steps.len(), 2);
        assert_eq!(analysis.steps[0].kind, StepKind::Call);
        assert_eq!(analysis.steps[0].calls_fn_id.as_deref(), Some("run"));
        assert_eq!(analysis.steps[1].kind, StepKind::Call);
        assert_eq!(analysis.steps[1].calls_fn_id.as_deref(), Some("stop"));
    }

    /// `fmt.Println` is a console side effect with a contract runtime and timeout.
    #[test]
    fn go_flags_fmt_println_as_console_side_effect() {
        let source = "package p\nfunc report(text string) { fmt.Println(text) }";
        let found = discover(source, "p.go");
        let analysis = analyze_body(&found[0], source, &[]);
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
    fn go_maps_effects_to_permissions() {
        let source = r#"package p
import (
	"fmt"
	"os"
)
func read() string {
	value := os.Getenv("API_KEY")
	file, err := os.Open("data.txt")
	if err != nil { fmt.Println(err) }
	resp, err := http.Get("https://example.com")
	_, _ = file, resp
	return value
}
"#;
        let found = discover(source, "p.go");
        let analysis = analyze_body(&found[0], source, &[]);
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
    fn go_analysis_is_deterministic_on_repeat() {
        let source = r#"package p
func ping(n int) int {
	if n < 1 { return 0 }
	out := n + 1
	return out
}
"#;
        let found = discover(source, "p.go");
        let first = analyze_body(&found[0], source, &[]);
        let second = analyze_body(&found[0], source, &[]);
        assert_eq!(first, second);
        assert_eq!(first.steps.len(), 3);
        assert_eq!(first.steps[0].id, "step-1");
        assert_eq!(first.steps[2].id, "step-3");
    }

    /// A pure function keeps the contract's default timeout and runtime labels.
    #[test]
    fn go_pure_function_keeps_default_budget() {
        let source = "package p\nfunc add(a, b int) int { return a + b }";
        let found = discover(source, "p.go");
        let analysis = analyze_body(&found[0], source, &[]);
        assert_eq!(analysis.purity, Purity::Pure);
        assert!(analysis.permissions.is_empty());
        assert_eq!(analysis.timeout_ms, 150);
        assert_eq!(analysis.runtime, "universal");
    }

    /// Call the public entry point so the test exercises the shipped signature.
    fn analyze_body(found: &DiscoveredFn, source: &str, known_names: &[String]) -> BodyAnalysis {
        analyze(found, source, known_names)
    }
}

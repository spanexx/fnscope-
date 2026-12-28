use std::collections::BTreeSet;

use fnscope_model::{ErrorSpec, Purity, Step, StepKind};
use tree_sitter::{Node, Parser};

use crate::types::{BodyAnalysis, DiscoveredFn};

use super::analysis::*;
use super::semantics::*;

/// Every bare callee name below a node, in source order.
pub(super) fn collect_all_callees(node: Node<'_>, source: &str) -> Vec<String> {
    let mut calls = Vec::new();
    visit_calls(node, source, &mut calls);
    calls.into_iter().map(|(_, name)| name).collect()
}

/// Environment variable names read through `getenv("KEY")`.
pub(super) fn extract_env_keys(node: Node<'_>, source: &str) -> Vec<String> {
    let mut keys = Vec::new();
    visit_env_keys(node, source, &mut keys);
    keys
}

/// Recursive half of [`extract_env_keys`].
pub(super) fn visit_env_keys(node: Node<'_>, source: &str, out: &mut Vec<String>) {
    if node.kind() == "call_expression" {
        if let Some(function) = node.child_by_field_name("function") {
            if normalize_line(&node_text(function, source)).replace(' ', "") == "getenv" {
                if let Some(arguments) = node.child_by_field_name("arguments") {
                    let mut cursor = arguments.walk();
                    let first = arguments.named_children(&mut cursor).next();
                    if let Some(first) = first {
                        if first.kind() == "string_literal" {
                            let key = unquote(&node_text(first, source));
                            if !key.is_empty() && !out.contains(&key) {
                                out.push(key);
                            }
                        }
                    }
                }
            }
        }
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        visit_env_keys(child, source, out);
    }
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

/// Remove surrounding quotes from a C string literal's source text.
pub(super) fn unquote(text: &str) -> String {
    let trimmed = text.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[0] == b'"' && bytes[bytes.len() - 1] == b'"' {
        return trimmed[1..trimmed.len() - 1].to_owned();
    }
    trimmed.to_owned()
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use crate::adapter::LanguageAdapter;
    use crate::c_lang::discover::discover;
    use crate::c_lang::CAdapter;

    /// Call, branch, transform and return statements are ordered and classified.
    #[test]
    fn c_analyzes_call_branch_transform_return_steps() {
        let source = r#"
int compute(const char *text) { return 0; }
int analyze(const char *text) {
  // Guard against empty input.
  if (text == NULL) {
    return -1;
  }
  int len = compute(text);
  printf("%d\n", len);
  return len;
}
"#;
        let found = discover(source, "analyze.c");
        let analyze_fn = found
            .iter()
            .find(|item| item.name == "analyze")
            .expect("analyze must be discovered");
        let analysis = CAdapter::new().analyze(analyze_fn, source, &["compute".to_owned()]);
        let kinds: Vec<StepKind> = analysis.steps.iter().map(|step| step.kind).collect();
        // Spec §4 step 3: a declaration with a call initializer is a Call step.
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
            .starts_with("int len = compute(text);"));
        assert_eq!(analysis.steps[1].calls_fn_id.as_deref(), Some("compute"));
        assert_eq!(analysis.callee_names, ["compute", "printf"]);
    }

    /// `fprintf(stderr, ...)`, guarded error returns and `assert` produce codes.
    #[test]
    fn c_detects_fprintf_guard_error_and_assert() {
        let source = r#"
#include <assert.h>
int check(const char *text) {
  if (text == NULL) {
    fprintf(stderr, "EMPTY_TEXT");
    return NULL;
  }
  assert(text != NULL);
  return 0;
}
"#;
        let found = discover(source, "check.c");
        assert_eq!(found.len(), 1);
        let analysis = CAdapter::new().analyze(&found[0], source, &[]);
        let codes: Vec<&str> = analysis
            .errors
            .iter()
            .map(|error| error.code.as_str())
            .collect();
        assert_eq!(codes, ["EMPTY_TEXT", "NULL", "ASSERT"]);
        assert_eq!(analysis.errors[0].status, Some(400));
        assert!(analysis.errors[0].when.contains("text == NULL"));
        assert_eq!(analysis.errors[2].when, "assertion failed");
        assert!(analysis
            .steps
            .iter()
            .any(|step| step.kind == StepKind::Branch
                && step.output == "throws EMPTY_TEXT | continues"));
    }

    /// Console, filesystem, network and secret markers map to permissions.
    #[test]
    fn c_flags_console_fs_net_and_secret_effects() {
        let source = r#"
void work(void) {
  const char *key = getenv("API_KEY");
  printf("%s\n", key);
  FILE *fp = fopen("data.txt", "r");
  fread(key, 1, 1, fp);
  fwrite(key, 1, 1, fp);
  remove("data.txt");
  int fd = socket(1, 1, 0);
  connect(fd, 0, 0);
  curl_easy_perform(0);
}
"#;
        let found = discover(source, "work.c");
        assert_eq!(found.len(), 1);
        let analysis = CAdapter::new().analyze(&found[0], source, &[]);
        assert_eq!(analysis.purity, Purity::SideEffect);
        for permission in [
            "console:out",
            "fs:read",
            "fs:write",
            "net:outbound",
            "secrets:read:API_KEY",
        ] {
            assert!(
                analysis.permissions.contains(&permission.to_owned()),
                "missing permission {permission}"
            );
        }
        assert_eq!(analysis.timeout_ms, 5000);
        assert_eq!(analysis.runtime, "node20");
    }

    /// Repeating an analysis on the same source produces byte-identical facts.
    #[test]
    fn c_analysis_is_deterministic_on_repeat() {
        let source = r#"
int ping(int n) {
  if (n < 1) { return -1; }
  int out = n + 1;
  return out;
}
"#;
        let found = discover(source, "ping.c");
        let adapter = CAdapter::new();
        let first = adapter.analyze(&found[0], source, &[]);
        let second = adapter.analyze(&found[0], source, &[]);
        assert_eq!(first, second);
        assert_eq!(first.steps.len(), 3);
        assert_eq!(first.steps[0].id, "step-1");
        assert_eq!(first.steps[2].id, "step-3");
    }

    /// A pure function keeps the contract's default timeout and runtime labels.
    #[test]
    fn c_pure_function_keeps_default_budget() {
        let source = "int add(int a, int b) { return a + b; }";
        let found = discover(source, "add.c");
        let analysis = CAdapter::new().analyze(&found[0], source, &[]);
        assert_eq!(analysis.purity, Purity::Pure);
        assert!(analysis.permissions.is_empty());
        assert_eq!(analysis.timeout_ms, 150);
        assert_eq!(analysis.runtime, "universal");
    }
}

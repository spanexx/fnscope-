use std::collections::BTreeSet;

use fnscope_model::{ErrorSpec, Parameter, Purity, Step, StepKind};
use tree_sitter::Node;

use super::super::discover::{
    declarator_identity, find_function_declarator, node_text, normalize_line, parse_tree, unquote,
};
use crate::types::{BodyAnalysis, DiscoveredFn};

use super::analysis::*;
use super::semantics::*;

/// Environment variable names read through `std::getenv("KEY")` or `getenv("KEY")`.
pub(super) fn extract_env_keys(slice: &str) -> Vec<String> {
    let mut keys = Vec::new();
    for needle in ["std::getenv(\"", "getenv(\""] {
        let mut offset = 0usize;
        while let Some(index) = slice[offset..].find(needle) {
            let start = offset + index + needle.len();
            if let Some(end) = slice[start..].find('"') {
                let key = &slice[start..start + end];
                if !key.is_empty() && !keys.contains(&key.to_owned()) {
                    keys.push(key.to_owned());
                }
                offset = start + end + 1;
            } else {
                break;
            }
        }
    }
    keys
}

// ---------------------------------------------------------------------------
// Text helpers
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::super::*;
    use crate::cpp::discover::discover;

    /// Call, branch, transform-like declaration and return steps are ordered.
    #[test]
    fn cpp_analyzes_call_branch_stream_and_return_steps() {
        let source = r#"int normalize(int n) { return n + 1; }
int analyze(int n) {
  // Guard input.
  if (n < 0) {
    return 0;
  }
  int cleaned = normalize(n);
  std::cout << cleaned;
  return cleaned;
}
"#;
        let found = discover(source, "p.cpp");
        let analyze_fn = found
            .iter()
            .find(|item| item.name == "analyze")
            .expect("analyze must be discovered");
        let analysis = analyze_body(analyze_fn, source, &["normalize".to_owned()]);
        let kinds: Vec<StepKind> = analysis.steps.iter().map(|step| step.kind).collect();
        assert_eq!(
            kinds,
            [
                StepKind::Branch,
                StepKind::Call,
                StepKind::Call,
                StepKind::Return
            ]
        );
        assert_eq!(analysis.steps[0].title, "Guard input.");
        assert!(analysis.steps[1]
            .code
            .starts_with("int cleaned = normalize(n);"));
        assert_eq!(analysis.steps[1].calls_fn_id.as_deref(), Some("normalize"));
        assert_eq!(analysis.callee_names, ["normalize", "cout"]);
        assert_eq!(analysis.steps[3].output, "int");
    }

    /// A thrown string literal becomes a deduplicated code with status and `when`.
    #[test]
    fn cpp_extracts_throw_codes_with_status_and_when() {
        let source = r#"int check(int n) {
  if (n < 0) {
    throw std::runtime_error("NEGATIVE_INPUT");
  }
  if (n == 0) {
    throw MyError("NEGATIVE_INPUT");
  }
  return n;
}
"#;
        let found = discover(source, "p.cpp");
        let analysis = analyze_body(&found[0], source, &[]);
        assert_eq!(analysis.errors.len(), 1);
        assert_eq!(analysis.errors[0].code, "NEGATIVE_INPUT");
        assert_eq!(analysis.errors[0].status, Some(400));
        assert_eq!(analysis.errors[0].when, "n < 0");
        assert!(analysis.steps.iter().any(|step| {
            step.kind == StepKind::Branch && step.output == "throws NEGATIVE_INPUT | continues"
        }));
    }

    /// `std::cout <<` and `printf` map to console output and a side-effect budget.
    #[test]
    fn cpp_flags_console_writes_as_side_effects() {
        let source = "void report(int n) { std::cout << n; printf(\"done\"); }";
        let found = discover(source, "p.cpp");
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
    fn cpp_maps_fs_net_and_secret_effects() {
        let source = r#"int effects() {
  const char* k = std::getenv("API_KEY");
  std::fstream f("x");
  FILE* fp = fopen("x", "w");
  curl_easy_perform(NULL);
  socket(1, 2, 3);
  return 0;
}
"#;
        let found = discover(source, "p.cpp");
        let analysis = analyze_body(&found[0], source, &[]);
        assert_eq!(analysis.purity, Purity::SideEffect);
        assert!(analysis
            .permissions
            .contains(&"secrets:read:API_KEY".to_owned()));
        assert!(analysis.permissions.contains(&"fs:read".to_owned()));
        assert!(analysis.permissions.contains(&"fs:write".to_owned()));
        assert!(analysis.permissions.contains(&"net:outbound".to_owned()));
        assert_eq!(analysis.timeout_ms, 5000);
    }

    /// A bare throw statement is a Call step and still yields an error fact.
    #[test]
    fn cpp_classifies_throw_as_call_step() {
        let source = "void fail() { throw MyError(\"BAD\"); }";
        let found = discover(source, "p.cpp");
        let analysis = analyze_body(&found[0], source, &[]);
        assert_eq!(analysis.steps.len(), 1);
        assert_eq!(analysis.steps[0].kind, StepKind::Call);
        assert_eq!(analysis.callee_names, ["MyError"]);
        assert_eq!(analysis.errors[0].code, "BAD");
        assert_eq!(analysis.errors[0].when, "explicit throw");
    }

    /// Repeating an analysis on the same source produces byte-identical facts.
    #[test]
    fn cpp_analysis_is_deterministic_on_repeat() {
        let source = r#"int ping(int n) {
  if (n < 1) { return 0; }
  int out = n + 1;
  return out;
}
"#;
        let found = discover(source, "p.cpp");
        let first = analyze_body(&found[0], source, &[]);
        let second = analyze_body(&found[0], source, &[]);
        assert_eq!(first, second);
        assert_eq!(first.steps.len(), 3);
        assert_eq!(first.steps[0].id, "step-1");
        assert_eq!(first.steps[2].id, "step-3");
    }

    /// A pure function keeps the contract's default timeout and runtime labels.
    #[test]
    fn cpp_pure_function_keeps_default_budget() {
        let source = "int add(int a, int b) { return a + b; }";
        let found = discover(source, "p.cpp");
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

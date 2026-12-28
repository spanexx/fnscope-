use fnscope_agent::{Diagnostics, DiagnosticsReport, ToolCall};
use fnscope_store::Store;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use super::core::*;

/// PATH plus the usual per-user binary directories, so a detached server can
/// still find cargo, npx and python without a login shell.
pub(super) fn search_path() -> std::ffi::OsString {
    let mut dirs: Vec<std::path::PathBuf> = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect())
        .unwrap_or_default();
    if let Some(home) = std::env::var_os("HOME") {
        let home = std::path::PathBuf::from(home);
        dirs.push(home.join(".cargo/bin"));
        dirs.push(home.join(".local/bin"));
    }
    std::env::join_paths(dirs).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use fnscope_model::{ProjectBlueprint, SymbolBreadcrumb};
    use serde_json::json;

    fn project(language: &str) -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("fnscope-diag-{stamp}"));
        std::fs::create_dir_all(root.join("src")).expect("src");
        let store = Store::open(root.join("fnscope.db")).expect("store");
        store
            .create_project(
                &root,
                &ProjectBlueprint {
                    name: "demo".to_owned(),
                    language: language.to_owned(),
                    framework: None,
                    database: None,
                    notes: None,
                },
            )
            .expect("project");
        root
    }

    fn hook(root: &Path) -> CommandDiagnostics {
        let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
        CommandDiagnostics::new(root, store)
    }

    fn write_call(path: &str) -> ToolCall {
        ToolCall {
            id: "c".to_owned(),
            name: "workspace.write_file".to_owned(),
            args: json!({ "path": path, "content": "" }),
        }
    }

    #[test]
    fn a_python_syntax_error_returns_real_py_compile_lines() {
        let root = project("Python");
        std::fs::write(root.join("src/bad.py"), "def broken(:\n    pass\n").expect("file");
        let report = hook(&root)
            .after_mutation(&write_call("src/bad.py"), &json!({ "path": "src/bad.py" }))
            .expect("diagnostics");
        assert!(!report.ok, "syntax error must fail: {report:?}");
        assert!(
            report.errors.iter().any(|line| line.contains("SyntaxError")
                || line.contains("invalid syntax")
                || line.contains("py_compile")),
            "{:?}",
            report.errors
        );
        assert!(!report.errors.is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_valid_python_file_passes_and_never_reports_errors() {
        let root = project("Python");
        std::fs::write(root.join("src/good.py"), "def health():\n    return 'ok'\n").expect("file");
        let report = hook(&root)
            .after_mutation(
                &write_call("src/good.py"),
                &json!({ "path": "src/good.py" }),
            )
            .expect("diagnostics");
        assert!(report.ok, "{report:?}");
        assert!(report.errors.is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_rust_type_error_returns_real_file_line_diagnostics() {
        let root = project("Rust");
        std::fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"diag-demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        )
        .expect("cargo");
        std::fs::write(
            root.join("src/lib.rs"),
            "pub fn broken() -> i32 {\n    \"not a number\"\n}\n",
        )
        .expect("file");
        let report = hook(&root)
            .after_mutation(&write_call("src/lib.rs"), &json!({ "path": "src/lib.rs" }))
            .expect("diagnostics");
        assert!(!report.ok, "{report:?}");
        assert!(
            report
                .errors
                .iter()
                .any(|line| line.contains("src/lib.rs") && line.contains("error")),
            "{:?}",
            report.errors
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn impact_check_lists_external_callers_and_tests() {
        let root = project("Rust");
        let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
        let row = |kind: &str, caller: Option<&str>| SymbolBreadcrumb {
            root: root.to_string_lossy().into_owned(),
            scope_id: "scope".to_owned(),
            symbol: "validate".to_owned(),
            def_file: "src/lib.rs".to_owned(),
            def_line: 1,
            visibility: "exported".to_owned(),
            kind: kind.to_owned(),
            caller_file: caller.map(str::to_owned),
            caller_scope_id: caller.map(|_| "scope".to_owned()),
            caller_root: caller.map(|_| root.to_string_lossy().into_owned()),
            caller_line: caller.map(|_| 4),
            caller_name: caller.map(|_| "handler".to_owned()),
            caller_id: caller.map(|_| "handler".to_owned()),
            preview: None,
            detail: None,
            untrusted_boundary: false,
            boundary_kind: None,
        };
        store
            .replace_symbol_breadcrumbs(&[
                row("definition", None),
                row("caller", Some("src/handler.rs")),
                row("test", Some("tests/validate.rs")),
            ])
            .expect("breadcrumbs");
        let hook = CommandDiagnostics::new(root.clone(), store);
        let checked = hook.impact_checked(&["src/lib.rs".to_owned()]);
        assert_eq!(
            checked,
            vec![
                "src/handler.rs".to_owned(),
                "tests/validate.rs [test]".to_owned()
            ]
        );
        let _ = std::fs::remove_dir_all(root);
    }
}

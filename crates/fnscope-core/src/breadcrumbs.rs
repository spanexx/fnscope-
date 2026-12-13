//! Workspace-wide symbol breadcrumbs.
//!
//! Scans resolve call edges inside one root, so an exported function called from
//! another crate or file looks like `0 callers`. This pass indexes the cheap
//! pointers the scanner cannot see: exports and re-exports, out-of-scope call
//! sites, indirect registrations/tests, and untrusted-boundary reachability.

use fnscope_model::{BreadcrumbInput, FnRecord, SymbolBreadcrumb};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Files larger than this are ignored by the linker.
const MAX_FILE_BYTES: u64 = 512 * 1024;
/// Cap per symbol and kind keeps the tool payload compact.
const MAX_EXPORTS: usize = 12;
const MAX_CALLERS: usize = 40;
const MAX_INDIRECT: usize = 24;
/// Preview text is a single trimmed line.
const MAX_PREVIEW_CHARS: usize = 160;
/// Directories that never carry workspace symbols.
const SKIP_DIRS: [&str; 12] = [
    ".git",
    ".fnscope",
    "node_modules",
    "target",
    "dist",
    "build",
    "out",
    "__pycache__",
    ".venv",
    "venv",
    ".next",
    ".turbo",
];
/// Source extensions the linker understands.
const EXTENSIONS: [&str; 8] = ["rs", "ts", "tsx", "js", "jsx", "py", "go", "java"];

/// A file read once and shared by every symbol lookup.
struct SourceFile {
    root: String,
    scope_id: String,
    relative: String,
    lines: Vec<String>,
    extension: String,
    is_test: bool,
}

/// A definition discovered in one graph.
struct Definition {
    root: String,
    scope_id: String,
    file: String,
    line: usize,
    visibility: String,
    extension: String,
}

/// Builds every breadcrumb row for the given roots.
pub fn link_breadcrumbs(inputs: &[BreadcrumbInput]) -> Vec<SymbolBreadcrumb> {
    let mut files: Vec<SourceFile> = Vec::new();
    let mut definitions: BTreeMap<String, Vec<Definition>> = BTreeMap::new();
    let mut functions: BTreeMap<(String, String), Vec<&FnRecord>> = BTreeMap::new();

    for input in inputs {
        let root = PathBuf::from(&input.root);
        for function in &input.graph.functions {
            functions
                .entry((input.root.clone(), function.file_path.clone()))
                .or_default()
                .push(function);
        }
        walk(&root, &root, 0, &mut files, 4_000);
    }
    for file in &mut files {
        if let Some(input) = inputs
            .iter()
            .find(|input| input.root.replace('\\', "/") == file.root)
        {
            file.scope_id = input.scope_id.clone();
        }
    }
    for list in functions.values_mut() {
        list.sort_by_key(|function| function.line);
    }

    for file in &files {
        let all_names = python_all(&file.lines, &file.extension);
        for function in inputs
            .iter()
            .filter(|input| input.root == file.root)
            .flat_map(|input| input.graph.functions.iter())
            .filter(|function| function.file_path == file.relative)
        {
            let visibility = visibility(file, function, &all_names);
            definitions
                .entry(function.name.clone())
                .or_default()
                .push(Definition {
                    root: file.root.clone(),
                    scope_id: file.scope_id.clone(),
                    file: file.relative.clone(),
                    line: function.line,
                    visibility: visibility.to_owned(),
                    extension: file.extension.clone(),
                });
        }
    }

    let mut rows: Vec<SymbolBreadcrumb> = Vec::new();
    for (symbol, defs) in &definitions {
        for definition in defs {
            rows.push(SymbolBreadcrumb {
                root: definition.root.clone(),
                scope_id: definition.scope_id.clone(),
                symbol: symbol.clone(),
                def_file: definition.file.clone(),
                def_line: definition.line,
                visibility: definition.visibility.clone(),
                kind: "definition".to_owned(),
                caller_file: None,
                caller_scope_id: None,
                caller_root: None,
                caller_line: None,
                caller_name: None,
                caller_id: None,
                preview: None,
                detail: None,
                untrusted_boundary: false,
                boundary_kind: None,
            });
            if definition.visibility == "exported" {
                let detail = if definition.extension == "py" {
                    "listed in __all__"
                } else {
                    "exported declaration"
                };
                rows.push(export_row(symbol, definition, &definition.file, detail));
            }
        }
    }

    // Re-export chains: `pub use`, `export { x } from`, and Python `__all__`.
    for file in &files {
        for line in &file.lines {
            for symbol in reexported_names(line, &file.extension) {
                if !definitions.contains_key(&symbol.name) {
                    continue;
                }
                for definition in definitions.get(&symbol.name).into_iter().flatten() {
                    if definition.file == file.relative && definition.root == file.root {
                        continue;
                    }
                    rows.push(export_row(
                        &symbol.name,
                        definition,
                        &file.relative,
                        &format!("re-exported via {}", symbol.via),
                    ));
                }
            }
        }
    }

    // Call sites, registrations, tests and boundary reachability.
    let mut counts: BTreeMap<(String, String), usize> = BTreeMap::new();
    for file in &files {
        for (index, line) in file.lines.iter().enumerate() {
            let line_no = index + 1;
            if line.trim().is_empty() || line.trim_start().starts_with("//") {
                continue;
            }
            // Tokenize once per line instead of testing every known symbol;
            // the workspace index can hold thousands of functions.
            let mut names: BTreeSet<&str> = BTreeSet::new();
            for token in line.split(|value: char| !is_ident(value)) {
                if token.len() >= 3 && definitions.contains_key(token) {
                    names.insert(token);
                }
            }
            for symbol in names {
                let Some(defs) = definitions.get(symbol) else {
                    continue;
                };
                // A name defined many times (`new`, `get`, `run`) is ambiguous;
                // indexing it would attach every call site to every definition.
                if defs.len() > 4 {
                    continue;
                }
                if is_import_or_export_line(line) {
                    continue;
                }
                let caller = enclosing(
                    functions.get(&(file.root.clone(), file.relative.clone())),
                    line_no,
                );
                let kind = classify(line, file);
                let boundary = boundary_for(line, file, caller);
                let cap = if kind == "caller" {
                    MAX_CALLERS
                } else {
                    MAX_INDIRECT
                };
                for definition in defs {
                    // A recursive call inside the definition itself is not an
                    // external caller; the call-site rows below still include it.
                    if caller.is_some_and(|caller| {
                        caller.file_path == definition.file && caller.line == definition.line
                    }) {
                        continue;
                    }
                    let count = counts
                        .entry((symbol.to_owned(), kind.to_owned()))
                        .or_insert(0);
                    if *count >= cap {
                        break;
                    }
                    *count += 1;
                    rows.push(SymbolBreadcrumb {
                        root: definition.root.clone(),
                        scope_id: definition.scope_id.clone(),
                        symbol: symbol.to_owned(),
                        def_file: definition.file.clone(),
                        def_line: definition.line,
                        visibility: definition.visibility.clone(),
                        kind: kind.to_owned(),
                        caller_file: Some(file.relative.clone()),
                        caller_scope_id: Some(file.scope_id.clone()),
                        caller_root: Some(file.root.clone()),
                        caller_line: Some(line_no),
                        caller_name: caller.map(|caller| caller.name.clone()),
                        caller_id: caller.map(|caller| caller.id.clone()),
                        preview: Some(clip(line.trim())),
                        detail: indirect_detail(line, kind),
                        untrusted_boundary: boundary.is_some(),
                        boundary_kind: boundary.map(str::to_owned),
                    });
                }
            }
        }
    }

    cap_rows(&mut rows);
    rows.sort_by(|left, right| {
        (
            &left.symbol,
            &left.kind,
            &left.caller_root,
            &left.caller_file,
            left.caller_line,
        )
            .cmp(&(
                &right.symbol,
                &right.kind,
                &right.caller_root,
                &right.caller_file,
                right.caller_line,
            ))
    });
    rows.dedup_by(|left, right| {
        left.symbol == right.symbol
            && left.kind == right.kind
            && left.caller_root == right.caller_root
            && left.caller_file == right.caller_file
            && left.caller_line == right.caller_line
            && left.detail == right.detail
    });
    rows
}

fn export_row(symbol: &str, definition: &Definition, via: &str, detail: &str) -> SymbolBreadcrumb {
    SymbolBreadcrumb {
        root: definition.root.clone(),
        scope_id: definition.scope_id.clone(),
        symbol: symbol.to_owned(),
        def_file: definition.file.clone(),
        def_line: definition.line,
        visibility: definition.visibility.clone(),
        kind: "export".to_owned(),
        caller_file: Some(via.to_owned()),
        caller_scope_id: None,
        caller_root: None,
        caller_line: None,
        caller_name: None,
        caller_id: None,
        preview: None,
        detail: Some(detail.to_owned()),
        untrusted_boundary: false,
        boundary_kind: None,
    }
}

/// Reads a file once; the graph only contributes definitions.
fn walk(root: &Path, dir: &Path, depth: usize, out: &mut Vec<SourceFile>, budget: usize) {
    if depth > 8 || out.len() >= budget {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .collect();
    paths.sort();
    for path in paths {
        if out.len() >= budget {
            return;
        }
        let name = path
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("");
        if path.is_dir() {
            if SKIP_DIRS.contains(&name) || name.starts_with('.') {
                continue;
            }
            walk(root, &path, depth + 1, out, budget);
            continue;
        }
        let extension = path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !EXTENSIONS.contains(&extension.as_str()) {
            continue;
        }
        let Ok(metadata) = std::fs::metadata(&path) else {
            continue;
        };
        if metadata.len() > MAX_FILE_BYTES {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(relative) = path.strip_prefix(root) else {
            continue;
        };
        let relative = relative.to_string_lossy().replace('\\', "/");
        let root_string = root.to_string_lossy().replace('\\', "/");
        out.push(SourceFile {
            root: root_string,
            scope_id: String::new(),
            is_test: is_test_file(&relative),
            relative,
            lines: text.lines().map(str::to_owned).collect(),
            extension,
        });
    }
}

fn visibility(file: &SourceFile, function: &FnRecord, all_names: &[String]) -> &'static str {
    let line = file
        .lines
        .get(function.line.saturating_sub(1))
        .map(|line| line.trim())
        .unwrap_or("");
    match file.extension.as_str() {
        "rs" => {
            if line.starts_with("pub(") {
                "internal"
            } else if line.starts_with("pub ") {
                "exported"
            } else {
                "private"
            }
        }
        "ts" | "tsx" | "js" | "jsx" => {
            if line.contains("export ")
                || file.lines.iter().any(|line| {
                    line.trim_start().starts_with("export")
                        && line.contains(&function.name)
                        && line.contains('{')
                })
            {
                "exported"
            } else {
                "internal"
            }
        }
        "py" => {
            if all_names.iter().any(|name| name == &function.name) {
                "exported"
            } else {
                "internal"
            }
        }
        _ => "internal",
    }
}

/// Parses a Python `__all__` list (single or multi line).
fn python_all(lines: &[String], extension: &str) -> Vec<String> {
    if extension != "py" {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut in_all = false;
    for line in lines {
        let trimmed = line.trim();
        if !in_all {
            if !trimmed.starts_with("__all__") {
                continue;
            }
            in_all = true;
        }
        for chunk in trimmed.split('"').skip(1).step_by(2) {
            let name = chunk.trim_matches(|c: char| c == ',' || c.is_whitespace());
            if !name.is_empty() {
                out.push(name.to_owned());
            }
        }
        for chunk in trimmed.split('\'').skip(1).step_by(2) {
            let name = chunk.trim_matches(|c: char| c == ',' || c.is_whitespace());
            if !name.is_empty() {
                out.push(name.to_owned());
            }
        }
        if trimmed.contains(']') {
            break;
        }
    }
    out
}

struct Reexport {
    name: String,
    via: String,
}

fn reexported_names(line: &str, extension: &str) -> Vec<Reexport> {
    let trimmed = line.trim();
    let mut out = Vec::new();
    match extension {
        "rs" => {
            if !trimmed.starts_with("pub use ") {
                return out;
            }
            let target = trimmed.trim_start_matches("pub use ").trim_end_matches(';');
            let name = target
                .rsplit("::")
                .next()
                .unwrap_or(target)
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim();
            if !name.is_empty() && name != "*" && name != "{" {
                out.push(Reexport {
                    name: name.to_owned(),
                    via: format!("pub use {target}"),
                });
            }
        }
        "ts" | "tsx" | "js" | "jsx" => {
            if let Some(rest) = trimmed.strip_prefix("export {") {
                let names = rest.split('}').next().unwrap_or(rest);
                for part in names.split(',') {
                    let name = part.split_whitespace().next().unwrap_or("").trim();
                    if !name.is_empty() {
                        out.push(Reexport {
                            name: name.to_owned(),
                            via: format!("export {{ {name} }}"),
                        });
                    }
                }
            }
        }
        _ => {}
    }
    out
}

fn is_ident(value: char) -> bool {
    value.is_ascii_alphanumeric() || value == '_'
}

fn is_import_or_export_line(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed.starts_with("use ")
        || trimmed.starts_with("pub use ")
        || trimmed.starts_with("import ")
        || trimmed.starts_with("from ")
        || trimmed.starts_with("export {")
        || trimmed.starts_with("export *")
        || trimmed.starts_with("export type")
}

fn enclosing<'a>(functions: Option<&'a Vec<&'a FnRecord>>, line: usize) -> Option<&'a FnRecord> {
    let mut best: Option<&FnRecord> = None;
    for function in functions? {
        if function.line <= line {
            best = Some(function);
        } else {
            break;
        }
    }
    best
}

fn classify(line: &str, file: &SourceFile) -> &'static str {
    if file.is_test
        || line.contains("#[test]")
        || line.contains("#[tokio::test]")
        || line.contains("describe(")
        || line.contains("it(")
    {
        return "test";
    }
    const REGISTRY: [&str; 12] = [
        "insert(",
        ".register(",
        "register_",
        "routes!",
        ".route(",
        "Box::new(",
        "callback",
        "handlers",
        "COMMANDS",
        "TOOLS",
        "middleware",
        "impl ",
    ];
    if REGISTRY.iter().any(|needle| line.contains(needle)) {
        return "indirect";
    }
    "caller"
}

fn indirect_detail(line: &str, kind: &str) -> Option<String> {
    if kind != "indirect" {
        return None;
    }
    let trimmed = line.trim();
    let marker = if trimmed.contains("insert(") {
        "registry/map insert"
    } else if trimmed.contains(".register(") || trimmed.contains("register_") {
        "explicit registration"
    } else if trimmed.contains("routes!") || trimmed.contains(".route(") {
        "route table"
    } else if trimmed.contains("Box::new(") || trimmed.contains("impl ") {
        "trait/constructor reference"
    } else {
        "indirect reference"
    };
    Some(marker.to_owned())
}

fn boundary_for(line: &str, file: &SourceFile, caller: Option<&FnRecord>) -> Option<&'static str> {
    if file.is_test {
        return None;
    }
    let haystack = format!(
        "{} {}",
        caller.map(|caller| caller.name.as_str()).unwrap_or(""),
        line
    )
    .to_ascii_lowercase();
    if haystack.contains("router::new")
        || haystack.contains("axum")
        || haystack.contains("statuscode")
        || haystack.contains("handler")
        || haystack.contains("json<")
        || haystack.contains(".route(")
    {
        return Some("http");
    }
    if haystack.contains("mcp") || haystack.contains("tools/call") {
        return Some("mcp");
    }
    if haystack.contains("env::args") || haystack.contains("clap") || haystack.contains("args()") {
        return Some("cli");
    }
    if haystack.contains("serde_json::from_str")
        || haystack.contains("from_json")
        || haystack.contains("read_to_string")
        || haystack.contains("parse_")
    {
        return Some("parser");
    }
    None
}

fn is_test_file(relative: &str) -> bool {
    let lower = relative.to_ascii_lowercase();
    lower.starts_with("tests/")
        || lower.contains("/tests/")
        || lower.contains(".test.")
        || lower.contains(".spec.")
        || lower.contains("_test.")
        || lower
            .rsplit('/')
            .next()
            .map(|name| name.starts_with("test_"))
            .unwrap_or(false)
}

fn clip(text: &str) -> String {
    if text.chars().count() <= MAX_PREVIEW_CHARS {
        return text.to_owned();
    }
    text.chars()
        .take(MAX_PREVIEW_CHARS.saturating_sub(1))
        .collect::<String>()
        + "…"
}

fn cap_rows(rows: &mut Vec<SymbolBreadcrumb>) {
    let mut exports: BTreeMap<String, usize> = BTreeMap::new();
    let mut callers: BTreeMap<String, usize> = BTreeMap::new();
    let mut indirect: BTreeMap<String, usize> = BTreeMap::new();
    rows.retain(|row| match row.kind.as_str() {
        "export" => increment(&mut exports, &row.symbol, MAX_EXPORTS),
        "caller" => increment(&mut callers, &row.symbol, MAX_CALLERS),
        "indirect" | "test" => increment(&mut indirect, &row.symbol, MAX_INDIRECT),
        _ => true,
    });
}

fn increment(map: &mut BTreeMap<String, usize>, symbol: &str, cap: usize) -> bool {
    let count = map.entry(symbol.to_owned()).or_insert(0);
    if *count >= cap {
        return false;
    }
    *count += 1;
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{scan, ScanOptions};
    use std::path::Path;

    fn scan_root(root: &Path) -> fnscope_model::FnGraph {
        let options = ScanOptions {
            target_dir: root.to_path_buf(),
            ..ScanOptions::default()
        };
        scan(
            &options,
            &root.join(".fnscope"),
            "2026-12-13T00:00:00Z".to_owned(),
        )
        .expect("scan")
        .0
    }

    fn fixture() -> (std::path::PathBuf, std::path::PathBuf) {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let rust = std::env::temp_dir().join(format!("fnscope-breadcrumb-rust-{stamp}"));
        let web = std::env::temp_dir().join(format!("fnscope-breadcrumb-web-{stamp}"));
        std::fs::create_dir_all(rust.join("src")).expect("rust src");
        std::fs::create_dir_all(rust.join("tests")).expect("rust tests");
        std::fs::write(
            rust.join("src/lib.rs"),
            "pub use inner::validate;\n\npub fn handle(input: &str) -> bool {\n    validate(input)\n}\n",
        )
        .expect("lib");
        std::fs::write(
            rust.join("src/inner.rs"),
            "pub fn validate(input: &str) -> bool {\n    !input.is_empty()\n}\n",
        )
        .expect("inner");
        std::fs::write(
            rust.join("src/http.rs"),
            "use axum::Router;\n\npub fn route() -> Router {\n    Router::new().route(\"/validate\", axum::routing::get(handle))\n}\n",
        )
        .expect("http");
        std::fs::write(
            rust.join("src/registry.rs"),
            "pub fn build() {\n    let mut map = std::collections::HashMap::new();\n    map.insert(\"validate\", validate);\n}\n",
        )
        .expect("registry");
        std::fs::write(
            rust.join("tests/validate.rs"),
            "#[test]\nfn accepts_input() {\n    let _ = validate(\"x\");\n}\n",
        )
        .expect("test");
        std::fs::create_dir_all(web.join("src")).expect("web src");
        std::fs::write(
            web.join("src/greet.ts"),
            "export function greet(name: string): string {\n  return `hi ${name}`;\n}\n",
        )
        .expect("ts");
        std::fs::write(
            web.join("src/main.ts"),
            "import { greet } from './greet';\n\nexport function run() {\n  return greet('ada');\n}\n",
        )
        .expect("main");
        std::fs::write(
            web.join("src/util.py"),
            "__all__ = [\"parse\"]\n\ndef parse(value):\n    return value\n",
        )
        .expect("py");
        (rust, web)
    }

    #[test]
    fn exports_reexports_callers_tests_and_boundaries_are_linked() {
        let (rust, web) = fixture();
        let inputs = vec![
            BreadcrumbInput {
                scope_id: "rust-scope".to_owned(),
                root: rust.to_string_lossy().to_string(),
                graph: scan_root(&rust),
            },
            BreadcrumbInput {
                scope_id: "web-scope".to_owned(),
                root: web.to_string_lossy().to_string(),
                graph: scan_root(&web),
            },
        ];
        let rows = link_breadcrumbs(&inputs);
        let validate: Vec<&SymbolBreadcrumb> =
            rows.iter().filter(|row| row.symbol == "validate").collect();
        assert!(validate.iter().any(|row| row.kind == "export"
            && row.visibility == "exported"
            && row
                .detail
                .as_deref()
                .is_some_and(|detail| detail.contains("pub use"))));
        assert!(validate
            .iter()
            .any(|row| row.kind == "indirect"
                && row.caller_file.as_deref() == Some("src/registry.rs")));
        assert!(validate.iter().any(
            |row| row.kind == "test" && row.caller_file.as_deref() == Some("tests/validate.rs")
        ));
        let boundary = validate
            .iter()
            .find(|row| row.untrusted_boundary)
            .expect("an untrusted boundary");
        assert_eq!(boundary.boundary_kind.as_deref(), Some("http"));

        let greet: Vec<&SymbolBreadcrumb> =
            rows.iter().filter(|row| row.symbol == "greet").collect();
        assert!(greet
            .iter()
            .any(|row| row.kind == "export" && row.visibility == "exported"));
        assert!(greet
            .iter()
            .any(|row| row.kind == "caller" && row.caller_file.as_deref() == Some("src/main.ts")));
        assert!(rows.iter().any(|row| row.symbol == "parse"
            && row.kind == "export"
            && row.detail.as_deref() == Some("listed in __all__")));

        let _ = std::fs::remove_dir_all(rust);
        let _ = std::fs::remove_dir_all(web);
    }
}

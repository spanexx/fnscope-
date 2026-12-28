//! Compact typed signature index for Code Mode, rendered from the live registry.
//!
//! The model writes one script against dozens of tools, so it must not guess
//! parameter shapes; a hand-written list would drift from the catalog on the
//! first schema change. Every line here is derived from `ToolSpec.parameters`,
//! which makes the index this turn's truth by construction.

use fnscope_agent::{ToolOrigin, ToolRegistry, ToolSpec};
use serde_json::Value;

/// Object levels rendered in full; deeper shapes collapse to their coarse type
/// so one huge schema cannot eat the prompt budget.
const MAX_DEPTH: usize = 2;
/// Keys shown per nested object. The deepest useful payloads (a draft, a flow
/// step, a plan patch) stay whole at this width; `+N` marks any omitted rest and
/// `fnscope.describe` returns the exact schema when one is needed.
const MAX_PROPS: usize = 12;
/// Enum values shown before the union is capped.
const MAX_ENUM: usize = 3;
/// `anyOf`/`oneOf` branches shown before the union is capped.
const MAX_BRANCHES: usize = 4;

/// Legend for the per-line markers and the shortened primitive names.
const INDEX_HEADER: &str =
    "// [mut]=mutates [ui]=UI-only; str=string bool=boolean num=number obj=object";

/// Build-mode opening: the one tool, the mutation policy and the writing rule.
const BUILD_INTRO: &str = "Code Mode (build, `code.run` only): `[mut]` runs; permissions apply. ONE JavaScript script per task/phase: `await` calls, ids in locals, return one JSON summary - no schema dumps or full lists.";
/// Plan-mode opening: identical rule, but mutating calls are pre-denied.
const PLAN_INTRO: &str = "Code Mode (plan, `code.run` only): `[mut]` blocked; reads and `[ui]` run. ONE JavaScript script per task/phase: `await` calls, ids in locals, return one JSON summary - no schema dumps or full lists.";

/// Cross-tool scripting rules; schemas live in the index, not in this text.
const CALL_RULES: &str = "- try/catch risky calls; `err` has kind, hint, message.\n\
- Index = argument truth; `fnscope.describe` only if unclear or invalid.\n\
- Multi-step workflows, gotchas and return shapes (including `workspace.read_file`): `await fnscope.skill.get({skillId:'fnscope-code'})` once first; skip simple reads.\n\
- QuickJS: no fs, network, process or imports.\n\
- SDK: `fnscope.<ns>.<tool>(args)`->`data`; `fnscope.call(name,args)`; `fnscope.list()`->`[{name,mutating}]`; `fnscope.index`.";

/// Renders the complete `code.run` description: terse usage rules plus the
/// auto-generated compact typed signature index filtered by the session allowlist.
pub(crate) fn code_run_description(
    registry: &ToolRegistry,
    mode: &str,
    allowed_tools: &[String],
) -> String {
    let intro = if crate::agent::mode::is_plan_mode(mode) {
        PLAN_INTRO
    } else {
        BUILD_INTRO
    };
    format!(
        "{intro}\n\n{CALL_RULES}\n\n{}",
        signature_index(registry, allowed_tools)
    )
}

/// One line per executable tool, grouped by namespace and sorted by name.
///
/// When `allowed_tools` is non-empty only tools admitted by it are rendered;
/// the gate still enforces the same allowlist before dispatch.
pub(crate) fn signature_index(registry: &ToolRegistry, allowed_tools: &[String]) -> String {
    let mut specs: Vec<ToolSpec> = registry
        .specs()
        .into_iter()
        .filter(|spec| registry.is_executable(&spec.name))
        .filter(|spec| crate::agent::permission::tool_allowed(allowed_tools, &spec.name))
        .collect();
    specs.sort_by(|a, b| sort_key(a).cmp(&sort_key(b)));
    let mut lines: Vec<String> = vec![INDEX_HEADER.to_owned()];
    for spec in &specs {
        lines.push(render_tool(spec, registry.origin(&spec.name)));
    }
    lines.join("\n")
}

/// Stable order: namespace first, then the full tool name.
fn sort_key(spec: &ToolSpec) -> (&str, &str) {
    (namespace_of(&spec.name), spec.name.as_str())
}

/// Namespace used for grouping; dotless tools share the `core` group.
fn namespace_of(name: &str) -> &str {
    match name.split_once('.') {
        Some((namespace, _)) => namespace,
        None => "core",
    }
}

/// One signature line with its return hint, mutating marker and UI-only marker.
fn render_tool(spec: &ToolSpec, origin: Option<ToolOrigin>) -> String {
    let mut line = format!("fnscope.{}({})", spec.name, render_params(&spec.parameters));
    if let Some(hint) = return_hint(&spec.name) {
        line.push(' ');
        line.push_str(hint);
    }
    if crate::agent::catalog::is_mutating(&spec.name) {
        line.push_str(" [mut]");
    }
    if origin == Some(ToolOrigin::Frontend) {
        line.push_str(" [ui]");
    }
    line
}

/// Compact return-shape hints for tools whose handlers wrap their payload.
///
/// `ToolSpec` has no output schema, so the input index alone still lets a model
/// guess whether `listSchemas` returns an array or `{schemas}`. Each hint below
/// was read from the Rust handler's `ToolResult::done` data and is kept beside
/// the registry renderer, never duplicated into a hand-maintained input list.
/// Only workflow-critical read/list/result shapes are annotated.
fn return_hint(name: &str) -> Option<&'static str> {
    match name {
        "blueprint.listSchemas" => Some("->{schemas:Schema[]}"),
        "blueprint.listDrafts" => Some("->{drafts:Draft[]}"),
        "blueprint.getSchema" => Some("->{schemaId,schema:Schema}"),
        "blueprint.getDraft" => Some("->{fnId,draft:Draft}"),
        "blueprint.upsertSchema" => Some("->{schemaId,name,status,fieldCount,relationCount}"),
        "blueprint.upsertDraft" => Some("->{fnId,name,status,stepCount,edgeCount}"),
        // `blueprint.upsertEdge` is the same handler; the wireEdge hint covers it.
        "blueprint.wireEdge" => Some("->{fnId,name,edgeId,targetKind,targetId,kind}"),
        "workspace.generateCode" => {
            Some("->{dryRun,files,created,updated,blocked} dryRun defaults true; false writes")
        }
        "workspace.read_file" => Some("->{path,text,truncated}"),
        "workspace.list_dir" => Some("->{entries:str[]}"),
        "workspace.checkBlueprint" => Some("->{findings:Finding[],checked}"),
        "workspace.inspectBlueprint" => Some("->{issues,checked}"),
        "plan.upsert" => Some("->{planId,title,patchCount}"),
        "tools.discover" => Some("->{tools,missing}"),
        _ => None,
    }
}

/// Renders the top-level arguments; the top level is never capped because the
/// model must see every argument name and which ones are required.
fn render_params(schema: &Value) -> String {
    let Some(properties) = schema.get("properties").and_then(Value::as_object) else {
        return String::new();
    };
    if properties.is_empty() {
        return String::new();
    }
    let required = match schema.as_object() {
        Some(object) => required_names(object),
        None => Vec::new(),
    };
    let parts = render_properties(properties, &required, schema, 0, usize::MAX);
    format!("{{{}}}", parts.join(","))
}

/// Required property names from one schema object's `required` array.
fn required_names<'a>(schema: &'a serde_json::Map<String, Value>) -> Vec<&'a str> {
    schema
        .get("required")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

/// Renders one object's properties: required keys first (so a capped object
/// keeps the keys that always matter), then the schema's own order, capped with
/// `+N`. The partition is stable, so the schema's own ordering is kept.
fn render_properties(
    properties: &serde_json::Map<String, Value>,
    required: &[&str],
    root: &Value,
    object_depth: usize,
    cap: usize,
) -> Vec<String> {
    let is_required = |name: &str| required.iter().any(|key| *key == name);
    let mut names: Vec<&String> = properties.keys().collect();
    names.sort_by_key(|name| !is_required(name.as_str()));

    let omitted = names.len().saturating_sub(cap);
    names.truncate(cap);
    let mut parts: Vec<String> = names
        .into_iter()
        .map(|name| {
            let mut ty = render_type(&properties[name], root, object_depth + 1);
            if is_required(name) {
                format!("{name}:{ty}")
            } else {
                ty = strip_null(ty);
                format!("{name}?:{ty}")
            }
        })
        .collect();
    if omitted > 0 {
        parts.push(format!("+{omitted}"));
    }
    parts
}

/// Renders an object shape, collapsing structural detail past `MAX_DEPTH`.
fn render_object(schema: &serde_json::Map<String, Value>, root: &Value, depth: usize) -> String {
    if depth > MAX_DEPTH {
        return "obj".to_owned();
    }
    let Some(properties) = schema.get("properties").and_then(Value::as_object) else {
        return "obj".to_owned();
    };
    if properties.is_empty() {
        return "obj".to_owned();
    }
    let required = required_names(schema);
    let parts = render_properties(properties, &required, root, depth, MAX_PROPS);
    format!("{{{}}}", parts.join(","))
}

/// Renders one JSON Schema type keyword at the current structural depth.
fn render_kind(
    kind: &str,
    schema: &serde_json::Map<String, Value>,
    root: &Value,
    depth: usize,
) -> String {
    match kind {
        // Arrays are containers, not structural levels, so an item object
        // keeps the array's depth and `fields: {...}[]` stays visible.
        "array" => match schema.get("items") {
            Some(items) => {
                let item = render_type(items, root, depth);
                if item.contains('|') {
                    format!("({item})[]")
                } else {
                    format!("{item}[]")
                }
            }
            None => "unknown[]".to_owned(),
        },
        "object" => render_object(schema, root, depth),
        // Short names keep the full nested index inside the prompt budget; the
        // header legend spells them out.
        "string" => "str".to_owned(),
        "boolean" => "bool".to_owned(),
        // TypeScript has one numeric primitive, so `integer` is just `number`.
        "integer" => "num".to_owned(),
        "number" => "num".to_owned(),
        "null" => kind.to_owned(),
        _ => "unknown".to_owned(),
    }
}

/// Renders one schema as a compact TypeScript-style type.
fn render_type(schema: &Value, root: &Value, depth: usize) -> String {
    let Some(object) = schema.as_object() else {
        return "unknown".to_owned();
    };
    if let Some(reference) = object.get("$ref").and_then(Value::as_str) {
        return match resolve_ref(reference, root) {
            Some(target) if depth <= MAX_DEPTH + 1 => render_type(target, root, depth + 1),
            _ => "unknown".to_owned(),
        };
    }
    if let Some(value) = object.get("const") {
        return literal(value);
    }
    if let Some(values) = object.get("enum").and_then(Value::as_array) {
        return render_enum(values);
    }
    for key in ["anyOf", "oneOf"] {
        if let Some(branches) = object.get(key).and_then(Value::as_array) {
            let rendered = branches
                .iter()
                .take(MAX_BRANCHES)
                .map(|branch| render_type(branch, root, depth))
                .collect();
            return union(rendered);
        }
    }
    let kinds: Vec<&str> = match object.get("type") {
        Some(Value::String(kind)) => vec![kind.as_str()],
        Some(Value::Array(kinds)) => kinds.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    if !kinds.is_empty() {
        let rendered = kinds
            .into_iter()
            .map(|kind| render_kind(kind, object, root, depth))
            .collect();
        return union(rendered);
    }
    if object.contains_key("properties") {
        return render_object(object, root, depth);
    }
    // A branch that only states requirements (the `anyOf` refinement on an
    // edge payload) still has to say which keys it demands.
    let required = required_names(object);
    if !required.is_empty() {
        let parts: Vec<String> = required
            .iter()
            .map(|key| format!("{key}: unknown"))
            .collect();
        return format!("{{{}}}", parts.join(","));
    }
    "unknown".to_owned()
}

/// Resolves a local `$defs`/`definitions` reference against the root schema.
fn resolve_ref<'a>(reference: &str, root: &'a Value) -> Option<&'a Value> {
    let name = reference
        .strip_prefix("#/$defs/")
        .or_else(|| reference.strip_prefix("#/definitions/"))?;
    root.get("$defs")
        .or_else(|| root.get("definitions"))?
        .get(name)
}

/// Renders an enum, capping long value lists.
fn render_enum(values: &[Value]) -> String {
    let mut parts: Vec<String> = values.iter().take(MAX_ENUM).map(literal).collect();
    if values.len() > MAX_ENUM {
        parts.push(format!("+{}", values.len() - MAX_ENUM));
    }
    union(parts)
}

/// Joins a union of rendered types, dropping duplicates and empty entries.
fn union(parts: Vec<String>) -> String {
    let mut seen: Vec<String> = Vec::new();
    for part in parts {
        if part.is_empty() || seen.contains(&part) {
            continue;
        }
        seen.push(part);
    }
    if seen.is_empty() {
        "unknown".to_owned()
    } else {
        seen.join("|")
    }
}

/// One literal JSON value as source text (`"a"`, `3`, `true`).
fn literal(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "unknown".to_owned())
}

/// Drops a `null` branch from an optional property; the `?` already says it.
fn strip_null(ty: String) -> String {
    ty.trim_end_matches("|null")
        .trim_start_matches("null|")
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use fnscope_agent::{Tool, ToolCall, ToolHandler, ToolResult};
    use serde_json::json;

    /// Executable stand-in: the index only reads specs, never executes them.
    struct DummyTool {
        spec: ToolSpec,
    }

    impl Tool for DummyTool {
        fn spec(&self) -> ToolSpec {
            self.spec.clone()
        }

        fn execute(&self, _call: &ToolCall) -> ToolResult {
            ToolResult::done("dummy", Value::Null)
        }
    }

    impl ToolHandler for DummyTool {
        fn spec(&self) -> ToolSpec {
            self.spec.clone()
        }

        fn execute(&self, _call: &ToolCall) -> ToolResult {
            ToolResult::done("dummy", Value::Null)
        }
    }

    /// The real catalog made executable, plus the server-owned specs outside it.
    fn test_registry() -> ToolRegistry {
        let mut registry = ToolRegistry::new();
        for spec in crate::agent::catalog::tools() {
            registry.register(Box::new(DummyTool { spec }));
        }
        registry.register(Box::new(DummyTool {
            spec: ToolSpec::object(
                "code.run",
                "Run a script",
                &[("code", "string", true), ("language", "string", false)],
            ),
        }));
        registry.register(Box::new(DummyTool {
            spec: ToolSpec::object("task", "Delegate", &[("prompt", "string", true)]),
        }));
        registry
    }

    /// The one rendered line for a tool.
    fn line_for<'a>(index: &'a str, name: &str) -> &'a str {
        let needle = format!("fnscope.{name}(");
        index
            .lines()
            .find(|line| line.starts_with(needle.as_str()))
            .unwrap_or_else(|| panic!("missing signature for {name}"))
    }

    /// The `(...)` argument list of one rendered line, paren-balanced and
    /// quote-aware so a union like `(a|b)[]` cannot end it early.
    fn params_of(line: &str) -> &str {
        let start = line.find('(').expect("open paren");
        let mut depth = 0usize;
        let mut in_quote = false;
        let mut escaped = false;
        for (offset, ch) in line[start..].char_indices() {
            if in_quote {
                if escaped {
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == '"' {
                    in_quote = false;
                }
                continue;
            }
            match ch {
                '"' => in_quote = true,
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        return &line[start..start + offset + 1];
                    }
                }
                _ => {}
            }
        }
        &line[start..]
    }

    /// Top-level `(key, optional)` pairs of one rendered argument list.
    fn top_level_entries(params: &str) -> Vec<(String, bool)> {
        let text = params.trim();
        let text = text
            .strip_prefix('(')
            .and_then(|text| text.strip_suffix(')'))
            .unwrap_or(text)
            .trim();
        let text = text
            .strip_prefix('{')
            .and_then(|text| text.strip_suffix('}'))
            .unwrap_or(text);
        let mut entries = Vec::new();
        let mut segment = String::new();
        let mut depth = 0usize;
        let mut in_quote = false;
        let mut escaped = false;
        let flush = |segment: &mut String, entries: &mut Vec<(String, bool)>| {
            let text = segment.trim();
            if text.is_empty() {
                return;
            }
            let (key, optional) = match text.split_once(':') {
                Some((key, _)) => {
                    let key = key.trim();
                    (key.trim_end_matches('?').to_owned(), key.ends_with('?'))
                }
                None => (text.to_owned(), false),
            };
            entries.push((key, optional));
            segment.clear();
        };
        for ch in text.chars() {
            if in_quote {
                segment.push(ch);
                if escaped {
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == '"' {
                    in_quote = false;
                }
                continue;
            }
            match ch {
                '"' => {
                    in_quote = true;
                    segment.push(ch);
                }
                '{' | '[' | '(' => {
                    depth += 1;
                    segment.push(ch);
                }
                '}' | ']' | ')' => {
                    depth = depth.saturating_sub(1);
                    segment.push(ch);
                }
                ',' if depth == 0 => flush(&mut segment, &mut entries),
                _ => segment.push(ch),
            }
        }
        flush(&mut segment, &mut entries);
        entries
    }

    #[test]
    fn every_executable_tool_appears_exactly_once() {
        let registry = test_registry();
        let index = signature_index(&registry, &[]);
        let mut executable = 0;
        for spec in registry.specs() {
            if !registry.is_executable(&spec.name) {
                continue;
            }
            executable += 1;
            let needle = format!("fnscope.{}(", spec.name);
            assert_eq!(index.matches(needle.as_str()).count(), 1, "{}", spec.name);
        }
        assert_eq!(executable, registry.specs().len());
        // A spec with no handler is advertised but never callable from a script.
        let mut registry = test_registry();
        registry.register_spec(ToolSpec::object("ghost.tool", "Not executed", &[]));
        assert!(!signature_index(&registry, &[]).contains("ghost.tool"));
    }

    #[test]
    fn top_level_parameters_match_the_input_schema_exactly() {
        let registry = test_registry();
        let index = signature_index(&registry, &[]);
        for spec in registry.specs() {
            if !registry.is_executable(&spec.name) {
                continue;
            }
            let line = line_for(&index, &spec.name);
            let mut got = top_level_entries(params_of(line));
            got.sort();
            let root = spec.parameters.as_object().expect("object schema");
            let required = required_names(root);
            let Some(properties) = root.get("properties").and_then(Value::as_object) else {
                panic!("{} has no properties object", spec.name);
            };
            let mut want: Vec<(String, bool)> = properties
                .keys()
                .map(|key| (key.clone(), !required.contains(&key.as_str())))
                .collect();
            want.sort();
            assert_eq!(got, want, "{}", spec.name);
        }
    }

    #[test]
    fn description_fits_the_six_kilobyte_budget() {
        let registry = test_registry();
        let index_chars = signature_index(&registry, &[]).chars().count();
        for mode in ["build", "plan"] {
            let text = code_run_description(&registry, mode, &[]);
            let chars = text.chars().count();
            assert!(
                chars <= 6_000,
                "{mode} description is {chars} chars (index {index_chars})"
            );
            let home_prefix = format!("/{}/", "home");
            assert!(
                !text.contains(&home_prefix),
                "{mode} leaked an absolute path"
            );
            let windows_prefix = format!("{}:\\", 'C');
            assert!(
                !text.contains(&windows_prefix),
                "{mode} leaked an absolute path"
            );
        }
    }

    #[test]
    fn mutating_and_ui_tools_are_marked_and_plan_mode_blocks_mutations() {
        let mut registry = test_registry();
        let build = code_run_description(&registry, "build", &[]);
        assert!(build.contains("(build"));
        // `blocked` may appear as a return field; only the plan-mode denial is absent.
        assert!(!build.contains("`[mut]` blocked"));
        assert!(build.contains("fnscope.skill.get({skillId:'fnscope-code'})"));
        assert!(!build.contains("one script per phase"));
        assert!(line_for(&build, "blueprint.upsertSchema").ends_with("[mut]"));
        assert!(line_for(&build, "workspace.write_file").ends_with("[mut]"));
        assert!(line_for(&build, "ui.switchView").ends_with("[ui]"));
        assert!(line_for(&build, "app.navigate").ends_with("[ui]"));
        assert!(line_for(&build, "workspace.read_file").ends_with("->{path,text,truncated}"));
        assert!(!line_for(&build, "workspace.read_file").contains('['));

        // Frontend origin is marked even without a ui./app. prefix.
        let spec = registry.spec("workspace.applyFix").expect("spec").clone();
        registry.register_frontend_executor("workspace.applyFix", Box::new(DummyTool { spec }));
        let index = signature_index(&registry, &[]);
        assert!(line_for(&index, "workspace.applyFix").ends_with("[ui]"));

        let plan = code_run_description(&registry, "plan", &[]);
        assert!(plan.contains("(plan"));
        assert!(plan.contains("blocked"));
        // Signatures stay visible in plan mode; only execution is denied.
        assert!(line_for(&plan, "blueprint.upsertSchema").ends_with("[mut]"));
        assert!(
            line_for(&plan, "blueprint.listSchemas").starts_with("fnscope.blueprint.listSchemas()")
        );
        // Mode spelling is normalized at the shared helper, not by exact match.
        assert_eq!(code_run_description(&registry, " PLAN ", &[]), plan);
    }

    #[test]
    fn a_spec_without_properties_renders_empty_parens() {
        let mut registry = test_registry();
        registry.register(Box::new(DummyTool {
            spec: ToolSpec {
                name: "empty.tool".to_owned(),
                description: String::new(),
                parameters: json!({ "type": "object" }),
            },
        }));
        let index = signature_index(&registry, &[]);
        assert!(index.lines().any(|line| line == "fnscope.empty.tool()"));
    }

    #[test]
    fn the_index_is_registry_driven_not_a_hand_list() {
        let mut registry = test_registry();
        registry.register(Box::new(DummyTool {
            spec: ToolSpec::object(
                "zz.synthetic",
                "Only exists in this test",
                &[("alpha", "string", true), ("beta", "number", false)],
            ),
        }));
        let index = signature_index(&registry, &[]);
        assert!(index.contains("fnscope.zz.synthetic({alpha:str,beta?:num})"));
    }

    #[test]
    fn nested_shapes_render_compactly() {
        let mut registry = ToolRegistry::new();
        registry.register(Box::new(DummyTool {
            spec: ToolSpec {
                name: "demo.shape".to_owned(),
                description: String::new(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "tags": { "type": "array", "items": { "type": "string" } },
                        "mode": { "type": "string", "enum": ["a", "b"] },
                        "either": { "anyOf": [{ "type": "string" }, { "type": "integer" }] },
                        "nested": {
                            "type": "object",
                            "properties": { "inner": { "type": "boolean" } },
                            "required": ["inner"]
                        },
                        "any": {}
                    },
                    "required": ["mode"]
                }),
            },
        }));
        let line = line_for(&signature_index(&registry, &[]), "demo.shape").to_owned();
        assert!(line.contains("tags?:str[]"), "{line}");
        assert!(line.contains(r#"mode:"a"|"b""#), "{line}");
        assert!(line.contains("either?:str|num"), "{line}");
        assert!(line.contains("nested?:{inner:bool}"), "{line}");
        assert!(line.contains("any?:unknown"), "{line}");
        assert!(line.starts_with("fnscope.demo.shape({"), "{line}");
    }

    #[test]
    fn nested_payloads_the_model_must_author_stay_visible() {
        let registry = test_registry();
        let index = signature_index(&registry, &[]);

        let schema = line_for(&index, "blueprint.upsertSchema");
        for needle in [
            "relations",
            "kind",
            "targetSchemaId",
            "sourceField",
            "fields",
            "fieldType",
        ] {
            assert!(
                schema.contains(needle),
                "upsertSchema hides {needle}: {schema}"
            );
        }

        let draft = line_for(&index, "blueprint.upsertDraft");
        for needle in [
            "steps",
            "title",
            "code",
            "language",
            "inputs",
            "edges",
            "fieldType",
            "targetSchemaId",
        ] {
            assert!(
                draft.contains(needle),
                "upsertDraft hides {needle}: {draft}"
            );
        }

        let edge = line_for(&index, "blueprint.wireEdge");
        for needle in ["targetSchemaId", "targetDraftId", "targetKind", "targetId"] {
            assert!(edge.contains(needle), "wireEdge hides {needle}: {edge}");
        }
    }

    #[test]
    fn return_hints_name_the_wrapped_payloads() {
        let registry = test_registry();
        let index = signature_index(&registry, &[]);
        let cases: [(&str, &[&str]); 11] = [
            ("blueprint.listSchemas", &["->{schemas:Schema[]}"]),
            ("blueprint.listDrafts", &["->{drafts:Draft[]}"]),
            ("blueprint.getSchema", &["->{schemaId,schema:Schema}"]),
            ("blueprint.getDraft", &["->{fnId,draft:Draft}"]),
            (
                "blueprint.upsertSchema",
                &["->{schemaId,name,status,fieldCount,relationCount}"],
            ),
            (
                "blueprint.upsertDraft",
                &["->{fnId,name,status,stepCount,edgeCount}"],
            ),
            (
                "blueprint.wireEdge",
                &["->{fnId,name,edgeId,targetKind,targetId,kind}"],
            ),
            (
                "workspace.generateCode",
                &[
                    "->{dryRun,files,created,updated,blocked}",
                    "dryRun defaults true",
                ],
            ),
            ("workspace.read_file", &["->{path,text,truncated}"]),
            ("workspace.list_dir", &["->{entries:str[]}"]),
            ("plan.upsert", &["->{planId,title,patchCount}"]),
        ];
        for (name, needles) in cases {
            let line = line_for(&index, name);
            for needle in needles {
                assert!(line.contains(needle), "{name} lacks {needle}: {line}");
            }
        }
        // A return suffix must not disturb the argument parser.
        let line = line_for(&index, "blueprint.listSchemas");
        assert_eq!(params_of(line), "()");
        assert!(top_level_entries(params_of(line)).is_empty());
    }

    #[test]
    fn order_is_deterministic_and_grouped_by_namespace() {
        let registry = test_registry();
        let first = signature_index(&registry, &[]);
        assert_eq!(first, signature_index(&registry, &[]));
        let position = |name: &str| {
            let needle = format!("fnscope.{name}(");
            first
                .lines()
                .position(|line| line.starts_with(needle.as_str()))
                .unwrap_or_else(|| panic!("missing {name}"))
        };
        assert!(position("app.navigate") < position("blueprint.upsertSchema"));
        assert!(position("blueprint.deleteDraft") < position("blueprint.upsertSchema"));
        assert!(position("blueprint.upsertSchema") < position("workspace.read_file"));
        // Dotless tools share the `core` group between the namespaces.
        assert!(position("blueprint.upsertSchema") < position("task"));
        assert!(position("task") < position("terminal.run"));
    }

    #[test]
    fn allowlist_filters_the_signature_index() {
        let registry = test_registry();
        let all = signature_index(&registry, &[]);
        assert!(all.contains("fnscope.workspace.read_file("));
        assert!(all.contains("fnscope.workspace.write_file("));
        let allowed = signature_index(&registry, &["workspace.read_file".to_owned()]);
        assert!(allowed.contains("fnscope.workspace.read_file("));
        assert!(!allowed.contains("fnscope.workspace.write_file("));
        assert!(!allowed.contains("fnscope.blueprint.upsertSchema("));
        let alias = signature_index(&registry, &["fnscope_workspace_read_file".to_owned()]);
        assert!(alias.contains("fnscope.workspace.read_file("));
        let unknown = signature_index(&registry, &["no.such.tool".to_owned()]);
        assert_eq!(unknown.lines().count(), 1);
    }
}

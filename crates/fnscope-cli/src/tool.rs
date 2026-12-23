//! `fnscope tool` commands: the native dispatcher over the running workspace server.
//!
//! CLI tool mode reaches every tool through the same two REST routes the MCP
//! bridge uses, so names, schemas and observations never drift between hosts.
//! The default text output is a compact catalog; full schemas stay behind
//! `--json` and are fetched on demand with `tool describe`.

use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use fnscope_agent::tool_names::resolve_tool_name;
use fnscope_server::agent::catalog::{example_for, is_mutating};
use serde_json::{json, Value};

use crate::{active_server, cli::ToolCommands, defaults, input};

/// Loopback server used when neither `--server` nor `FNSCOPE_SERVER_URL` is set.
const DEFAULT_SERVER_URL: &str = "http://127.0.0.1:4310";

/// One-line hint printed under every compact list.
const LIST_HINT: &str =
    "Use: fnscope tool describe <name...> | fnscope tool call <name> --json '<json>|@file|-'";

/// Longest tool summary in the compact list; keeps the full catalog under 3,000 chars.
const SUMMARY_MAX: usize = 22;

/// Longest description printed by `tool describe`.
const DESCRIBE_MAX: usize = 240;

/// Runs one `fnscope tool` subcommand.
pub fn run(command: ToolCommands) -> Result<()> {
    match command {
        ToolCommands::List {
            scope,
            server,
            db,
            json,
            group,
            search,
        } => list(scope, server, db, json, group, search),
        ToolCommands::Describe {
            names,
            scope,
            server,
            db,
            json,
        } => describe(&names, scope, server, db, json),
        ToolCommands::Call {
            name,
            json,
            file,
            scope,
            server,
            db,
        } => call(&name, json.as_deref(), file.as_deref(), scope, server, db),
        ToolCommands::Batch {
            json,
            file,
            scope,
            server,
            db,
        } => batch(json.as_deref(), file.as_deref(), scope, server, db),
    }
}

/// Fetches the native tool catalog for one scope.
fn fetch_tools(scope: &str, base: &str) -> Result<Vec<Value>> {
    let (status, body) = active_server::dispatch_request(
        base,
        "GET",
        &format!("/api/scopes/{scope}/agent/tools"),
        None,
    )?;
    if status != 200 {
        anyhow::bail!("tool list returned HTTP {status}: {}", server_error(&body));
    }
    Ok(body
        .get("tools")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default())
}

/// Lists the native tools, grouped by namespace and compact by default.
fn list(
    scope: Option<String>,
    server: Option<String>,
    db: Option<PathBuf>,
    json: bool,
    group: Option<String>,
    search: Option<String>,
) -> Result<()> {
    let base = server_base_url(server);
    let scope = resolve_scope(scope, &base, db)?;
    let (status, body) = active_server::dispatch_request(
        &base,
        "GET",
        &format!("/api/scopes/{scope}/agent/tools"),
        None,
    )?;
    if status != 200 {
        anyhow::bail!("tool list returned HTTP {status}: {}", server_error(&body));
    }
    if json {
        // Machine-readable catalog with input schemas stays exactly as served.
        println!("{}", serde_json::to_string(&body)?);
        return Ok(());
    }
    let tools = body
        .get("tools")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let cli_mode = defaults().tool_mode == "cli";
    let text = render_list(&tools, cli_mode, group.as_deref(), search.as_deref());
    print!("{text}");
    Ok(())
}

/// Renders the compact grouped list; pure so the 3,000-char budget is testable.
fn render_list(
    tools: &[Value],
    cli_mode: bool,
    group: Option<&str>,
    search: Option<&str>,
) -> String {
    let group = group
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.trim_end_matches('.').to_ascii_lowercase());
    let search = search
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.to_ascii_lowercase());

    let mut groups: BTreeMap<String, Vec<(String, String, bool)>> = BTreeMap::new();
    let mut hidden_ui = 0usize;
    for tool in tools {
        let Some(name) = tool_name(tool) else {
            continue;
        };
        let description = tool
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let ui_only = is_ui_only(name);
        if cli_mode && ui_only {
            hidden_ui += 1;
            continue;
        }
        if group
            .as_deref()
            .is_some_and(|wanted| namespace(name) != wanted)
        {
            continue;
        }
        if let Some(term) = &search {
            let haystack = format!(
                "{} {}",
                name.to_ascii_lowercase(),
                description.to_ascii_lowercase()
            );
            if !haystack.contains(term) {
                continue;
            }
        }
        groups.entry(namespace(name).to_owned()).or_default().push((
            name.to_owned(),
            summary(description, SUMMARY_MAX),
            is_mutating(name),
        ));
    }
    let mut out = String::new();
    if groups.is_empty() {
        out.push_str("no tools match\n");
        out.push_str(LIST_HINT);
        out.push('\n');
        return out;
    }
    for (group, entries) in &groups {
        out.push_str(group);
        out.push_str(":\n");
        for (name, summary, mutating) in entries {
            let marker = if *mutating { " [mut]" } else { "" };
            if summary.is_empty() {
                out.push_str(&format!("  {name}{marker}\n"));
            } else {
                out.push_str(&format!("  {name}{marker} - {summary}\n"));
            }
        }
    }
    if hidden_ui > 0 {
        out.push_str(&format!(
            "{hidden_ui} UI-only tools hidden in CLI mode (ui.*, app.*).\n"
        ));
    }
    out.push_str(LIST_HINT);
    out.push('\n');
    out
}

/// Prints compact specs for one or more tools, batched in a single call.
///
/// Exits non-zero only when none of the requested names resolve; partial
/// success prints the resolved tools plus a warning per unknown name.
fn describe(
    names: &[String],
    scope: Option<String>,
    server: Option<String>,
    db: Option<PathBuf>,
    json: bool,
) -> Result<()> {
    let base = server_base_url(server);
    let scope = resolve_scope(scope, &base, db)?;
    let tools = fetch_tools(&scope, &base)?;
    let (resolved, unknown) = resolve_requested(&tools, names);
    if json {
        let payload = json!({
            "tools": resolved.iter().map(|tool| {
                let name = tool_name(tool).unwrap_or_default();
                json!({
                    "name": name,
                    "group": namespace(name),
                    "mutating": is_mutating(name),
                    "cliAvailable": !is_ui_only(name),
                    "description": tool.get("description").cloned().unwrap_or(Value::Null),
                    "inputSchema": tool.get("inputSchema").cloned().unwrap_or(Value::Null),
                })
            }).collect::<Vec<_>>(),
            "unknown": unknown.iter().map(|(name, suggestions)| json!({
                "name": name,
                "suggestions": suggestions,
            })).collect::<Vec<_>>(),
        });
        println!("{}", serde_json::to_string(&payload)?);
        if resolved.is_empty() {
            anyhow::bail!("no requested tools resolved");
        }
        return Ok(());
    }
    for tool in &resolved {
        print_description(tool);
    }
    for (name, suggestions) in &unknown {
        if suggestions.is_empty() {
            println!(
                "WARNING: Unknown tool \"{name}\". No close matches (run `fnscope tool list`)."
            );
        } else {
            println!(
                "WARNING: Unknown tool \"{name}\". Did you mean: {}?",
                suggestions.join(", ")
            );
        }
    }
    if resolved.is_empty() {
        anyhow::bail!("no requested tools resolved");
    }
    Ok(())
}

/// Resolves requested spellings against the catalog, keeping unknown names.
///
/// Exact, MCP-prefixed, underscore and unambiguous suffix forms all resolve
/// through the shared normalizer; unknown names carry up to three suggestions.
fn resolve_requested(
    tools: &[Value],
    names: &[String],
) -> (Vec<Value>, Vec<(String, Vec<String>)>) {
    let known: Vec<String> = tools
        .iter()
        .filter_map(tool_name)
        .map(str::to_owned)
        .collect();
    let mut resolved = Vec::new();
    let mut unknown = Vec::new();
    for raw in names {
        match resolve_tool_name(raw, &known) {
            Some(name) => {
                if let Some(tool) = tools
                    .iter()
                    .find(|tool| tool_name(tool) == Some(name.as_str()))
                {
                    resolved.push(tool.clone());
                }
            }
            None => unknown.push((raw.trim().to_owned(), suggestions(raw, &known))),
        }
    }
    (resolved, unknown)
}

/// Prints one compact tool spec: status, fields and a minimal example.
fn print_description(tool: &Value) {
    print!("{}", description_text(tool));
}

/// Renders one compact tool spec; pure so the format is unit-testable.
fn description_text(tool: &Value) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    let name = tool_name(tool).unwrap_or("?");
    let description = tool
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let ui_only = is_ui_only(name);
    let status = if ui_only {
        "unavailable in CLI"
    } else if is_mutating(name) {
        "mutating · blocked in plan mode"
    } else {
        "read-only"
    };
    let _ = writeln!(out, "=== {name} [{} · {status}] ===", namespace(name));
    if ui_only {
        out.push_str("Note: unavailable in CLI mode; switch to MCP or Both to use UI tools.\n");
    }
    let _ = writeln!(out, "{}", clip(description, DESCRIBE_MAX));
    let schema = tool
        .get("inputSchema")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let mut required = String::new();
    let mut optional = String::new();
    let required_fields = required_names(&schema);
    if let Some(properties) = schema.get("properties").and_then(Value::as_object) {
        for (field, property) in properties {
            let line = field_line(field, property);
            if required_fields.iter().any(|name| name == field) {
                required.push_str(&line);
            } else {
                optional.push_str(&line);
            }
        }
    }
    if !required.is_empty() {
        let _ = writeln!(out, "Required:\n{required}");
    }
    if !optional.is_empty() {
        let _ = writeln!(out, "Optional:\n{optional}");
    }
    if let Some(branches) = schema.get("anyOf").and_then(Value::as_array) {
        let options = branches
            .iter()
            .map(|branch| required_names(branch).join(" + "))
            .filter(|option| !option.is_empty())
            .collect::<Vec<_>>()
            .join(" | ");
        if !options.is_empty() {
            let _ = writeln!(out, "One of: {options}");
        }
    }
    let example = example_for(name)
        .map(str::to_owned)
        .unwrap_or_else(|| compact(&example_value(&schema, "")));
    let _ = writeln!(out, "Example:\n  {example}");
    let _ = writeln!(
        out,
        "Call: fnscope tool call {name} --json '<json>|@file|-'"
    );
    out.push('\n');
    out
}

/// One compact field line: `name: type (constraint) - note`.
fn field_line(name: &str, schema: &Value) -> String {
    let note = schema
        .get("description")
        .and_then(Value::as_str)
        .map(|text| clip(text, 90))
        .unwrap_or_default();
    let line = if note.is_empty() {
        format!("  {name}: {}", type_label(schema))
    } else {
        format!("  {name}: {} - {note}", type_label(schema))
    };
    format!("{line}\n")
}

/// Compact type with enums, formats, defaults and one level of nested shape.
fn type_label(schema: &Value) -> String {
    let mut label = match schema.get("type") {
        Some(Value::String(kind)) => kind.clone(),
        Some(Value::Array(kinds)) => kinds
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("|"),
        _ => "any".to_owned(),
    };
    if let Some(items) = schema.get("items") {
        label = format!("array<{}>", type_label(items));
    }
    if let Some(properties) = schema.get("properties").and_then(Value::as_object) {
        let required = required_names(schema);
        let inner = properties
            .keys()
            .map(|field| {
                if required.iter().any(|name| name == field) {
                    format!("{field}*")
                } else {
                    field.clone()
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        if !inner.is_empty() {
            label = format!("{label} {{{inner}}}");
        }
    }
    if let Some(values) = schema.get("enum").and_then(Value::as_array) {
        let values = values
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| compact(value))
            })
            .collect::<Vec<_>>()
            .join("|");
        label.push_str(&format!(" ({values})"));
    }
    if let Some(format) = schema.get("format").and_then(Value::as_str) {
        label.push_str(&format!(" (format: {format})"));
    }
    if let Some(default) = schema.get("default").filter(|value| !value.is_null()) {
        label.push_str(&format!(" (default: {})", compact(default)));
    }
    label
}

/// Required property names of one object schema.
fn required_names(schema: &Value) -> Vec<String> {
    schema
        .get("required")
        .and_then(Value::as_array)
        .map(|names| {
            names
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Builds a minimal example value for a schema, guided by the field name.
fn example_value(schema: &Value, key: &str) -> Value {
    if let Some(example) = schema.get("example") {
        return example.clone();
    }
    if let Some(constant) = schema.get("const") {
        return constant.clone();
    }
    if let Some(first) = schema
        .get("enum")
        .and_then(Value::as_array)
        .and_then(|v| v.first())
    {
        return first.clone();
    }
    for branch_key in ["anyOf", "oneOf"] {
        if schema.get("properties").is_none() {
            if let Some(branch) = schema
                .get(branch_key)
                .and_then(Value::as_array)
                .and_then(|branches| branches.first())
            {
                return example_value(branch, key);
            }
        }
    }
    match schema.get("type").and_then(Value::as_str) {
        Some("string") => json!(placeholder(key)),
        Some("integer") | Some("number") => json!(1),
        Some("boolean") => json!(true),
        Some("array") => {
            let item = schema.get("items").cloned().unwrap_or_else(|| json!({}));
            json!([example_value(&item, key)])
        }
        Some("object") | None if schema.get("properties").is_some() => object_example(schema),
        _ => Value::Null,
    }
}

/// Object example: every required property, plus the first `anyOf` branch's.
fn object_example(schema: &Value) -> Value {
    let properties = schema.get("properties").and_then(Value::as_object);
    let mut map = serde_json::Map::new();
    if let Some(properties) = properties {
        for name in required_names(schema) {
            if let Some(property) = properties.get(&name) {
                map.insert(name.clone(), example_value(property, &name));
            }
        }
    }
    for branch_key in ["anyOf", "oneOf"] {
        if let Some(branch) = schema
            .get(branch_key)
            .and_then(Value::as_array)
            .and_then(|branches| branches.first())
        {
            if let Some(properties) = branch.get("properties").and_then(Value::as_object) {
                for name in required_names(branch) {
                    if !map.contains_key(&name) {
                        if let Some(property) = properties.get(&name) {
                            map.insert(name.clone(), example_value(property, &name));
                        }
                    }
                }
            }
        }
    }
    Value::Object(map)
}

/// Typed placeholder for a required string field.
fn placeholder(key: &str) -> &'static str {
    let key = key.to_ascii_lowercase();
    if key.ends_with("schemaid") || key == "schemaid" {
        "sch_..."
    } else if key.ends_with("draftid") || key == "fnid" {
        "dfn_..."
    } else if key == "planid" {
        "plan_..."
    } else if key == "goalid" {
        "goal_..."
    } else if key == "annotationid" {
        "ann_..."
    } else if key.ends_with("path") {
        "src/example.ts"
    } else if key == "command" {
        "echo hi"
    } else if key == "code" {
        "return 1;"
    } else if key == "kind" {
        "function"
    } else if key == "view" {
        "story"
    } else if key == "name" || key == "title" {
        "Example"
    } else if key == "id" {
        "example_id"
    } else {
        "value"
    }
}

/// Up to three closest known names for an unknown spelling.
fn suggestions(raw: &str, known: &[String]) -> Vec<String> {
    let needle = raw.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    let segment = needle
        .rsplit(['.', '_'])
        .next()
        .unwrap_or(&needle)
        .to_owned();
    let mut scored: Vec<(usize, String)> = known
        .iter()
        .filter_map(|name| {
            let lower = name.to_ascii_lowercase();
            let score = if lower == needle {
                0
            } else if !segment.is_empty() && lower.ends_with(&format!(".{segment}")) {
                1
            } else if segment.len() >= 3 && lower.contains(&segment) {
                2
            } else {
                let distance = levenshtein(&needle, &lower);
                if distance <= 3 {
                    3 + distance
                } else {
                    return None;
                }
            };
            Some((score, name.clone()))
        })
        .collect();
    scored.sort();
    scored.dedup();
    if scored.is_empty() {
        // No close spelling: fall back to the requested namespace, if it exists.
        if let Some((namespace, _)) = needle.split_once('.') {
            let mut same: Vec<String> = known
                .iter()
                .filter(|name| {
                    name.to_ascii_lowercase()
                        .starts_with(&format!("{namespace}."))
                })
                .cloned()
                .collect();
            same.sort();
            return same.into_iter().take(3).collect();
        }
    }
    scored.into_iter().take(3).map(|(_, name)| name).collect()
}

/// Small edit distance for suggestion ranking.
fn levenshtein(left: &str, right: &str) -> usize {
    let left: Vec<char> = left.chars().collect();
    let right: Vec<char> = right.chars().collect();
    let mut previous: Vec<usize> = (0..=right.len()).collect();
    for (i, a) in left.iter().enumerate() {
        let mut current = vec![i + 1];
        for (j, b) in right.iter().enumerate() {
            let cost = if a == b { 0 } else { 1 };
            current.push(
                (previous[j + 1] + 1)
                    .min(current[j] + 1)
                    .min(previous[j] + cost),
            );
        }
        previous = current;
    }
    previous[right.len()]
}

/// Canonical name of one catalog entry.
fn tool_name(tool: &Value) -> Option<&str> {
    tool.get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
}

/// Namespace prefix of a canonical tool name; bare legacy names are "other".
fn namespace(name: &str) -> &str {
    name.split_once('.')
        .map(|(namespace, _)| namespace)
        .unwrap_or("other")
}

/// True for tools that only act on the live screen.
fn is_ui_only(name: &str) -> bool {
    name.starts_with("ui.") || name.starts_with("app.")
}

/// First sentence of a description, collapsed and clipped.
fn summary(description: &str, max: usize) -> String {
    let collapsed = description.split_whitespace().collect::<Vec<_>>().join(" ");
    let sentence = collapsed.split(". ").next().unwrap_or(&collapsed);
    clip(sentence.trim_end_matches('.'), max)
}

/// Char-safe clip with an ellipsis.
fn clip(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Compact one-line JSON.
fn compact(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "null".to_owned())
}

/// Calls one native tool and prints its observation.
fn call(
    name: &str,
    json_spec: Option<&str>,
    file: Option<&Path>,
    scope: Option<String>,
    server: Option<String>,
    db: Option<PathBuf>,
) -> Result<()> {
    let base = server_base_url(server);
    let scope = resolve_scope(scope, &base, db)?;
    let arguments = arguments(json_spec, file)?;
    let settings = defaults();
    let payload = call_payload(name, arguments, &settings.turn_mode, &settings.access);
    let (status, body) = active_server::dispatch_request(
        &base,
        "POST",
        &format!("/api/scopes/{scope}/agent/tools/call"),
        Some(&payload),
    )?;
    if status != 200 {
        anyhow::bail!(
            "tool {name} returned HTTP {status}: {}",
            server_error(&body)
        );
    }
    let ok = body.get("ok").and_then(Value::as_bool).unwrap_or(false);
    if let Some(summary) = body
        .get("summary")
        .and_then(Value::as_str)
        .filter(|summary| !summary.is_empty())
    {
        println!("{summary}");
    }
    // One compact line: scripts can pipe stdout straight into jq.
    if let Some(data) = body.get("data").filter(|data| !data.is_null()) {
        println!("{}", compact(data));
    }
    if !ok {
        let message = body
            .pointer("/error/message")
            .and_then(Value::as_str)
            .unwrap_or("tool call failed");
        anyhow::bail!("{message}");
    }
    Ok(())
}

/// One step of a `tool batch`: a tool, its arguments and an optional alias.
#[derive(Clone, Debug, PartialEq)]
struct BatchStep {
    /// Name the step's observation data is bound to (`$alias.path`).
    alias: Option<String>,
    /// Canonical or resolvable tool name.
    tool: String,
    /// Arguments, interpolated just before the call runs.
    args: Value,
}

/// Runs an ordered array of tool calls over the dispatcher, binding ids as it goes.
///
/// Each call goes through the same REST route (and the same plan-mode/access
/// checks) as `tool call`; the first failure stops the batch with a non-zero exit.
fn batch(
    json_spec: Option<&str>,
    file: Option<&Path>,
    scope: Option<String>,
    server: Option<String>,
    db: Option<PathBuf>,
) -> Result<()> {
    let base = server_base_url(server);
    let scope = resolve_scope(scope, &base, db)?;
    let steps = batch_calls(json_spec, file)?;
    let settings = defaults();
    let mut aliases: BTreeMap<String, Value> = BTreeMap::new();
    let total = steps.len();
    for (index, step) in steps.iter().enumerate() {
        let number = index + 1;
        let args = interpolate(&step.args, &aliases)?;
        let payload = call_payload(&step.tool, args, &settings.turn_mode, &settings.access);
        let (status, body) = active_server::dispatch_request(
            &base,
            "POST",
            &format!("/api/scopes/{scope}/agent/tools/call"),
            Some(&payload),
        )?;
        if status != 200 {
            println!(
                "[{number}/{total}] {} FAILED: HTTP {status} {}",
                step.tool,
                server_error(&body)
            );
            anyhow::bail!("batch stopped at step {number} ({})", step.tool);
        }
        let ok = body.get("ok").and_then(Value::as_bool).unwrap_or(false);
        let summary = body
            .get("summary")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if !ok {
            let message = body
                .pointer("/error/message")
                .and_then(Value::as_str)
                .unwrap_or(summary);
            println!("[{number}/{total}] {} FAILED: {message}", step.tool);
            anyhow::bail!("batch stopped at step {number} ({})", step.tool);
        }
        let bound = step
            .alias
            .as_ref()
            .map(|alias| format!(" (as {alias})"))
            .unwrap_or_default();
        println!("[{number}/{total}] {} ok {summary}{bound}", step.tool);
        if let Some(alias) = &step.alias {
            aliases.insert(
                alias.clone(),
                body.get("data").cloned().unwrap_or(Value::Null),
            );
        }
    }
    Ok(())
}

/// Reads and validates the batch array from `--json`, `--file` or stdin.
fn batch_calls(json_spec: Option<&str>, file: Option<&Path>) -> Result<Vec<BatchStep>> {
    batch_calls_with(json_spec, file, &mut std::io::stdin())
}

/// Testable form of [`batch_calls`] with an injected stdin.
fn batch_calls_with(
    json_spec: Option<&str>,
    file: Option<&Path>,
    stdin: &mut dyn Read,
) -> Result<Vec<BatchStep>> {
    let spec = match (json_spec, file) {
        (Some(spec), _) => spec.to_owned(),
        (None, Some(file)) if file == Path::new("-") => "-".to_owned(),
        (None, Some(file)) => format!("@{}", file.display()),
        (None, None) => anyhow::bail!("batch needs --json <array>, --json - or --file <path>"),
    };
    let text = input::read_spec(&spec, stdin)?;
    let value: Value = serde_json::from_str(text.trim()).context("batch input must be JSON")?;
    parse_batch(value)
}

/// Validates one batch array into ordered steps.
fn parse_batch(value: Value) -> Result<Vec<BatchStep>> {
    let items = value
        .as_array()
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("batch input must be a JSON array of tool calls"))?;
    if items.is_empty() {
        anyhow::bail!("batch input is empty");
    }
    let mut seen = BTreeSet::new();
    items
        .into_iter()
        .enumerate()
        .map(|(index, item)| {
            let number = index + 1;
            let object = item
                .as_object()
                .ok_or_else(|| anyhow::anyhow!("step {number} must be an object"))?;
            let tool = object
                .get("tool")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|tool| !tool.is_empty())
                .ok_or_else(|| anyhow::anyhow!("step {number} is missing `tool`"))?
                .to_owned();
            let alias = object
                .get("as")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|alias| !alias.is_empty())
                .map(str::to_owned);
            if let Some(alias) = &alias {
                if !seen.insert(alias.clone()) {
                    anyhow::bail!("step {number} reuses alias `{alias}`");
                }
            }
            let args = object.get("args").cloned().unwrap_or_else(|| json!({}));
            if !args.is_object() {
                anyhow::bail!("step {number} `args` must be a JSON object");
            }
            Ok(BatchStep { alias, tool, args })
        })
        .collect()
}

/// Substitutes `$alias.path` references in strings, recursively through args.
fn interpolate(value: &Value, aliases: &BTreeMap<String, Value>) -> Result<Value> {
    match value {
        Value::String(text) => interpolate_text(text, aliases),
        Value::Array(items) => Ok(Value::Array(
            items
                .iter()
                .map(|item| interpolate(item, aliases))
                .collect::<Result<Vec<_>>>()?,
        )),
        Value::Object(map) => Ok(Value::Object(
            map.iter()
                .map(|(key, item)| Ok((key.clone(), interpolate(item, aliases)?)))
                .collect::<Result<serde_json::Map<_, _>>>()?,
        )),
        other => Ok(other.clone()),
    }
}

/// Resolves one string: a whole-string reference keeps its JSON type.
fn interpolate_text(text: &str, aliases: &BTreeMap<String, Value>) -> Result<Value> {
    let Some(rest) = text.strip_prefix('$') else {
        return Ok(Value::String(text.to_owned()));
    };
    let (alias, path) = rest.split_once('.').unwrap_or((rest, ""));
    let Some(bound) = aliases.get(alias) else {
        // Not a reference (for example the literal "$schema"): leave it alone.
        return Ok(Value::String(text.to_owned()));
    };
    if path.is_empty() {
        return Ok(bound.clone());
    }
    lookup_path(bound, path).ok_or_else(|| {
        anyhow::anyhow!(
            "unknown reference `{text}`; `{alias}` returned: {}",
            available_keys(bound)
        )
    })
}

/// Walks a dotted path through objects and array indices.
fn lookup_path(root: &Value, path: &str) -> Option<Value> {
    let mut current = root;
    for segment in path.split('.').filter(|segment| !segment.is_empty()) {
        current = match current {
            Value::Object(map) => map.get(segment)?,
            Value::Array(items) => items.get(segment.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(current.clone())
}

/// Top-level keys of a bound value, for an actionable unknown-reference error.
fn available_keys(value: &Value) -> String {
    match value {
        Value::Object(map) => map.keys().cloned().collect::<Vec<_>>().join(", "),
        Value::Array(items) => format!("array of {}", items.len()),
        other => compact(other),
    }
}

/// Server base URL: `--server`, `FNSCOPE_SERVER_URL`, then the loopback default.
pub(crate) fn server_base_url(server: Option<String>) -> String {
    resolve_server_url(server, defaults().server_url.clone())
}

/// Pure form of [`server_base_url`] so precedence is testable without env mutation.
fn resolve_server_url(flag: Option<String>, env: Option<String>) -> String {
    flag.or(env)
        .unwrap_or_else(|| DEFAULT_SERVER_URL.to_owned())
        .trim_end_matches('/')
        .to_owned()
}

/// Resolves one scope id: flag, `FNSCOPE_SCOPE`, then the running server's default.
pub(crate) fn resolve_scope(
    scope: Option<String>,
    base_url: &str,
    db: Option<PathBuf>,
) -> Result<String> {
    let scope = scope
        .or_else(|| defaults().scope.clone())
        .or_else(|| {
            active_server::resolve(db.as_deref())
                .and_then(|server| active_server::default_scope(server.port))
        })
        .or_else(|| active_server::default_scope_at(base_url));
    let Some(scope) = scope else {
        anyhow::bail!(
            "--scope is required: pass --scope ID, set FNSCOPE_SCOPE, or start the workspace server"
        );
    };
    let scope = scope.trim().to_owned();
    if !fnscope_server::is_valid_scope_id(&scope) {
        anyhow::bail!("invalid scope id {scope:?}: expected [a-z0-9][a-z0-9-]*");
    }
    Ok(scope)
}

/// Builds the dispatcher request body; mode and access come from the turn environment.
pub(crate) fn call_payload(name: &str, arguments: Value, mode: &str, access: &str) -> Value {
    json!({
        "name": name,
        "arguments": arguments,
        "mode": mode,
        "access": access,
    })
}

/// Reads tool arguments from `--json`, `--file`, or nothing (an empty object).
fn arguments(json_spec: Option<&str>, file: Option<&Path>) -> Result<Value> {
    arguments_with(json_spec, file, &mut std::io::stdin())
}

/// Testable form of [`arguments`] with an injected stdin.
fn arguments_with(
    json_spec: Option<&str>,
    file: Option<&Path>,
    stdin: &mut dyn Read,
) -> Result<Value> {
    let spec = match (json_spec, file) {
        (Some(spec), _) => spec.to_owned(),
        (None, Some(file)) if file == Path::new("-") => "-".to_owned(),
        (None, Some(file)) => format!("@{}", file.display()),
        (None, None) => return Ok(json!({})),
    };
    let text = input::read_spec(&spec, stdin)?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(json!({}));
    }
    let value: Value = serde_json::from_str(trimmed).context("tool arguments must be JSON")?;
    if !value.is_object() {
        anyhow::bail!("tool arguments must be a JSON object");
    }
    Ok(value)
}

/// Pulls a readable message out of a server error body.
pub(crate) fn server_error(body: &Value) -> String {
    body.get("error")
        .and_then(Value::as_str)
        .or_else(|| body.pointer("/error/message").and_then(Value::as_str))
        .map(str::to_owned)
        .unwrap_or_else(|| body.to_string().chars().take(400).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        io::Cursor,
        time::{SystemTime, UNIX_EPOCH},
    };

    /// A uniquely named temp directory that cleans itself up.
    struct TestDir(PathBuf);

    impl TestDir {
        fn new(label: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "fnscope-tool-{label}-{}-{nanos}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("create temp dir");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn server_url_precedence_is_flag_then_env_then_loopback() {
        assert_eq!(
            resolve_server_url(
                Some("http://127.0.0.1:4311/".to_owned()),
                Some("http://127.0.0.1:4312".to_owned())
            ),
            "http://127.0.0.1:4311"
        );
        assert_eq!(
            resolve_server_url(None, Some("http://127.0.0.1:4312".to_owned())),
            "http://127.0.0.1:4312"
        );
        assert_eq!(resolve_server_url(None, None), DEFAULT_SERVER_URL);
    }

    #[test]
    fn call_payload_carries_name_arguments_mode_and_access() {
        let payload = call_payload("goal.get", json!({ "goalId": "goal_1" }), "plan", "limited");
        assert_eq!(payload["name"], "goal.get");
        assert_eq!(payload["arguments"]["goalId"], "goal_1");
        assert_eq!(payload["mode"], "plan");
        assert_eq!(payload["access"], "limited");
    }

    #[test]
    fn arguments_accept_inline_file_and_stdin() {
        let mut stdin = Cursor::new(String::new());
        assert_eq!(
            arguments_with(Some(r#"{"goalId":"g1"}"#), None, &mut stdin).expect("inline"),
            json!({ "goalId": "g1" })
        );

        let dir = TestDir::new("args-file");
        let file = dir.path().join("args.json");
        fs::write(&file, r#"{"planId":"p1"}"#).expect("write");
        let mut stdin = Cursor::new(String::new());
        assert_eq!(
            arguments_with(None, Some(&file), &mut stdin).expect("file"),
            json!({ "planId": "p1" })
        );

        let mut stdin = Cursor::new(r#"{"annotationId":"a1"}"#.to_owned());
        assert_eq!(
            arguments_with(Some("-"), None, &mut stdin).expect("stdin"),
            json!({ "annotationId": "a1" })
        );
    }

    #[test]
    fn arguments_default_to_empty_and_reject_non_objects() {
        let mut stdin = Cursor::new(String::new());
        assert_eq!(
            arguments_with(None, None, &mut stdin).expect("empty"),
            json!({})
        );

        let mut stdin = Cursor::new(String::new());
        assert_eq!(
            arguments_with(Some("[]"), None, &mut stdin)
                .expect_err("array")
                .to_string(),
            "tool arguments must be a JSON object"
        );

        let mut stdin = Cursor::new(String::new());
        assert!(arguments_with(Some("{not json"), None, &mut stdin).is_err());
    }

    #[test]
    fn compact_summaries_are_one_sentence_and_clipped() {
        assert_eq!(summary("List saved plans.", 24), "List saved plans");
        assert_eq!(
            summary(
                "Create or replace a goal-driven plan. Patches are ordered.",
                12
            ),
            "Create or r…"
        );
        assert_eq!(summary("", 24), "");
    }

    #[test]
    fn type_labels_collapse_nested_shapes_and_constraints() {
        let schema = json!({
            "type": "object",
            "properties": {
                "view": { "type": "string", "enum": ["story", "map"] },
                "items": { "type": "array", "items": { "type": "string" } }
            },
            "required": ["view"]
        });
        assert_eq!(type_label(&schema), "object {items, view*}");
        assert_eq!(
            type_label(&json!({ "type": ["string", "null"] })),
            "string|null"
        );
        assert_eq!(
            type_label(&json!({ "type": "string", "enum": ["a", "b"], "format": "id" })),
            "string (a|b) (format: id)"
        );
    }

    #[test]
    fn examples_fill_required_fields_and_first_any_of_branch() {
        let schema = json!({
            "type": "object",
            "properties": {
                "fnId": { "type": "string" },
                "kind": { "type": "string" }
            },
            "required": ["fnId", "kind"],
            "anyOf": [
                { "required": ["targetSchemaId"], "properties": { "targetSchemaId": { "type": "string" } } }
            ]
        });
        assert_eq!(
            example_value(&schema, ""),
            json!({ "fnId": "dfn_...", "kind": "function", "targetSchemaId": "sch_..." })
        );
    }

    #[test]
    fn suggestions_rank_suffix_then_prefix_then_distance() {
        let known: Vec<String> = [
            "blueprint.upsertSchema",
            "blueprint.upsertDraft",
            "blueprint.listSchemas",
            "goal.list",
        ]
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
        assert_eq!(
            suggestions("upsertSchema", &known),
            vec!["blueprint.upsertSchema".to_owned()]
        );
        assert!(suggestions("goal.listt", &known).contains(&"goal.list".to_owned()));
        assert!(suggestions("zzz.zzz", &known).is_empty());
    }

    #[test]
    fn names_group_by_namespace_in_sorted_order() {
        let tools = vec![
            json!({ "name": "plan.upsert" }),
            json!({ "name": "goal.get" }),
            json!({ "name": "plan.get" }),
            json!({ "name": "goal.get" }),
            json!({ "name": "legacy_tool" }),
            json!({ "description": "no name" }),
        ];
        let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for tool in &tools {
            if let Some(name) = tool_name(tool) {
                groups
                    .entry(namespace(name).to_owned())
                    .or_default()
                    .push(name.to_owned());
            }
        }
        assert_eq!(
            groups.keys().cloned().collect::<Vec<_>>(),
            vec!["goal".to_owned(), "other".to_owned(), "plan".to_owned()]
        );
        assert_eq!(
            groups["plan"],
            vec!["plan.upsert".to_owned(), "plan.get".to_owned()]
        );
    }

    #[test]
    fn server_errors_prefer_the_error_field_then_the_message() {
        assert_eq!(
            server_error(&json!({ "error": "unknown scope" })),
            "unknown scope"
        );
        assert_eq!(
            server_error(&json!({ "error": { "message": "plan mode blocks writes" } })),
            "plan mode blocks writes"
        );
    }

    #[test]
    fn description_text_is_compact_and_surfaces_any_of() {
        let edge = json!({
            "name": "blueprint.wireEdge",
            "description": "Wire it.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "fnId": { "type": "string" },
                    "kind": { "type": "string" },
                    "targetSchemaId": { "type": "string" }
                },
                "required": ["fnId", "kind"],
                "anyOf": [{ "required": ["targetSchemaId"] }]
            }
        });
        let text = description_text(&edge);
        assert!(text.contains("[blueprint · mutating · blocked in plan mode]"));
        assert!(text.contains("One of: targetSchemaId"));
        assert!(text.contains("Example:"));
        assert!(text.contains("Call: fnscope tool call blueprint.wireEdge"));
        assert!(!text.contains("additionalProperties"));
        assert!(!text.contains("$schema"));

        let ui = description_text(&json!({
            "name": "ui.switchView",
            "description": "Switch.",
            "inputSchema": {
                "type": "object",
                "properties": { "view": { "type": "string", "enum": ["story", "map"] } },
                "required": ["view"]
            }
        }));
        assert!(ui.contains("unavailable in CLI"));
        assert!(ui.contains("view: string (story|map)"));
    }

    #[test]
    fn compact_list_stays_under_the_budget_and_has_no_schemas() {
        let tools: Vec<Value> = fnscope_server::agent::catalog::tools()
            .iter()
            .map(|spec| {
                json!({
                    "name": spec.name,
                    "description": spec.description,
                    "inputSchema": spec.parameters,
                })
            })
            .collect();
        let text = render_list(&tools, false, None, None);
        assert!(
            text.chars().count() <= 3_000,
            "compact list is {} chars",
            text.chars().count()
        );
        assert!(!text.contains("inputSchema"));
        assert!(text.contains("blueprint:"));
        assert!(text.contains("blueprint.upsertSchema [mut]"));
        assert!(text.ends_with(&format!("{LIST_HINT}\n")));

        let group = render_list(&tools, false, Some("plan"), None);
        assert!(group.contains("plan:"));
        assert!(!group.contains("goal.get"));
        let search = render_list(&tools, false, None, Some("ANNOTATION.REPLY"));
        assert!(search.contains("annotation.reply"));
        assert!(!search.contains("plan.upsert"));

        // CLI mode hides UI-only tools and counts them.
        let cli = render_list(&tools, true, None, None);
        assert!(cli.contains("UI-only tools hidden in CLI mode"));
        assert!(!cli.contains("ui.switchView"));
        assert!(!cli.contains("app.focus"));
    }

    #[test]
    fn describe_resolution_is_batched_and_reports_partial_success() {
        let tools = vec![
            json!({"name":"blueprint.upsertSchema","description":"Create or update a schema."}),
            json!({"name":"blueprint.upsertDraft","description":"Create or update a draft."}),
            json!({"name":"plan.upsert","description":"Save a plan."}),
        ];
        let names: Vec<String> = [
            "upsertSchema",
            "blueprint_upsertDraft",
            "fnscope_plan_upsert",
            "blueprint.addUser",
        ]
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
        let (resolved, unknown) = resolve_requested(&tools, &names);
        assert_eq!(
            resolved
                .iter()
                .filter_map(|tool| tool["name"].as_str())
                .collect::<Vec<_>>(),
            vec![
                "blueprint.upsertSchema",
                "blueprint.upsertDraft",
                "plan.upsert"
            ]
        );
        assert_eq!(unknown.len(), 1);
        assert_eq!(unknown[0].0, "blueprint.addUser");
        assert!(unknown[0].1.contains(&"blueprint.upsertSchema".to_owned()));
    }

    #[test]
    fn batch_parsing_requires_tool_unique_aliases_and_object_args() {
        let steps = parse_batch(json!([
            {"as": "user", "tool": "blueprint.upsertSchema", "args": {"schema": {"name": "User"}}},
            {"tool": "goal.list"}
        ]))
        .expect("batch");
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0].alias.as_deref(), Some("user"));
        assert_eq!(steps[1].args, json!({}));
        assert!(parse_batch(json!({})).is_err());
        assert!(parse_batch(json!([])).is_err());
        assert!(parse_batch(json!([{ "args": {} }])).is_err());
        assert!(parse_batch(json!([
            {"tool": "a"},
            {"tool": "b", "as": "x"},
            {"tool": "c", "as": "x"}
        ]))
        .is_err());
        assert!(parse_batch(json!([{ "tool": "a", "args": [] }])).is_err());
    }

    #[test]
    fn batch_interpolates_aliases_and_keeps_literals() {
        let mut aliases = BTreeMap::new();
        aliases.insert(
            "user".to_owned(),
            json!({"schemaId": "sch_1", "tags": ["a", "b"], "meta": {"ok": true}}),
        );
        let args = json!({
            "schema": {
                "name": "Wallet",
                "relations": [{"targetSchemaId": "$user.schemaId", "kind": "belongsTo"}]
            },
            "ids": ["$user.schemaId", "$user.meta.ok"],
            "literal": "$schema",
            "count": 2
        });
        let resolved = interpolate(&args, &aliases).expect("resolve");
        assert_eq!(
            resolved["schema"]["relations"][0]["targetSchemaId"],
            "sch_1"
        );
        assert_eq!(resolved["ids"], json!(["sch_1", true]));
        assert_eq!(resolved["literal"], "$schema");
        assert_eq!(resolved["count"], 2);
        assert!(interpolate(&json!("$user.nope"), &aliases).is_err());
        // An unknown alias is a literal, not a reference.
        assert_eq!(
            interpolate(&json!("$missing.path"), &aliases).expect("literal"),
            json!("$missing.path")
        );
        assert_eq!(
            interpolate(&json!("$user.tags.1"), &aliases).expect("index"),
            json!("b")
        );
        assert_eq!(
            interpolate(&json!("$user"), &aliases).expect("whole"),
            aliases["user"]
        );
    }

    #[test]
    fn batch_reads_inline_file_and_stdin() {
        let mut stdin = Cursor::new(String::new());
        let steps =
            batch_calls_with(Some(r#"[{"tool":"goal.list"}]"#), None, &mut stdin).expect("inline");
        assert_eq!(steps[0].tool, "goal.list");

        let dir = TestDir::new("batch-file");
        let file = dir.path().join("batch.json");
        fs::write(&file, r#"[{"tool":"plan.list","args":{}}]"#).expect("write");
        let mut stdin = Cursor::new(String::new());
        assert_eq!(
            batch_calls_with(None, Some(&file), &mut stdin).expect("file")[0].tool,
            "plan.list"
        );

        let mut stdin = Cursor::new(r#"[{"tool":"skill.list"}]"#.to_owned());
        assert_eq!(
            batch_calls_with(Some("-"), None, &mut stdin).expect("stdin")[0].tool,
            "skill.list"
        );

        let mut stdin = Cursor::new(String::new());
        assert!(batch_calls_with(None, None, &mut stdin).is_err());
    }
}

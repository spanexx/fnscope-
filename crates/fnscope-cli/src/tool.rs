//! `fnscope tool` commands: the native dispatcher over the running workspace server.
//!
//! CLI tool mode reaches every MCP tool through the same two REST routes the
//! bridge uses, so names, schemas and observations never drift between hosts.

use std::{
    io::Read,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use serde_json::{json, Value};

use crate::{active_server, cli::ToolCommands, defaults, input};

/// Loopback server used when neither `--server` nor `FNSCOPE_SERVER_URL` is set.
const DEFAULT_SERVER_URL: &str = "http://127.0.0.1:4310";

/// Runs one `fnscope tool` subcommand.
pub fn run(command: ToolCommands) -> Result<()> {
    match command {
        ToolCommands::List {
            scope,
            server,
            db,
            json,
        } => list(scope, server, db, json),
        ToolCommands::Call {
            name,
            json,
            file,
            scope,
            server,
            db,
        } => call(&name, json.as_deref(), file.as_deref(), scope, server, db),
    }
}

/// Lists the native tools for one scope.
fn list(
    scope: Option<String>,
    server: Option<String>,
    db: Option<PathBuf>,
    json: bool,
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
        println!("{}", serde_json::to_string(&body)?);
        return Ok(());
    }
    let tools = body
        .get("tools")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if tools.is_empty() {
        println!("no tools");
        return Ok(());
    }
    for (namespace, names) in group_names(&tools) {
        println!("{namespace}");
        for name in names {
            println!("  {name}");
        }
    }
    Ok(())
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
    // Only the observation's data is printed: the catalog never rides along.
    if let Some(data) = body.get("data").filter(|data| !data.is_null()) {
        if json_spec.is_some() {
            println!("{}", serde_json::to_string_pretty(data)?);
        } else {
            println!("{}", serde_json::to_string(data)?);
        }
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

/// Server base URL: `--server`, `FNSCOPE_SERVER_URL`, then the loopback default.
fn server_base_url(server: Option<String>) -> String {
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
fn resolve_scope(scope: Option<String>, base_url: &str, db: Option<PathBuf>) -> Result<String> {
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
fn call_payload(name: &str, arguments: Value, mode: &str, access: &str) -> Value {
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

/// Groups canonical tool names by namespace, sorted for stable output.
fn group_names(tools: &[Value]) -> Vec<(String, Vec<String>)> {
    let mut groups: std::collections::BTreeMap<String, Vec<String>> =
        std::collections::BTreeMap::new();
    for tool in tools {
        let Some(name) = tool
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
        else {
            continue;
        };
        // Every native name is `namespace.tool`; a legacy bare name is filed under
        // "other" instead of repeating itself as its own namespace.
        let namespace = match name.split_once('.') {
            Some((namespace, _)) => namespace,
            None => "other",
        };
        groups
            .entry(namespace.to_owned())
            .or_default()
            .push(name.to_owned());
    }
    groups
        .into_iter()
        .map(|(namespace, mut names)| {
            names.sort();
            names.dedup();
            (namespace, names)
        })
        .collect()
}

/// Pulls a readable message out of a server error body.
fn server_error(body: &Value) -> String {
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
    fn names_group_by_namespace_in_sorted_order() {
        let tools = vec![
            json!({ "name": "plan.upsert" }),
            json!({ "name": "goal.get" }),
            json!({ "name": "plan.get" }),
            json!({ "name": "goal.get" }),
            json!({ "name": "legacy_tool" }),
            json!({ "description": "no name" }),
        ];
        let groups = group_names(&tools);
        assert_eq!(
            groups,
            vec![
                ("goal".to_owned(), vec!["goal.get".to_owned()]),
                ("other".to_owned(), vec!["legacy_tool".to_owned()]),
                (
                    "plan".to_owned(),
                    vec!["plan.get".to_owned(), "plan.upsert".to_owned()]
                ),
            ]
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
}

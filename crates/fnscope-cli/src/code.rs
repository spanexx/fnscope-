//! `fnscope code`: one Code Mode script over the running workspace server.
//!
//! Code Mode is one MCP tool (`code.run`) whose script drives the rest of the
//! catalog inside the server. This command is the thin CLI face of that tool: it
//! reads a script (or the full arguments object), posts it to the same
//! dispatcher route `fnscope tool call` uses, and prints the returned value plus
//! the nested call log. The script runs in the server's Code Mode runner, never
//! in the CLI process.

use std::{
    io::Read,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use serde_json::{json, Value};

use crate::{active_server, defaults, input, tool};

/// Runs one `fnscope code` request.
pub fn run(
    script: Option<PathBuf>,
    json_spec: Option<String>,
    language: String,
    scope: Option<String>,
    server: Option<String>,
    db: Option<PathBuf>,
) -> Result<()> {
    let base = tool::server_base_url(server);
    let scope = tool::resolve_scope(scope, &base, db)?;
    let arguments = code_arguments(
        script.as_deref(),
        json_spec.as_deref(),
        &language,
        &mut std::io::stdin(),
    )?;
    let settings = defaults();
    let payload = tool::call_payload("code.run", arguments, &settings.turn_mode, &settings.access);
    let (status, body) = active_server::dispatch_request(
        &base,
        "POST",
        &format!("/api/scopes/{scope}/agent/tools/call"),
        Some(&payload),
    )?;
    if status != 200 {
        anyhow::bail!(
            "code.run returned HTTP {status}: {}",
            tool::server_error(&body)
        );
    }
    print!("{}", render_result(&body));
    if body.get("ok").and_then(Value::as_bool) != Some(true) {
        let message = body
            .pointer("/error/message")
            .and_then(Value::as_str)
            .unwrap_or("code.run failed");
        anyhow::bail!("{message}");
    }
    Ok(())
}

/// Builds the `code.run` arguments from `--script` or an explicit `--json` object.
fn code_arguments(
    script: Option<&Path>,
    json_spec: Option<&str>,
    language: &str,
    stdin: &mut dyn Read,
) -> Result<Value> {
    if let Some(spec) = json_spec {
        let text = input::read_spec(spec, stdin)?;
        let trimmed = text.trim();
        if trimmed.is_empty() {
            anyhow::bail!("code arguments are empty");
        }
        let value: Value = serde_json::from_str(trimmed).context("code arguments must be JSON")?;
        if !value.is_object() {
            anyhow::bail!("code arguments must be a JSON object");
        }
        return Ok(value);
    }
    let Some(script) = script else {
        anyhow::bail!("code needs --script <FILE> or --json <JSON|@FILE|->");
    };
    let text = input::read_file(script, stdin)?;
    if text.trim().is_empty() {
        anyhow::bail!("the script is empty");
    }
    // Code Mode executes JavaScript only; normalize the friendly short forms and
    // reject TypeScript here, before a script is posted to the server runner.
    let language = match language.trim().to_ascii_lowercase().as_str() {
        "" | "javascript" | "js" => "javascript",
        "typescript" | "ts" => anyhow::bail!(
            "Code Mode executes JavaScript only; TypeScript is not supported (got `{language}`)"
        ),
        other => anyhow::bail!("language must be javascript, got `{other}`"),
    };
    Ok(json!({ "code": text, "language": language }))
}

/// Renders one `code.run` observation as its summary, script value and call log.
fn render_result(body: &Value) -> String {
    let mut lines = Vec::new();
    if let Some(summary) = body
        .get("summary")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
    {
        lines.push(summary.to_owned());
    }
    let data = body.get("data").unwrap_or(&Value::Null);
    if let Some(result) = data.get("result").filter(|value| !value.is_null()) {
        lines.push(format!("result: {}", compact(result)));
    }
    if let Some(calls) = data.get("calls").and_then(Value::as_array) {
        for call in calls {
            lines.push(format!("  {}", render_call(call)));
        }
    }
    if let Some(error) = body.pointer("/error/message").and_then(Value::as_str) {
        lines.push(format!("error: {error}"));
    }
    if lines.is_empty() {
        return format!("{}\n", compact(body));
    }
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

/// One nested call line: `tool ok 12ms - summary`.
fn render_call(call: &Value) -> String {
    let name = call.get("tool").and_then(Value::as_str).unwrap_or("?");
    let ok = call.get("ok").and_then(Value::as_bool).unwrap_or(false);
    let ms = call.get("durationMs").and_then(Value::as_u64).unwrap_or(0);
    let summary = call.get("summary").and_then(Value::as_str).unwrap_or("");
    let status = if ok { "ok" } else { "FAILED" };
    if summary.is_empty() {
        format!("{name} {status} {ms}ms")
    } else {
        format!("{name} {status} {ms}ms - {summary}")
    }
}

/// Compact one-line JSON for readable CLI output.
fn compact(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "null".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn arguments_come_from_a_script_or_an_explicit_json_object() {
        let mut stdin = Cursor::new(b"return 1;".to_vec());
        let from_script =
            code_arguments(Some(Path::new("-")), None, "js", &mut stdin).expect("script");
        assert_eq!(
            from_script,
            json!({ "code": "return 1;", "language": "javascript" })
        );

        let mut stdin = Cursor::new(Vec::<u8>::new());
        let from_json = code_arguments(
            None,
            Some(r#"{"code":"return 2"}"#),
            "javascript",
            &mut stdin,
        )
        .expect("json");
        assert_eq!(from_json, json!({ "code": "return 2" }));

        let mut stdin = Cursor::new(Vec::<u8>::new());
        let error = code_arguments(None, None, "javascript", &mut stdin).expect_err("missing");
        assert!(error.to_string().contains("--script"));
    }

    #[test]
    fn typescript_is_rejected_because_code_mode_runs_javascript_only() {
        for language in ["ts", "typescript", "TS", " TypeScript "] {
            let mut stdin = Cursor::new(b"return 1;".to_vec());
            let error = code_arguments(Some(Path::new("-")), None, language, &mut stdin)
                .expect_err(language);
            assert!(
                error.to_string().contains("JavaScript only"),
                "{language}: {error}"
            );
        }
        for language in ["", "js", "JavaScript", " javascript "] {
            let mut stdin = Cursor::new(b"return 1;".to_vec());
            let args =
                code_arguments(Some(Path::new("-")), None, language, &mut stdin).expect(language);
            assert_eq!(args["language"], "javascript", "{language}");
        }
        let mut stdin = Cursor::new(b"return 1;".to_vec());
        let error = code_arguments(Some(Path::new("-")), None, "python", &mut stdin)
            .expect_err("unsupported");
        assert!(error.to_string().contains("language must be javascript"));
    }

    #[test]
    fn a_code_observation_renders_its_value_and_call_log() {
        let body = json!({
            "ok": true,
            "summary": "ran code: 2 call(s) in 31ms",
            "data": {
                "result": { "schemaId": "sch_1" },
                "calls": [
                    { "tool": "blueprint.upsertSchema", "ok": true, "durationMs": 12, "summary": "saved User" },
                    { "tool": "workspace.generateCode", "ok": false, "durationMs": 19, "summary": "blocked" }
                ]
            },
            "error": null
        });
        let text = render_result(&body);
        assert!(text.contains("ran code: 2 call(s) in 31ms"), "{text}");
        assert!(text.contains(r#"result: {"schemaId":"sch_1"}"#), "{text}");
        assert!(
            text.contains("blueprint.upsertSchema ok 12ms - saved User"),
            "{text}"
        );
        assert!(
            text.contains("workspace.generateCode FAILED 19ms - blocked"),
            "{text}"
        );
        assert_eq!(
            render_result(&json!({
                "ok": false,
                "summary": "tool code.run is not available",
                "data": null,
                "error": { "kind": "not_found", "message": "not here" }
            })),
            "tool code.run is not available\nerror: not here\n"
        );
    }

    #[test]
    fn the_code_subcommand_parses_script_and_json_forms() {
        use crate::cli::{Cli, Commands};
        use clap::Parser;

        let cli = Cli::try_parse_from([
            "fnscope",
            "code",
            "--script",
            "run.mjs",
            "--language",
            "javascript",
            "--scope",
            "project-demo",
            "--server",
            "http://127.0.0.1:4311",
        ])
        .expect("code parses");
        match cli.command.expect("subcommand") {
            Commands::Code {
                script,
                json,
                language,
                scope,
                server,
                ..
            } => {
                assert_eq!(script.as_deref(), Some(Path::new("run.mjs")));
                assert!(json.is_none());
                assert_eq!(language, "javascript");
                assert_eq!(scope.as_deref(), Some("project-demo"));
                assert_eq!(server.as_deref(), Some("http://127.0.0.1:4311"));
            }
            other => panic!("expected code, got {other:?}"),
        }
        assert!(
            Cli::try_parse_from(["fnscope", "code", "--script", "a.mjs", "--json", "{}"]).is_err(),
            "--script and --json conflict"
        );
    }
}

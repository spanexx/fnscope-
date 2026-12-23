//! Model Context Protocol (MCP) server over stdio.
//!
//! JSON-RPC 2.0, newline-delimited: one request per line, one response per line.
//! stdout is reserved for protocol frames; every diagnostic goes to stderr.

use std::io::{self, BufRead, Write};
use std::path::PathBuf;

use anyhow::{Context, Result};
use fnscope_model::{DraftFnRecord, ProjectBlueprint, SchemaRecord};
use fnscope_store::{
    CreateDraftOutcome, CreateSchemaOutcome, DeleteDraftOutcome, DeleteSchemaOutcome, Store,
};
use serde_json::{json, Value};

use crate::active_server::{self, ActiveServer};

/// MCP protocol revision this server advertises.
const PROTOCOL_VERSION: &str = "2025-06-18";

/// JSON-RPC parse error code.
const PARSE_ERROR: i64 = -32700;
/// JSON-RPC method-not-found code.
const METHOD_NOT_FOUND: i64 = -32601;
/// JSON-RPC invalid-params code.
const INVALID_PARAMS: i64 = -32602;

/// Handles one newline-terminated JSON-RPC line, returning the response line when any.
///
/// Notifications (no `id`) produce `None`. `store` is the local store and `remote`
/// names an already-running server to forward tool calls to; when `remote` is set,
/// every tool goes over that server's HTTP routes instead of the local store.
#[cfg(test)]
pub fn handle_line(store: &Store, remote: Option<&ActiveServer>, line: &str) -> Option<String> {
    handle_line_with_scope(store, remote, None, line)
}

/// Handles one JSON-RPC line while optionally exposing native tools for one scope.
pub fn handle_line_with_scope(
    store: &Store,
    remote: Option<&ActiveServer>,
    scope: Option<&str>,
    line: &str,
) -> Option<String> {
    let value: Value = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(error) => {
            return Some(rpc_error(
                None,
                PARSE_ERROR,
                &format!("parse error: {error}"),
            ));
        }
    };
    let Some(method) = value.get("method").and_then(|method| method.as_str()) else {
        // Not a request (a response or an unknown frame); nothing to answer.
        return None;
    };
    let Some(id) = value.get("id") else {
        // A notification carries no id and expects no response.
        return None;
    };
    Some(dispatch(
        store,
        remote,
        scope,
        method,
        value.get("params"),
        id,
    ))
}

/// Routes a request to its handler and builds the JSON-RPC response.
fn dispatch(
    store: &Store,
    remote: Option<&ActiveServer>,
    scope: Option<&str>,
    method: &str,
    params: Option<&Value>,
    id: &Value,
) -> String {
    match method {
        "initialize" => respond(
            id,
            json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "fnscope", "version": env!("CARGO_PKG_VERSION") },
            }),
        ),
        "ping" => respond(id, json!({})),
        "tools/list" => respond(id, tools_list(scope, remote)),
        "tools/call" => match tool_request(params) {
            Ok((name, arguments)) => respond(
                id,
                tool_result(call_tool(store, remote, scope, &name, arguments)),
            ),
            Err(message) => rpc_error(Some(id), INVALID_PARAMS, &message),
        },
        _ => rpc_error(
            Some(id),
            METHOD_NOT_FOUND,
            &format!("unknown method: {method}"),
        ),
    }
}

/// Extracts the tool name and argument object from a `tools/call` params value.
fn tool_request(params: Option<&Value>) -> std::result::Result<(String, Value), String> {
    let Some(params) = params else {
        return Err("tools/call requires a params object".to_owned());
    };
    let name = params
        .get("name")
        .and_then(|name| name.as_str())
        .ok_or_else(|| "tools/call requires a tool name".to_owned())?;
    let arguments = match params.get("arguments") {
        Some(arguments) if arguments.is_object() => arguments.clone(),
        Some(_) => return Err("tools/call arguments must be an object".to_owned()),
        None => json!({}),
    };
    Ok((name.to_owned(), arguments))
}

/// Executes one tool against the active server (when set) or the local store.
fn call_tool(
    store: &Store,
    remote: Option<&ActiveServer>,
    scope: Option<&str>,
    name: &str,
    arguments: Value,
) -> Result<Value> {
    // In Code Mode the server exposes only `code.run`; reject a legacy name
    // here instead of running a local/HTTP tool behind the code gate.
    if let (Some(server), Some(scope_id)) = (remote, scope) {
        if let Some(error) = code_mode_tool_rejection(name, code_mode_only(server, scope_id)) {
            anyhow::bail!("{error}");
        }
    }
    match name {
        "create_project" => match remote {
            Some(server) => remote_create_project(store, server.port, arguments),
            None => local_create_project(store, arguments),
        },
        "get_project_blueprint" => match remote {
            Some(server) => remote_get_blueprint(server.port, arguments),
            None => local_get_blueprint(store, arguments),
        },
        "list_projects" => match remote {
            Some(server) => remote_list_projects(server.port),
            None => local_list_projects(store),
        },
        "probe_environment" => match remote {
            Some(server) => active_server::get_json(server.port, "/api/env/probe"),
            None => local_probe(),
        },
        "list_schemas" => schema_list(store, remote, &arguments),
        "list_schema_links" => schema_links(store, remote, &arguments),
        "create_schema" => schema_create(store, remote, &arguments),
        "update_schema" => schema_update(store, remote, &arguments),
        "delete_schema" => schema_delete(store, remote, &arguments),
        "list_drafts" => draft_list(store, remote, &arguments),
        "create_draft" => draft_create(store, remote, &arguments),
        "update_draft" => draft_update(store, remote, &arguments),
        "delete_draft" => draft_delete(store, remote, &arguments),
        "check_blueprint" => blueprint_check(store, remote, &arguments),
        "generate_code" => generate_code(store, remote, &arguments),
        other => match (remote, scope) {
            (Some(server), Some(scope_id)) => native_tool_call(server, scope_id, other, arguments),
            _ => anyhow::bail!("unknown tool: {name}"),
        },
    }
}

/// Forwards one native fnscope tool call to the active server's MCP bridge.
fn native_tool_call(
    server: &ActiveServer,
    scope_id: &str,
    name: &str,
    arguments: Value,
) -> Result<Value> {
    let payload = json!({ "name": name, "arguments": arguments });
    let (status, body) = active_server::scoped_request(
        server.port,
        "POST",
        &format!("/api/scopes/{scope_id}/agent/tools/call"),
        Some(&payload),
    )?;
    if status != 200 {
        anyhow::bail!(
            "native tool {name} failed (HTTP {status}): {}",
            tool_error(&body)
        );
    }
    if body.get("ok").and_then(Value::as_bool) == Some(true) {
        return Ok(body);
    }
    anyhow::bail!("{}", body)
}

/// Creates a project through the active server's HTTP route.
///
/// An older server without the create route falls back to the local store and asks
/// that server to refresh, so a shared workspace still sees the project.
fn remote_create_project(store: &Store, port: u16, arguments: Value) -> Result<Value> {
    let payload = create_payload_from_arguments(&arguments)?;
    match active_server::create_remote(port, &payload) {
        Ok((_scope_id, body)) => Ok(body),
        Err(error) => {
            // A server that died, or predates the route, degrades to the shared store.
            eprintln!("active server create failed ({error}); using the local store");
            let created = local_create_project(store, arguments)?;
            let _ = active_server::refresh_remote(port);
            Ok(created)
        }
    }
}

/// Reads the active server's scope list and normalizes it to the local tool shape.
fn remote_list_projects(port: u16) -> Result<Value> {
    let value = active_server::get_json(port, "/api/scopes")?;
    let projects: Vec<Value> = value
        .get("scopes")
        .and_then(|scopes| scopes.as_array())
        .map(|scopes| {
            scopes
                .iter()
                .map(|scope| {
                    json!({
                        "id": scope.get("id").cloned().unwrap_or(Value::Null),
                        "name": scope.get("label").cloned().unwrap_or(Value::Null),
                        "path": scope.get("rootDir").cloned().unwrap_or(Value::Null),
                        "functionCount": scope.get("functionCount").cloned().unwrap_or(Value::Null),
                        "fileCount": scope.get("fileCount").cloned().unwrap_or(Value::Null),
                        "blueprint": scope.get("blueprint").cloned().unwrap_or(Value::Null),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(json!({ "projects": projects }))
}

/// Creates a project in the local store and returns the shared response shape.
fn local_create_project(store: &Store, arguments: Value) -> Result<Value> {
    let blueprint = blueprint_from_arguments(&arguments)?;
    let path = absolute_path(&arguments)?;
    let summary = store.create_project(&path, &blueprint)?;
    let scope_id = fnscope_server::scope_id_for_root(&summary.root);
    Ok(json!({
        "ok": true,
        "scopeId": scope_id,
        "project": serde_json::to_value(&blueprint)?,
    }))
}

/// Builds the wire payload for `POST /api/workspace/create` from tool arguments.
fn create_payload_from_arguments(arguments: &Value) -> Result<Value> {
    let path = absolute_path(arguments)?;
    let blueprint = blueprint_from_arguments(arguments)?;
    let mut payload = json!({
        "path": path.to_string_lossy(),
        "name": &blueprint.name,
        "language": &blueprint.language,
    });
    if let Some(value) = &blueprint.framework {
        payload["framework"] = json!(value);
    }
    if let Some(value) = &blueprint.database {
        payload["database"] = json!(value);
    }
    if let Some(value) = &blueprint.notes {
        payload["notes"] = json!(value);
    }
    Ok(payload)
}

/// Reads and validates a blueprint from tool arguments.
fn blueprint_from_arguments(arguments: &Value) -> Result<ProjectBlueprint> {
    let blueprint = ProjectBlueprint {
        name: required_string(arguments, "name")?,
        language: required_string(arguments, "language")?,
        framework: optional_string(arguments, "framework"),
        database: optional_string(arguments, "database"),
        notes: optional_string(arguments, "notes"),
    }
    .normalized();
    blueprint.validate().map_err(anyhow::Error::msg)?;
    Ok(blueprint)
}

/// Reads the blueprint for a path from the active server.
fn remote_get_blueprint(port: u16, arguments: Value) -> Result<Value> {
    let path = absolute_path(&arguments)?;
    active_server::get_json(
        port,
        &format!(
            "/api/workspace/blueprint?path={}",
            percent_encode(&path.to_string_lossy())
        ),
    )
}

/// Reads the blueprint for a path from the local store.
fn local_get_blueprint(store: &Store, arguments: Value) -> Result<Value> {
    let path = absolute_path(&arguments)?;
    match store.blueprint(&path)? {
        Some(blueprint) => {
            let root = fnscope_store::canonical_root(&path)?;
            let scope_id = fnscope_server::scope_id_for_root(&root);
            Ok(json!({
                "ok": true,
                "scopeId": scope_id.clone(),
                "project": serde_json::to_value(&blueprint)?,
            }))
        }
        None => anyhow::bail!("no blueprint for {}", path.display()),
    }
}

/// Lists every project in the local store with its stable scope id.
fn local_list_projects(store: &Store) -> Result<Value> {
    let projects: Vec<Value> = store
        .list_projects()?
        .into_iter()
        .map(|project| {
            let name = if project.label.trim().is_empty() {
                project.display_root.trim().to_owned()
            } else {
                project.label.trim().to_owned()
            };
            json!({
                "id": fnscope_server::scope_id_for_root(&project.root),
                "name": name,
                "path": project.root,
                "functionCount": project.function_count,
                "fileCount": project.file_count,
            })
        })
        .collect();
    Ok(json!({ "projects": projects }))
}

/// Reports the local PATH probe in the shared runtimes shape.
fn local_probe() -> Result<Value> {
    let runtimes: Vec<Value> = fnscope_server::env_probe::probe()
        .iter()
        .map(|runtime| {
            json!({
                "id": &runtime.id,
                "label": &runtime.label,
                "command": &runtime.command,
                "ready": runtime.ready,
                "version": &runtime.version,
            })
        })
        .collect();
    Ok(json!({ "ok": true, "runtimes": runtimes }))
}

/// Resolves a tool's `scopeId` or `path` to a scope id and local project root.
fn schema_target(store: &Store, arguments: &Value) -> Result<(String, Option<PathBuf>)> {
    let path = optional_string(arguments, "path");
    let scope_id = optional_string(arguments, "scopeId");
    match (path, scope_id) {
        (Some(path), None) => {
            let path =
                std::path::absolute(PathBuf::from(&path)).unwrap_or_else(|_| PathBuf::from(&path));
            let root = fnscope_store::canonical_root(&path)
                .with_context(|| format!("project folder {path:?} is not readable"))?;
            Ok((
                fnscope_server::scope_id_for_root(&root),
                Some(PathBuf::from(root)),
            ))
        }
        (None, Some(scope_id)) => {
            let root = store
                .list_projects()?
                .into_iter()
                .find(|project| fnscope_server::scope_id_for_root(&project.root) == scope_id)
                .map(|project| PathBuf::from(project.root));
            Ok((scope_id, root))
        }
        _ => anyhow::bail!("provide exactly one of scopeId or path"),
    }
}

/// Reads the `schema` object from tool arguments.
fn schema_from_arguments(arguments: &Value) -> Result<SchemaRecord> {
    let value = arguments
        .get("schema")
        .ok_or_else(|| anyhow::anyhow!("schema is required"))?;
    if !value.is_object() {
        anyhow::bail!("schema must be an object");
    }
    let schema: SchemaRecord =
        serde_json::from_value(value.clone()).context("schema is not a valid SchemaRecord")?;
    Ok(schema.normalized())
}

/// Reports whether a failed status means the route is absent on an older server.
///
/// A 404 on a scope the live server lists is an absent route; a 404 on a scope the
/// server does not list is a real unknown-scope answer and must be surfaced.
fn route_missing(server: &ActiveServer, scope_id: &str, status: u16) -> bool {
    match status {
        405 => true,
        404 => active_server::scope_exists(server.port, scope_id) != Some(false),
        _ => false,
    }
}

/// Builds a readable error from a server body, including delete referrers.
fn tool_error(value: &Value) -> String {
    let mut text = value
        .get("error")
        .and_then(|error| error.as_str())
        .unwrap_or("schema request failed")
        .to_owned();
    let names: Vec<String> = value
        .get("referrers")
        .and_then(|referrers| referrers.as_array())
        .map(|referrers| {
            referrers
                .iter()
                .filter_map(|referrer| {
                    let name = referrer.get("name").and_then(|name| name.as_str())?;
                    let relations = referrer
                        .get("relationIds")
                        .and_then(|ids| ids.as_array())
                        .map(|ids| {
                            ids.iter()
                                .filter_map(|id| id.as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        })
                        .unwrap_or_default();
                    Some(format!("{name} ({relations})"))
                })
                .collect()
        })
        .unwrap_or_default();
    if !names.is_empty() {
        text.push_str(&format!(" (referenced by {})", names.join(", ")));
    }
    text
}

/// Lists schemas through the active server or the local store.
fn schema_list(store: &Store, remote: Option<&ActiveServer>, arguments: &Value) -> Result<Value> {
    let (scope_id, root) = schema_target(store, arguments)?;
    if let Some(server) = remote {
        match active_server::scoped_request(
            server.port,
            "GET",
            &format!("/api/scopes/{scope_id}/schemas"),
            None,
        ) {
            Ok((200, body)) => return Ok(body),
            Ok((status, body)) if !route_missing(server, &scope_id, status) => {
                anyhow::bail!("schema list failed (HTTP {status}): {}", tool_error(&body));
            }
            _ => {}
        }
    }
    let Some(root) = root else {
        anyhow::bail!("no local project for scope {scope_id}")
    };
    let schemas = store.list_schemas(&root)?;
    Ok(json!({ "ok": true, "schemas": schemas }))
}

/// Lists function-to-schema links through the active server or the local store.
fn schema_links(store: &Store, remote: Option<&ActiveServer>, arguments: &Value) -> Result<Value> {
    let (scope_id, root) = schema_target(store, arguments)?;
    if let Some(server) = remote {
        let (status, body) = active_server::scoped_request(
            server.port,
            "GET",
            &format!("/api/scopes/{scope_id}/schema-links"),
            None,
        )?;
        if status == 200 {
            return Ok(body);
        }
        anyhow::bail!("schema links failed (HTTP {status}): {}", tool_error(&body));
    }
    let Some(root) = root else {
        anyhow::bail!("no local project for scope {scope_id}")
    };
    let links = store.schema_links(&root)?;
    Ok(json!({ "links": links }))
}

/// Creates a schema through the active server or the local store.
fn schema_create(store: &Store, remote: Option<&ActiveServer>, arguments: &Value) -> Result<Value> {
    let (scope_id, root) = schema_target(store, arguments)?;
    let mut schema = schema_from_arguments(arguments)?;
    schema.ensure_ids();
    schema.validate().map_err(anyhow::Error::msg)?;
    let payload = serde_json::to_value(&schema)?;
    if let Some(server) = remote {
        match active_server::scoped_request(
            server.port,
            "POST",
            &format!("/api/scopes/{scope_id}/schemas"),
            Some(&payload),
        ) {
            Ok((200, body)) => return Ok(body),
            Ok((status, body)) if !route_missing(server, &scope_id, status) => {
                anyhow::bail!(
                    "schema create failed (HTTP {status}): {}",
                    tool_error(&body)
                );
            }
            _ => {}
        }
    }
    let Some(root) = root else {
        anyhow::bail!("no local project for scope {scope_id}")
    };
    match store.create_schema(&root, &schema)? {
        CreateSchemaOutcome::Created(schema) => Ok(json!({ "ok": true, "schema": schema })),
        CreateSchemaOutcome::Duplicate => {
            anyhow::bail!("schema id {} already exists", schema.id)
        }
    }
}

/// Replaces a schema through the active server or the local store.
fn schema_update(store: &Store, remote: Option<&ActiveServer>, arguments: &Value) -> Result<Value> {
    let (scope_id, root) = schema_target(store, arguments)?;
    let mut schema = schema_from_arguments(arguments)?;
    if schema.id.is_empty() {
        anyhow::bail!("schema update requires schema.id");
    }
    schema.ensure_ids();
    schema.validate().map_err(anyhow::Error::msg)?;
    let payload = serde_json::to_value(&schema)?;
    if let Some(server) = remote {
        match active_server::scoped_request(
            server.port,
            "PUT",
            &format!("/api/scopes/{scope_id}/schemas/{}", schema.id),
            Some(&payload),
        ) {
            Ok((200, body)) => return Ok(body),
            Ok((status, body)) if !route_missing(server, &scope_id, status) => {
                anyhow::bail!(
                    "schema update failed (HTTP {status}): {}",
                    tool_error(&body)
                );
            }
            _ => {}
        }
    }
    let Some(root) = root else {
        anyhow::bail!("no local project for scope {scope_id}")
    };
    if store.get_schema(&root, &schema.id)?.is_none() {
        anyhow::bail!("schema not found: {}", schema.id);
    }
    let updated = store.upsert_schema(&root, &schema)?;
    Ok(json!({ "ok": true, "schema": updated }))
}

/// Deletes a schema through the active server or the local store.
fn schema_delete(store: &Store, remote: Option<&ActiveServer>, arguments: &Value) -> Result<Value> {
    let (scope_id, root) = schema_target(store, arguments)?;
    let schema_id = required_string(arguments, "schemaId")?;
    if let Some(server) = remote {
        match active_server::scoped_request(
            server.port,
            "DELETE",
            &format!("/api/scopes/{scope_id}/schemas/{schema_id}"),
            None,
        ) {
            Ok((200, body)) => return Ok(body),
            Ok((status, body)) if !route_missing(server, &scope_id, status) => {
                anyhow::bail!(
                    "schema delete failed (HTTP {status}): {}",
                    tool_error(&body)
                );
            }
            _ => {}
        }
    }
    let Some(root) = root else {
        anyhow::bail!("no local project for scope {scope_id}")
    };
    match store.delete_schema(&root, &schema_id)? {
        DeleteSchemaOutcome::Deleted(schema) => Ok(json!({ "ok": true, "deleted": schema.id })),
        DeleteSchemaOutcome::NotFound => anyhow::bail!("schema not found: {schema_id}"),
        DeleteSchemaOutcome::Referenced { schemas, drafts } => {
            let mut names: Vec<String> = schemas
                .iter()
                .map(|referrer| format!("{} ({})", referrer.name, referrer.relation_ids.join(", ")))
                .collect();
            names.extend(
                drafts.iter().map(|referrer| {
                    format!("{} ({})", referrer.name, referrer.edge_ids.join(", "))
                }),
            );
            anyhow::bail!("schema is referenced by {}", names.join(", "))
        }
    }
}

/// Reads the `draft` object from tool arguments.
fn draft_from_arguments(arguments: &Value) -> Result<DraftFnRecord> {
    let value = arguments
        .get("draft")
        .ok_or_else(|| anyhow::anyhow!("draft is required"))?;
    if !value.is_object() {
        anyhow::bail!("draft must be an object");
    }
    let draft: DraftFnRecord =
        serde_json::from_value(value.clone()).context("draft is not a valid DraftFnRecord")?;
    Ok(draft.normalized())
}

/// Lists drafts through the active server or the local store.
fn draft_list(store: &Store, remote: Option<&ActiveServer>, arguments: &Value) -> Result<Value> {
    let (scope_id, root) = schema_target(store, arguments)?;
    if let Some(server) = remote {
        match active_server::scoped_request(
            server.port,
            "GET",
            &format!("/api/scopes/{scope_id}/drafts"),
            None,
        ) {
            Ok((200, body)) => return Ok(body),
            Ok((status, body)) if !route_missing(server, &scope_id, status) => {
                anyhow::bail!("draft list failed (HTTP {status}): {}", tool_error(&body));
            }
            _ => {}
        }
    }
    let Some(root) = root else {
        anyhow::bail!("no local project for scope {scope_id}")
    };
    let drafts = store.list_drafts(&root)?;
    Ok(json!({ "drafts": drafts }))
}

/// Creates a draft through the active server or the local store.
fn draft_create(store: &Store, remote: Option<&ActiveServer>, arguments: &Value) -> Result<Value> {
    let (scope_id, root) = schema_target(store, arguments)?;
    let mut draft = draft_from_arguments(arguments)?;
    draft.ensure_ids();
    draft.validate().map_err(anyhow::Error::msg)?;
    let payload = serde_json::to_value(&draft)?;
    if let Some(server) = remote {
        match active_server::scoped_request(
            server.port,
            "POST",
            &format!("/api/scopes/{scope_id}/drafts"),
            Some(&payload),
        ) {
            Ok((201, body)) | Ok((200, body)) => return Ok(body),
            Ok((status, body)) if !route_missing(server, &scope_id, status) => {
                anyhow::bail!("draft create failed (HTTP {status}): {}", tool_error(&body));
            }
            _ => {}
        }
    }
    let Some(root) = root else {
        anyhow::bail!("no local project for scope {scope_id}")
    };
    match store.create_draft(&root, &draft)? {
        CreateDraftOutcome::Created(draft) => Ok(json!({ "draft": draft })),
        CreateDraftOutcome::Duplicate => {
            anyhow::bail!("draft id {} already exists", draft.id)
        }
    }
}

/// Replaces a draft through the active server or the local store.
fn draft_update(store: &Store, remote: Option<&ActiveServer>, arguments: &Value) -> Result<Value> {
    let (scope_id, root) = schema_target(store, arguments)?;
    let mut draft = draft_from_arguments(arguments)?;
    if draft.id.is_empty() {
        anyhow::bail!("draft update requires draft.id");
    }
    draft.ensure_ids();
    draft.validate().map_err(anyhow::Error::msg)?;
    let payload = serde_json::to_value(&draft)?;
    if let Some(server) = remote {
        match active_server::scoped_request(
            server.port,
            "PUT",
            &format!("/api/scopes/{scope_id}/drafts/{}", draft.id),
            Some(&payload),
        ) {
            Ok((200, body)) => return Ok(body),
            Ok((status, body)) if !route_missing(server, &scope_id, status) => {
                anyhow::bail!("draft update failed (HTTP {status}): {}", tool_error(&body));
            }
            _ => {}
        }
    }
    let Some(root) = root else {
        anyhow::bail!("no local project for scope {scope_id}")
    };
    if store.get_draft(&root, &draft.id)?.is_none() {
        anyhow::bail!("draft not found: {}", draft.id);
    }
    let updated = store.upsert_draft(&root, &draft)?;
    Ok(json!({ "draft": updated }))
}

/// Deletes a draft through the active server or the local store.
fn draft_delete(store: &Store, remote: Option<&ActiveServer>, arguments: &Value) -> Result<Value> {
    let (scope_id, root) = schema_target(store, arguments)?;
    let fn_id = required_string(arguments, "fnId")?;
    if let Some(server) = remote {
        match active_server::scoped_request(
            server.port,
            "DELETE",
            &format!("/api/scopes/{scope_id}/drafts/{fn_id}"),
            None,
        ) {
            Ok((200, body)) => return Ok(body),
            Ok((status, body)) if !route_missing(server, &scope_id, status) => {
                anyhow::bail!("draft delete failed (HTTP {status}): {}", tool_error(&body));
            }
            _ => {}
        }
    }
    let Some(root) = root else {
        anyhow::bail!("no local project for scope {scope_id}")
    };
    match store.delete_draft(&root, &fn_id)? {
        DeleteDraftOutcome::Deleted(draft) => Ok(json!({ "ok": true, "deleted": draft.id })),
        DeleteDraftOutcome::NotFound => anyhow::bail!("draft not found: {fn_id}"),
    }
}

/// Runs the deterministic gap-check through the active server or the local store.
fn blueprint_check(
    store: &Store,
    remote: Option<&ActiveServer>,
    arguments: &Value,
) -> Result<Value> {
    let (scope_id, root) = schema_target(store, arguments)?;
    if let Some(server) = remote {
        match active_server::scoped_request(
            server.port,
            "POST",
            &format!("/api/scopes/{scope_id}/blueprint/check"),
            None,
        ) {
            Ok((200, body)) => return Ok(body),
            Ok((status, body)) if !route_missing(server, &scope_id, status) => {
                anyhow::bail!(
                    "blueprint check failed (HTTP {status}): {}",
                    tool_error(&body)
                );
            }
            _ => {}
        }
    }
    let Some(root) = root else {
        anyhow::bail!("no local project for scope {scope_id}")
    };
    let snapshot = store.blueprint_snapshot(&root)?;
    Ok(serde_json::to_value(fnscope_core::check_blueprint(
        &snapshot,
    ))?)
}

/// Plans or applies code generation through the active server or the local store.
fn generate_code(store: &Store, remote: Option<&ActiveServer>, arguments: &Value) -> Result<Value> {
    let (scope_id, root) = schema_target(store, arguments)?;
    let dry_run = arguments
        .get("dryRun")
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    let overwrite = arguments
        .get("overwrite")
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    let payload = json!({ "dryRun": dry_run, "overwrite": overwrite });
    if let Some(server) = remote {
        match active_server::scoped_request(
            server.port,
            "POST",
            &format!("/api/scopes/{scope_id}/generate"),
            Some(&payload),
        ) {
            Ok((200, body)) => return Ok(body),
            Ok((409, body)) => {
                anyhow::bail!("generate blocked (HTTP 409): {}", tool_error(&body))
            }
            Ok((status, body)) if !route_missing(server, &scope_id, status) => {
                anyhow::bail!("generate failed (HTTP {status}): {}", tool_error(&body))
            }
            _ => {}
        }
    }
    let Some(root) = root else {
        anyhow::bail!("no local project for scope {scope_id}")
    };
    let snapshot = store.blueprint_snapshot(&root)?;
    let input = fnscope_core::GenerateInput {
        root: &root,
        blueprint: snapshot.blueprint.as_ref(),
        schemas: &snapshot.schemas,
        drafts: &snapshot.drafts,
        overwrite,
    };
    let mut plan = fnscope_core::plan_generation(&input)?;
    if !dry_run {
        let all_blocked = !plan.files.is_empty()
            && plan.created == 0
            && plan.updated == 0
            && plan.blocked == plan.files.len();
        if all_blocked {
            anyhow::bail!("every generated file is blocked; pass overwrite=true");
        }
        fnscope_core::apply_generation(&input, &plan)?;
        plan.applied = true;
        let options = fnscope_core::ScanOptions {
            target_dir: root.clone(),
            ..Default::default()
        };
        let (graph, _) = fnscope_core::scan(
            &options,
            std::path::Path::new("."),
            chrono::Utc::now().to_rfc3339(),
        )?;
        let display_root = root
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .unwrap_or(".")
            .to_owned();
        store.upsert_graph(&root, &display_root, "", "", &graph)?;
    }
    Ok(serde_json::to_value(&plan)?)
}

/// Reads a required, non-empty string argument.
fn required_string(arguments: &Value, key: &str) -> Result<String> {
    arguments
        .get(key)
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| anyhow::anyhow!("{key} is required"))
}

/// Reads a required path argument and makes it independent of either process's cwd.
fn absolute_path(arguments: &Value) -> Result<PathBuf> {
    let path = required_string(arguments, "path")?;
    Ok(std::path::absolute(&path).unwrap_or_else(|_| PathBuf::from(path)))
}

/// Reads an optional, trimmed, non-empty string argument.
fn optional_string(arguments: &Value, key: &str) -> Option<String> {
    arguments
        .get(key)
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// Wraps a tool outcome in the MCP content result shape.
fn tool_result(outcome: Result<Value>) -> Value {
    match outcome {
        Ok(value) => json!({
            "content": [{ "type": "text", "text": value.to_string() }],
            "isError": false,
        }),
        Err(error) => json!({
            "content": [{ "type": "text", "text": error.to_string() }],
            "isError": true,
        }),
    }
}

/// Builds a successful JSON-RPC response echoing the request id.
fn respond(id: &Value, result: Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string()
}

/// Builds a JSON-RPC error response; a missing id is reported as null.
fn rpc_error(id: Option<&Value>, code: i64, message: &str) -> String {
    match id {
        Some(id) => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": code, "message": message },
        })
        .to_string(),
        None => json!({
            "jsonrpc": "2.0",
            "id": null,
            "error": { "code": code, "message": message },
        })
        .to_string(),
    }
}

/// Returns the legacy tool list plus the native catalog for an active scope.
///
/// When the active server runs Code Mode its catalog is exactly one `code.run`,
/// so it replaces the legacy list instead of being merged into it.
fn tools_list(scope: Option<&str>, remote: Option<&ActiveServer>) -> Value {
    let mut value = json!({
        "tools": [
            {
                "name": "create_project",
                "description": "Create a project and record its intended stack before any code exists.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Filesystem path for the new project folder." },
                        "name": { "type": "string", "description": "Single-component project name." },
                        "language": { "type": "string" },
                        "framework": { "type": "string" },
                        "database": { "type": "string" },
                        "notes": { "type": "string" }
                    },
                    "required": ["path", "name", "language"]
                }
            },
            {
                "name": "get_project_blueprint",
                "description": "Read the intended stack recorded for an existing project.",
                "inputSchema": {
                    "type": "object",
                    "properties": { "path": { "type": "string" } },
                    "required": ["path"]
                }
            },
            {
                "name": "list_projects",
                "description": "List every project in the workspace.",
                "inputSchema": { "type": "object", "properties": {} }
            },
            {
                "name": "probe_environment",
                "description": "Report which language runtimes are available on PATH.",
                "inputSchema": { "type": "object", "properties": {} }
            },
            {
                "name": "list_schemas",
                "description": "List every language-neutral schema in one project.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "scopeId": { "type": "string", "description": "Scope id from list_projects." },
                        "path": { "type": "string", "description": "Project folder." }
                    },
                    "anyOf": [{ "required": ["scopeId"] }, { "required": ["path"] }]
                }
            },
            {
                "name": "list_schema_links",
                "description": "List function-to-schema touchpoints inferred by the last scan.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "scopeId": { "type": "string", "description": "Scope id from list_projects." },
                        "path": { "type": "string", "description": "Project folder." }
                    },
                    "anyOf": [{ "required": ["scopeId"] }, { "required": ["path"] }]
                }
            },
            {
                "name": "create_schema",
                "description": "Create a schema with fields and relations in one project.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "scopeId": { "type": "string" },
                        "path": { "type": "string" },
                        "schema": { "type": "object" }
                    },
                    "anyOf": [{ "required": ["scopeId"] }, { "required": ["path"] }],
                    "required": ["schema"]
                }
            },
            {
                "name": "update_schema",
                "description": "Replace one schema's fields and relations; the body must carry its id.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "scopeId": { "type": "string" },
                        "path": { "type": "string" },
                        "schema": { "type": "object" }
                    },
                    "anyOf": [{ "required": ["scopeId"] }, { "required": ["path"] }],
                    "required": ["schema"]
                }
            },
            {
                "name": "delete_schema",
                "description": "Delete a schema while no other schema points at it.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "scopeId": { "type": "string" },
                        "path": { "type": "string" },
                        "schemaId": { "type": "string" }
                    },
                    "anyOf": [{ "required": ["scopeId"] }, { "required": ["path"] }],
                    "required": ["schemaId"]
                }
            },
            {
                "name": "list_drafts",
                "description": "List every draft function in one project, in creation order.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "scopeId": { "type": "string", "description": "Scope id from list_projects." },
                        "path": { "type": "string", "description": "Project folder." }
                    },
                    "anyOf": [{ "required": ["scopeId"] }, { "required": ["path"] }]
                }
            },
            {
                "name": "create_draft",
                "description": "Create a draft function with inputs, steps and schema edges.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "scopeId": { "type": "string" },
                        "path": { "type": "string" },
                        "draft": { "type": "object" }
                    },
                    "anyOf": [{ "required": ["scopeId"] }, { "required": ["path"] }],
                    "required": ["draft"]
                }
            },
            {
                "name": "update_draft",
                "description": "Replace one draft's inputs, steps and edges; the body must carry its id.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "scopeId": { "type": "string" },
                        "path": { "type": "string" },
                        "draft": { "type": "object" }
                    },
                    "anyOf": [{ "required": ["scopeId"] }, { "required": ["path"] }],
                    "required": ["draft"]
                }
            },
            {
                "name": "delete_draft",
                "description": "Delete one draft function and its child rows.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "scopeId": { "type": "string" },
                        "path": { "type": "string" },
                        "fnId": { "type": "string" }
                    },
                    "anyOf": [{ "required": ["scopeId"] }, { "required": ["path"] }],
                    "required": ["fnId"]
                }
            },
            {
                "name": "check_blueprint",
                "description": "Audit a project's blueprint, schemas and drafts for deterministic gaps.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "scopeId": { "type": "string", "description": "Scope id from list_projects." },
                        "path": { "type": "string", "description": "Project folder." }
                    },
                    "anyOf": [{ "required": ["scopeId"] }, { "required": ["path"] }]
                }
            },
            {
                "name": "generate_code",
                "description": "Plan or write framework source files from the blueprint; dryRun writes nothing and overwrite replaces unowned files.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "scopeId": { "type": "string", "description": "Scope id from list_projects." },
                        "path": { "type": "string", "description": "Project folder." },
                        "dryRun": { "type": "boolean" },
                        "overwrite": { "type": "boolean" }
                    },
                    "anyOf": [{ "required": ["scopeId"] }, { "required": ["path"] }]
                }
            }
        ]
    });
    if let (Some(scope_id), Some(server)) = (scope, remote) {
        match native_tools(server, scope_id) {
            Ok(native_tools) => {
                if let Some(tools) = value
                    .get_mut("tools")
                    .and_then(|tools| tools.as_array_mut())
                {
                    merge_native_tools(tools, native_tools);
                }
            }
            Err(error) => {
                eprintln!("fnscope mcp: native tools unavailable for {scope_id}: {error}");
            }
        }
    }
    value
}

/// Fetches the active server's native tool catalog for one scope.
fn native_tools(server: &ActiveServer, scope_id: &str) -> Result<Vec<Value>> {
    let value = active_server::get_json(
        server.port,
        &format!("/api/scopes/{}/agent/tools", percent_encode(scope_id)),
    )?;
    Ok(value
        .get("tools")
        .and_then(|tools| tools.as_array())
        .cloned()
        .unwrap_or_default())
}

/// True when the catalog is exactly Code Mode's single `code.run`.
fn code_mode_only_tools(tools: &[Value]) -> bool {
    tools.len() == 1 && tools[0].get("name").and_then(Value::as_str) == Some("code.run")
}

/// True when the active server runs Code Mode for this scope.
///
/// An unreachable catalog keeps the legacy path: the actual tool call reports
/// the transport error, so a probe failure must not change behavior.
fn code_mode_only(server: &ActiveServer, scope_id: &str) -> bool {
    match native_tools(server, scope_id) {
        Ok(tools) => code_mode_only_tools(&tools),
        Err(_) => false,
    }
}

/// The error for a tool name the Code Mode server does not expose.
fn code_mode_tool_rejection(name: &str, code_only: bool) -> Option<String> {
    if code_only && name != "code.run" {
        Some(format!(
            "unknown tool: {name} (Code Mode exposes only code.run)"
        ))
    } else {
        None
    }
}

/// Merges one native catalog into the legacy tool list, or replaces it in Code Mode.
fn merge_native_tools(tools: &mut Vec<Value>, mut native_tools: Vec<Value>) {
    if code_mode_only_tools(&native_tools) {
        // Code Mode advertises one tool; merging legacy names would expose
        // tools the server no longer accepts.
        *tools = native_tools;
        return;
    }
    // Native names are unique against the legacy names; keep order
    // deterministic so OpenCode's tool list is stable across turns.
    native_tools.sort_by(|left, right| {
        left.get("name")
            .and_then(|name| name.as_str())
            .cmp(&right.get("name").and_then(|name| name.as_str()))
    });
    tools.extend(native_tools);
}

/// Percent-encodes a path for use in a URL query string.
fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Runs the newline-delimited stdio loop until EOF, writing responses to stdout.
///
/// Status and errors go to stderr so stdout stays pure protocol frames.
pub fn serve(store: Store, remote: Option<ActiveServer>, scope: Option<String>) {
    let stdin = io::stdin();
    let mut stdout = io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = match line {
            Ok(line) => line,
            Err(error) => {
                eprintln!("fnscope mcp: read error: {error}");
                break;
            }
        };
        if let Some(response) =
            handle_line_with_scope(&store, remote.as_ref(), scope.as_deref(), &line)
        {
            if let Err(error) = writeln!(stdout, "{response}") {
                eprintln!("fnscope mcp: write error: {error}");
                break;
            }
            if let Err(error) = stdout.flush() {
                eprintln!("fnscope mcp: write error: {error}");
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;
    use std::time::{SystemTime, UNIX_EPOCH};

    use fnscope_store::Store;

    /// A uniquely named temp directory that cleans itself up.
    struct TestDir(std::path::PathBuf);

    impl TestDir {
        fn new(label: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "fnscope-mcp-{label}-{}-{nanos}",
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

    fn blueprint() -> ProjectBlueprint {
        ProjectBlueprint {
            name: "orders".to_owned(),
            language: "Rust".to_owned(),
            framework: Some("Axum".to_owned()),
            database: Some("SurrealDB".to_owned()),
            notes: Some("orders API".to_owned()),
        }
    }

    #[test]
    fn mcp_initialize_and_tools_list_are_valid_json_rpc() {
        let dir = TestDir::new("init");
        let store = Store::open(dir.path().join("fnscope.db")).expect("store opens");

        let init = handle_line(
            &store,
            None,
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        )
        .expect("initialize response");
        let value: Value = serde_json::from_str(&init).expect("valid JSON-RPC");
        assert_eq!(value["jsonrpc"], "2.0");
        assert_eq!(value["id"], 1);
        assert_eq!(value["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(value["result"]["capabilities"]["tools"], json!({}));
        assert_eq!(value["result"]["serverInfo"]["name"], "fnscope");

        let list = handle_line(
            &store,
            None,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#,
        )
        .expect("tools/list response");
        let value: Value = serde_json::from_str(&list).expect("valid JSON-RPC");
        let names: Vec<&str> = value["result"]["tools"]
            .as_array()
            .expect("tools array")
            .iter()
            .map(|tool| tool["name"].as_str().expect("tool name"))
            .collect();
        assert_eq!(
            names,
            vec![
                "create_project",
                "get_project_blueprint",
                "list_projects",
                "probe_environment",
                "list_schemas",
                "list_schema_links",
                "create_schema",
                "update_schema",
                "delete_schema",
                "list_drafts",
                "create_draft",
                "update_draft",
                "delete_draft",
                "check_blueprint",
                "generate_code"
            ]
        );
    }

    #[test]
    fn code_mode_catalog_replaces_legacy_tools_and_rejects_legacy_names() {
        let code_only = vec![json!({ "name": "code.run", "description": "Run a script." })];
        assert!(code_mode_only_tools(&code_only));
        assert!(!code_mode_only_tools(&[
            json!({ "name": "code.run" }),
            json!({ "name": "workspace.read_file" })
        ]));
        assert!(!code_mode_only_tools(&[]));

        // Code Mode: the host sees only code.run, never the legacy local list.
        let mut listed = json!({ "tools": [
            { "name": "create_project" },
            { "name": "list_projects" }
        ] });
        merge_native_tools(
            listed["tools"].as_array_mut().expect("tools"),
            code_only.clone(),
        );
        assert_eq!(
            listed["tools"],
            json!([{ "name": "code.run", "description": "Run a script." }])
        );

        // Legacy mcp/cli/both: the native catalog is still merged and sorted.
        let mut merged = json!({ "tools": [{ "name": "create_project" }] });
        merge_native_tools(
            merged["tools"].as_array_mut().expect("tools"),
            vec![
                json!({ "name": "workspace.read_file" }),
                json!({ "name": "code.run" }),
            ],
        );
        let names: Vec<&str> = merged["tools"]
            .as_array()
            .expect("tools")
            .iter()
            .map(|tool| tool["name"].as_str().expect("name"))
            .collect();
        assert_eq!(
            names,
            vec!["create_project", "code.run", "workspace.read_file"]
        );

        assert_eq!(
            code_mode_tool_rejection("create_project", true),
            Some("unknown tool: create_project (Code Mode exposes only code.run)".to_owned())
        );
        assert_eq!(code_mode_tool_rejection("code.run", true), None);
        assert_eq!(code_mode_tool_rejection("create_project", false), None);
    }

    #[test]
    fn mcp_create_project_then_get_and_list_round_trip() {
        let dir = TestDir::new("round-trip");
        let store = Store::open(dir.path().join("fnscope.db")).expect("store opens");
        let target = dir.path().join("demo");

        let create = handle_line(
            &store,
            None,
            &json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "create_project",
                    "arguments": {
                        "path": target.display().to_string(),
                        "name": "demo",
                        "language": "Rust",
                        "framework": "Axum"
                    }
                }
            })
            .to_string(),
        )
        .expect("create response");
        let value: Value = serde_json::from_str(&create).expect("valid JSON-RPC");
        assert_eq!(value["result"]["isError"], false);
        let text: Value = serde_json::from_str(
            value["result"]["content"][0]["text"]
                .as_str()
                .expect("text"),
        )
        .expect("text is JSON");
        assert_eq!(text["ok"], true);
        let scope_id = text["scopeId"].as_str().expect("scopeId").to_owned();
        assert!(scope_id.starts_with("project-"));

        let get = handle_line(
            &store,
            None,
            &json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "get_project_blueprint",
                    "arguments": { "path": target.display().to_string() }
                }
            })
            .to_string(),
        )
        .expect("get response");
        let value: Value = serde_json::from_str(&get).expect("valid JSON-RPC");
        let text: Value = serde_json::from_str(
            value["result"]["content"][0]["text"]
                .as_str()
                .expect("text"),
        )
        .expect("text is JSON");
        assert_eq!(text["project"]["name"], "demo");
        assert_eq!(text["project"]["language"], "Rust");
        assert_eq!(text["project"]["framework"], "Axum");

        let list = handle_line(
            &store,
            None,
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"list_projects","arguments":{}}}"#,
        )
        .expect("list response");
        let value: Value = serde_json::from_str(&list).expect("valid JSON-RPC");
        let text: Value = serde_json::from_str(
            value["result"]["content"][0]["text"]
                .as_str()
                .expect("text"),
        )
        .expect("text is JSON");
        let projects = text["projects"].as_array().expect("projects array");
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0]["id"], scope_id);
        assert_eq!(projects[0]["name"], "demo");
    }

    #[test]
    fn mcp_notifications_get_no_response() {
        let dir = TestDir::new("notify");
        let store = Store::open(dir.path().join("fnscope.db")).expect("store opens");

        assert_eq!(
            handle_line(
                &store,
                None,
                r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#
            ),
            None
        );

        // ping still answers, proving requests are not swallowed by the notification path.
        let ping = handle_line(&store, None, r#"{"jsonrpc":"2.0","id":6,"method":"ping"}"#)
            .expect("ping response");
        let value: Value = serde_json::from_str(&ping).expect("valid JSON-RPC");
        assert_eq!(value["result"], json!({}));
    }

    #[test]
    fn mcp_reports_parse_method_and_params_errors() {
        let dir = TestDir::new("rpc-errors");
        let store = Store::open(dir.path().join("fnscope.db")).expect("store opens");

        let parse = handle_line(&store, None, "{not json").expect("parse error response");
        let value: Value = serde_json::from_str(&parse).expect("valid JSON-RPC");
        assert_eq!(value["error"]["code"], -32700);

        let unknown = handle_line(
            &store,
            None,
            r#"{"jsonrpc":"2.0","id":1,"method":"no/such"}"#,
        )
        .expect("method error response");
        let value: Value = serde_json::from_str(&unknown).expect("valid JSON-RPC");
        assert_eq!(value["error"]["code"], -32601);

        let bad = handle_line(
            &store,
            None,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"arguments":{}}}"#,
        )
        .expect("params error response");
        let value: Value = serde_json::from_str(&bad).expect("valid JSON-RPC");
        assert_eq!(value["error"]["code"], -32602);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn mcp_remote_mode_uses_a_healthy_server() {
        let dir = TestDir::new("remote-healthy");
        let db = dir.path().join("fnscope.db");
        let store = Store::open(&db).expect("store opens");
        let config = fnscope_server::stored_workspace_config(
            &store,
            "127.0.0.1:0".parse().expect("address"),
            fnscope_server::InvokeMode::Simulate,
        )
        .expect("empty config");
        let server = fnscope_server::WorkspaceServer::start(config)
            .await
            .expect("server starts");
        let remote = ActiveServer {
            port: server.addr().port(),
            pid: std::process::id(),
            db: Some(db.clone()),
        };
        let target = dir.path().join("agent-project");
        let request = json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "create_project",
                "arguments": {
                    "path": target.to_string_lossy(),
                    "name": "agent-project",
                    "language": "Go"
                }
            }
        });
        let created = handle_line(&store, Some(&remote), &request.to_string()).expect("create");
        let value: Value = serde_json::from_str(&created).expect("valid JSON-RPC");
        assert_eq!(value["result"]["isError"], false);

        let list = handle_line(
            &store,
            Some(&remote),
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"list_projects","arguments":{}}}"#,
        )
        .expect("list");
        let value: Value = serde_json::from_str(&list).expect("valid JSON-RPC");
        let text: Value = serde_json::from_str(
            value["result"]["content"][0]["text"]
                .as_str()
                .expect("text"),
        )
        .expect("text is JSON");
        assert_eq!(text["projects"][0]["name"], "agent-project");

        server.shutdown().await;
    }

    #[test]
    fn mcp_reuses_an_active_server_instead_of_binding() {
        let dir = TestDir::new("remote");
        let store = Store::open(dir.path().join("fnscope.db")).expect("store opens");
        // Seed a project so a local read would succeed.
        store
            .create_project(&dir.path().join("proj"), &blueprint())
            .expect("seed project");
        // Point at a freshly closed port: remote mode must fail over HTTP, not read the store.
        let port = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
            listener.local_addr().expect("addr").port()
        };
        let remote = ActiveServer {
            port,
            pid: 12345,
            db: None,
        };
        let list = handle_line(
            &store,
            Some(&remote),
            r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"list_projects","arguments":{}}}"#,
        )
        .expect("list response");
        let value: Value = serde_json::from_str(&list).expect("valid JSON-RPC");
        assert_eq!(
            value["result"]["isError"], true,
            "remote mode must attempt HTTP rather than read the local store"
        );
    }

    #[test]
    fn mcp_schema_tools_round_trip() {
        let dir = TestDir::new("schema-tools");
        let store = Store::open(dir.path().join("fnscope.db")).expect("store opens");
        let target = dir.path().join("demo");
        store
            .create_project(&target, &blueprint())
            .expect("seed project");
        let root = fnscope_store::canonical_root(&target).expect("canonical root");
        let scope_id = fnscope_server::scope_id_for_root(&root);
        let path = target.display().to_string();
        let call = |id: i64, name: &str, arguments: Value| -> Value {
            let line = json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": "tools/call",
                "params": { "name": name, "arguments": arguments }
            })
            .to_string();
            let response = handle_line(&store, None, &line).expect("tool response");
            serde_json::from_str(&response).expect("valid JSON-RPC")
        };
        let text = |value: &Value| -> Value {
            serde_json::from_str(
                value["result"]["content"][0]["text"]
                    .as_str()
                    .expect("tool text"),
            )
            .expect("tool text is JSON")
        };

        let created = call(
            1,
            "create_schema",
            json!({
                "path": path.clone(),
                "schema": {
                    "name": "User",
                    "fields": [{"name": "email", "fieldType": "string", "required": true}]
                }
            }),
        );
        assert_eq!(created["result"]["isError"], false);
        let created = text(&created);
        let user_id = created["schema"]["id"]
            .as_str()
            .expect("user id")
            .to_owned();
        let email_id = created["schema"]["fields"][0]["id"]
            .as_str()
            .expect("email id")
            .to_owned();

        let wallet = call(
            2,
            "create_schema",
            json!({
                "scopeId": scope_id.clone(),
                "schema": {
                    "name": "Wallet",
                    "fields": [],
                    "relations": [{"kind": "belongsTo", "targetSchemaId": user_id.clone()}]
                }
            }),
        );
        assert_eq!(wallet["result"]["isError"], false);
        let wallet = text(&wallet);
        let wallet_id = wallet["schema"]["id"]
            .as_str()
            .expect("wallet id")
            .to_owned();

        let listed = text(&call(3, "list_schemas", json!({ "scopeId": scope_id })));
        assert_eq!(listed["schemas"].as_array().expect("array").len(), 2);

        store
            .upsert_scanned_schemas(
                &target,
                &[],
                &[fnscope_model::FunctionSchemaLink {
                    fn_id: "src-api-findUser".to_owned(),
                    schema_id: user_id.clone(),
                    kind: "reads".to_owned(),
                }],
            )
            .expect("seed links");
        let links = text(&call(
            99,
            "list_schema_links",
            json!({ "path": path.clone() }),
        ));
        assert_eq!(links["links"].as_array().expect("array").len(), 1);
        assert_eq!(links["links"][0]["fnId"], "src-api-findUser");
        assert_eq!(links["links"][0]["schemaId"], user_id.as_str());

        let updated = text(&call(
            4,
            "update_schema",
            json!({
                "path": path.clone(),
                "schema": {
                    "id": user_id.clone(),
                    "name": "User",
                    "fields": [
                        {"id": email_id.clone(), "name": "email", "fieldType": "string", "required": true},
                        {"name": "createdAt", "fieldType": "datetime", "required": true}
                    ],
                    "relations": []
                }
            }),
        ));
        assert_eq!(updated["schema"]["fields"].as_array().unwrap().len(), 2);
        assert_eq!(updated["schema"]["fields"][0]["id"], email_id.as_str());

        let blocked = call(
            5,
            "delete_schema",
            json!({ "scopeId": scope_id, "schemaId": user_id.clone() }),
        );
        assert_eq!(blocked["result"]["isError"], true);
        assert!(
            blocked["result"]["content"][0]["text"]
                .as_str()
                .expect("text")
                .contains("referenced"),
            "a blocked delete must explain the referrer"
        );

        assert_eq!(
            call(
                6,
                "delete_schema",
                json!({ "path": path, "schemaId": wallet_id })
            )["result"]["isError"],
            false
        );
        assert_eq!(
            call(
                7,
                "delete_schema",
                json!({ "path": path, "schemaId": user_id })
            )["result"]["isError"],
            false
        );

        let invalid = call(8, "list_schemas", json!({}));
        assert_eq!(invalid["result"]["isError"], true);
        assert!(invalid["result"]["content"][0]["text"]
            .as_str()
            .expect("text")
            .contains("exactly one"));
    }

    #[test]
    fn mcp_draft_tools_round_trip() {
        let dir = TestDir::new("draft-tools");
        let store = Store::open(dir.path().join("fnscope.db")).expect("store opens");
        let target = dir.path().join("demo");
        store
            .create_project(&target, &blueprint())
            .expect("seed project");
        let root = fnscope_store::canonical_root(&target).expect("canonical root");
        let scope_id = fnscope_server::scope_id_for_root(&root);
        let path = target.display().to_string();
        let call = |id: i64, name: &str, arguments: Value| -> Value {
            let line = json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": "tools/call",
                "params": { "name": name, "arguments": arguments }
            })
            .to_string();
            let response = handle_line(&store, None, &line).expect("tool response");
            serde_json::from_str(&response).expect("valid JSON-RPC")
        };
        let text = |value: &Value| -> Value {
            serde_json::from_str(
                value["result"]["content"][0]["text"]
                    .as_str()
                    .expect("tool text"),
            )
            .expect("tool text is JSON")
        };

        let created = call(
            1,
            "create_draft",
            json!({
                "path": path.clone(),
                "draft": {
                    "kind": "controller",
                    "name": "POST /checkout",
                    "inputs": [{"name": "amount", "fieldType": "money", "required": true}],
                    "steps": [{"title": "Charge the card"}]
                }
            }),
        );
        assert_eq!(created["result"]["isError"], false);
        let created = text(&created);
        let fn_id = created["draft"]["id"]
            .as_str()
            .expect("draft id")
            .to_owned();
        let input_id = created["draft"]["inputs"][0]["id"]
            .as_str()
            .expect("input id")
            .to_owned();

        let listed = text(&call(2, "list_drafts", json!({ "scopeId": scope_id })));
        assert_eq!(listed["drafts"].as_array().expect("array").len(), 1);
        assert!(
            listed.get("ok").is_none(),
            "list body is the drafts wrapper"
        );

        let updated = text(&call(
            3,
            "update_draft",
            json!({
                "path": path.clone(),
                "draft": {
                    "id": fn_id.clone(),
                    "kind": "controller",
                    "name": "POST /checkout v2",
                    "inputs": [
                        {"id": input_id.clone(), "name": "amount", "fieldType": "money"},
                        {"name": "currency", "fieldType": "string"}
                    ],
                    "steps": []
                }
            }),
        ));
        assert_eq!(updated["draft"]["id"], fn_id.as_str());
        assert_eq!(updated["draft"]["inputs"][0]["id"], input_id.as_str());
        assert_eq!(
            updated["draft"]["inputs"].as_array().expect("inputs").len(),
            2
        );

        assert_eq!(
            call(4, "delete_draft", json!({ "path": path, "fnId": fn_id }))["result"]["isError"],
            false
        );
        let empty = text(&call(5, "list_drafts", json!({ "scopeId": scope_id })));
        assert_eq!(empty["drafts"].as_array().expect("array").len(), 0);

        let invalid = call(6, "list_drafts", json!({}));
        assert_eq!(invalid["result"]["isError"], true);
        assert!(invalid["result"]["content"][0]["text"]
            .as_str()
            .expect("text")
            .contains("exactly one"));
    }

    #[test]
    fn mcp_check_blueprint_accepts_path_or_scope_id_and_returns_the_http_shape() {
        let dir = TestDir::new("check-tool");
        let store = Store::open(dir.path().join("fnscope.db")).expect("store opens");
        let target = dir.path().join("demo");
        store
            .create_project(&target, &blueprint())
            .expect("seed project");
        let schema = SchemaRecord {
            id: "sch_wallet".to_owned(),
            name: "Wallet".to_owned(),
            description: None,
            fields: vec![fnscope_model::SchemaField {
                id: "fld_balance".to_owned(),
                name: "balance".to_owned(),
                field_type: "float".to_owned(),
                required: true,
                constraints: std::collections::BTreeMap::new(),
            }],
            relations: Vec::new(),
            origin: "authored".to_owned(),
            source_file: None,
        };
        store.create_schema(&target, &schema).expect("seed schema");
        let root = fnscope_store::canonical_root(&target).expect("canonical root");
        let scope_id = fnscope_server::scope_id_for_root(&root);
        let path = target.display().to_string();
        let call = |id: i64, arguments: Value| -> Value {
            let line = json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": "tools/call",
                "params": { "name": "check_blueprint", "arguments": arguments }
            })
            .to_string();
            let response = handle_line(&store, None, &line).expect("tool response");
            serde_json::from_str(&response).expect("valid JSON-RPC")
        };
        let text = |value: &Value| -> Value {
            serde_json::from_str(
                value["result"]["content"][0]["text"]
                    .as_str()
                    .expect("tool text"),
            )
            .expect("tool text is JSON")
        };

        let by_path = call(1, json!({ "path": path }));
        assert_eq!(by_path["result"]["isError"], false);
        let body = text(&by_path);
        assert!(body["findings"]
            .as_array()
            .expect("findings array")
            .iter()
            .any(|finding| finding["rule"] == "money_as_float"));
        assert_eq!(body["checked"]["schemas"], 1);
        assert_eq!(body["checked"]["rules"], 9);

        let by_scope = call(2, json!({ "scopeId": scope_id }));
        assert_eq!(by_scope["result"]["isError"], false);
        assert_eq!(
            text(&by_path),
            text(&by_scope),
            "path and scopeId must yield the same check body"
        );

        let invalid = call(3, json!({}));
        assert_eq!(invalid["result"]["isError"], true);
        assert!(invalid["result"]["content"][0]["text"]
            .as_str()
            .expect("text")
            .contains("exactly one"));
    }

    #[test]
    fn mcp_generate_code_honours_dry_run_and_apply() {
        let dir = TestDir::new("generate");
        let store = Store::open(dir.path().join("fnscope.db")).expect("store opens");
        let target = dir.path().join("orders");
        store
            .create_project(&target, &blueprint())
            .expect("seed project");
        let draft = DraftFnRecord {
            id: "fn_create_order".to_owned(),
            kind: "function".to_owned(),
            name: "createOrder".to_owned(),
            module: Some("orders".to_owned()),
            description: Some("Create one order".to_owned()),
            inputs: vec![fnscope_model::DraftFnInput {
                id: "in_id".to_owned(),
                name: "id".to_owned(),
                field_type: "uuid".to_owned(),
                required: true,
                default: None,
            }],
            steps: vec![fnscope_model::DraftFnStep {
                id: "step_1".to_owned(),
                title: "Validate the id".to_owned(),
                detail: String::new(),
                ..Default::default()
            }],
            returns: "string".to_owned(),
            errors: Vec::new(),
            edges: Vec::new(),
        };
        store.create_draft(&target, &draft).expect("seed draft");
        let root = fnscope_store::canonical_root(&target).expect("canonical root");
        let scope_id = fnscope_server::scope_id_for_root(&root);
        let path = target.display().to_string();
        let call = |id: i64, arguments: Value| -> Value {
            let line = json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": "tools/call",
                "params": { "name": "generate_code", "arguments": arguments }
            })
            .to_string();
            let response = handle_line(&store, None, &line).expect("tool response");
            serde_json::from_str(&response).expect("valid JSON-RPC")
        };
        let text = |value: &Value| -> Value {
            serde_json::from_str(
                value["result"]["content"][0]["text"]
                    .as_str()
                    .expect("tool text"),
            )
            .expect("tool text is JSON")
        };
        let file = target.join("src/generated/orders/create-order.rs");

        let dry = call(1, json!({ "path": path, "dryRun": true }));
        assert_eq!(dry["result"]["isError"], false);
        let plan = text(&dry);
        assert_eq!(plan["applied"], false);
        assert!(plan["created"].as_u64().unwrap_or(0) >= 1);
        assert!(!file.exists(), "dry run writes nothing");

        let applied = call(2, json!({ "scopeId": scope_id }));
        assert_eq!(applied["result"]["isError"], false);
        let plan = text(&applied);
        assert_eq!(plan["applied"], true);
        assert_eq!(plan["links"][0]["fnId"], "fn_create_order");
        assert_eq!(plan["links"][0]["symbol"], "create_order");
        assert!(file.exists(), "expected {}", file.display());
        let graph = store
            .load_graph(&target)
            .expect("graph reads")
            .expect("graph exists");
        assert!(graph
            .functions
            .iter()
            .any(|function| function.name == "create_order"));

        let invalid = call(3, json!({}));
        assert_eq!(invalid["result"]["isError"], true);
    }
}

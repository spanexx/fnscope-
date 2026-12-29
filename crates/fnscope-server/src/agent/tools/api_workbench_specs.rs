//! Tool catalog schemas for the API workbench (merged into catalog.rs).

use fnscope_agent::ToolSpec;
use serde_json::{json, Value};

fn object(properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })
}

fn def(name: &str, description: &str, parameters: Value) -> ToolSpec {
    ToolSpec {
        name: name.to_owned(),
        description: description.to_owned(),
        parameters,
    }
}

fn record(properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": true,
    })
}

fn header_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "key": { "type": "string" },
            "value": { "type": "string" },
            "enabled": { "type": "boolean" }
        },
        "required": ["key", "value"],
        "additionalProperties": false
    })
}

fn request_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "method": { "type": "string" },
            "path": { "type": "string" },
            "headers": { "type": "array", "items": header_schema() },
            "body": { "type": "string" },
            "authProfileId": { "type": "string" }
        },
        "required": ["method", "path"],
        "additionalProperties": true
    })
}

fn assertion_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "id": { "type": "string" },
            "kind": { "type": "string", "enum": ["status", "body", "header"] },
            "path": { "type": "string" },
            "op": { "type": "string", "enum": ["eq", "ne", "contains", "exists", "gt", "lt", "lte"] },
            "expected": { "description": "Number (e.g. 200) for status assertions; JSON value otherwise" },
            "label": { "type": "string" }
        },
        "required": ["kind", "op"],
        "additionalProperties": false
    })
}

fn scenario_step_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "id": { "type": "string" },
            "name": { "type": "string" },
            "method": { "type": "string" },
            "path": { "type": "string" },
            "headers": { "type": "array", "items": header_schema() },
            "body": { "type": "string" },
            "authProfileId": { "type": "string" },
            "captures": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "name": { "type": "string" },
                        "from": {
                            "type": "string",
                            "description": "status, body.<dot.path> (e.g. body.id), or header.<Name>"
                        }
                    },
                    "required": ["name", "from"],
                    "additionalProperties": false
                }
            },
            "assertions": { "type": "array", "items": assertion_schema() }
        },
        "required": ["method", "path"],
        "additionalProperties": false
    })
}

/// Catalog specs for every workbench action; catalog.rs merges these into `all_tools`.
pub(crate) fn specs() -> Vec<ToolSpec> {
    vec![
        def(
            "api.listWorkbench",
            "List the API workbench for this project: saved endpoints, scenarios, masked auth profiles and limits. Pass endpointId or scenarioId to fetch one full record (steps, bodies, assertions, captures); omit both for all.",
            object(
                json!({
                    "endpointId": { "type": "string" },
                    "scenarioId": { "type": "string" }
                }),
                &[],
            ),
        ),
        def(
            "api.upsertEndpoint",
            "Create or update a saved endpoint. Pass a complete endpoint object in `endpoint`; omit id to create, include id to update. `request.path` is required.",
            object(
                json!({
                    "endpoint": record(
                        json!({
                            "id": { "type": "string" },
                            "name": { "type": "string" },
                            "description": { "type": "string" },
                            "method": { "type": "string" },
                            "path": { "type": "string" },
                            "headers": { "type": "array", "items": header_schema() },
                            "body": { "type": "string" },
                            "authProfileId": { "type": "string" }
                        }),
                        &["method", "path"],
                    )
                }),
                &["endpoint"],
            ),
        ),
        def(
            "api.deleteEndpoint",
            "Delete one saved endpoint by id.",
            object(json!({ "endpointId": { "type": "string" } }), &["endpointId"]),
        ),
        def(
            "api.upsertScenario",
            "Create or update a scenario workflow with ordered steps, captures and assertions. Omit id to create; include the existing id to update. Creating with an existing scenario name is rejected. Captures use from = status, body.<dot.path>, or header.<Name>; status assertions require a numeric expected value.",
            object(
                json!({
                    "scenario": record(
                        json!({
                            "id": { "type": "string" },
                            "name": { "type": "string" },
                            "description": { "type": "string" },
                            "steps": { "type": "array", "items": scenario_step_schema() }
                        }),
                        &["name", "steps"],
                    )
                }),
                &["scenario"],
            ),
        ),
        def(
            "api.deleteScenario",
            "Delete one saved scenario by id.",
            object(json!({ "scenarioId": { "type": "string" } }), &["scenarioId"]),
        ),
        def(
            "api.upsertAuth",
            "Create or update an auth profile. kind is bearer, basic, apiKey or none. An omitted secret keeps the stored secret; responses stay masked.",
            object(
                json!({
                    "profile": record(
                        json!({
                            "id": { "type": "string" },
                            "name": { "type": "string" },
                            "kind": { "type": "string", "enum": ["bearer", "basic", "apiKey", "none"] },
                            "header": { "type": "string" },
                            "queryParam": { "type": "string" },
                            "secret": { "type": "string" }
                        }),
                        &["name", "kind"],
                    )
                }),
                &["profile"],
            ),
        ),
        def(
            "api.deleteAuth",
            "Delete one auth profile by id.",
            object(json!({ "profileId": { "type": "string" } }), &["profileId"]),
        ),
        def(
            "api.sendRequest",
            "Send one live HTTP request and return status, headers, body and timing. Give endpointId to use a saved endpoint, or request {method,path,headers,body,authProfileId}. baseUrl and variables fill {{tokens}}.",
            object(
                json!({
                    "endpointId": { "type": "string" },
                    "request": request_schema(),
                    "baseUrl": { "type": "string" },
                    "variables": { "type": "object" }
                }),
                &[],
            ),
        ),
        def(
            "api.runScenario",
            "Run a saved scenario sequentially with captures and assertions; returns the full step report.",
            object(
                json!({
                    "scenarioId": { "type": "string" },
                    "baseUrl": { "type": "string" },
                    "variables": { "type": "object" },
                    "stopOnFailure": { "type": "boolean" }
                }),
                &["scenarioId"],
            ),
        ),
        def(
            "api.runStep",
            "Run one step of a saved scenario by stepId or stepIndex (0-based) with optional baseUrl and variables; returns the step report for targeted debugging.",
            object(
                json!({
                    "scenarioId": { "type": "string" },
                    "stepId": { "type": "string" },
                    "stepIndex": { "type": "number" },
                    "baseUrl": { "type": "string" },
                    "variables": { "type": "object" }
                }),
                &["scenarioId"],
            ),
        ),
        def(
            "api.loadTest",
            "Run a bounded virtual-user load simulation (one request per simulated user, capped workers) and return throughput, percentiles and verdict.",
            object(
                json!({
                    "endpointId": { "type": "string" },
                    "request": request_schema(),
                    "baseUrl": { "type": "string" },
                    "variables": { "type": "object" },
                    "virtualUsers": { "type": "number" },
                    "concurrency": { "type": "number" },
                    "durationMs": { "type": "number" },
                    "rampMs": { "type": "number" }
                }),
                &["virtualUsers"],
            ),
        ),
    ]
}

/// True for suffixes that mutate state or touch an external server.
pub(crate) fn is_mutating_suffix(suffix: &str) -> bool {
    matches!(
        suffix,
        "api_upsertEndpoint"
            | "api_deleteEndpoint"
            | "api_upsertScenario"
            | "api_deleteScenario"
            | "api_upsertAuth"
            | "api_deleteAuth"
            | "api_sendRequest"
            | "api_runScenario"
            | "api_runStep"
            | "api_loadTest"
    )
}

//! Focused tests for the assistant's API workbench tools and context section.

use std::sync::Arc;

use fnscope_agent::{Tool, ToolCall};
use fnscope_store::Store;
use serde_json::json;

use super::api_workbench::{is_mutating_suffix, register};
use super::api_workbench_specs::specs;

fn temp_root() -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("fnscope-api-tools-{nanos}"));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn call(name: &str, args: serde_json::Value) -> ToolCall {
    ToolCall {
        id: "call-1".to_owned(),
        name: name.to_owned(),
        args,
    }
}

#[test]
fn catalog_specs_cover_full_workbench_and_mutating_markers() {
    let names: Vec<String> = specs().into_iter().map(|spec| spec.name).collect();
    for expected in [
        "api.listWorkbench",
        "api.upsertEndpoint",
        "api.deleteEndpoint",
        "api.upsertScenario",
        "api.deleteScenario",
        "api.upsertAuth",
        "api.deleteAuth",
        "api.sendRequest",
        "api.runScenario",
        "api.runStep",
        "api.loadTest",
    ] {
        assert!(names.iter().any(|name| name == expected), "{expected}");
    }
    assert!(!is_mutating_suffix("api_listWorkbench"));
    for suffix in [
        "api_upsertEndpoint",
        "api_deleteEndpoint",
        "api_upsertScenario",
        "api_deleteScenario",
        "api_upsertAuth",
        "api_deleteAuth",
        "api_sendRequest",
        "api_runScenario",
        "api_runStep",
        "api_loadTest",
    ] {
        assert!(is_mutating_suffix(suffix), "{suffix}");
    }
}

#[test]
fn tools_create_inspect_and_delete_scenario_records() {
    let root = temp_root();
    let store = Arc::new(Store::open(root.join("test.db")).expect("store"));
    let mut registry = fnscope_agent::ToolRegistry::new();
    for spec in specs() {
        registry.register_spec(spec);
    }
    register(&mut registry, root.clone(), Arc::clone(&store));

    let auth = registry.execute(&call(
        "api.upsertAuth",
        json!({ "profile": { "name": "Staff", "kind": "bearer", "secret": "tok-1" } }),
    ));
    assert!(auth.ok, "{}", auth.summary);
    let auth_id = auth.data["id"].as_str().expect("auth id").to_owned();
    assert_eq!(auth.data["secretSet"], json!(true));
    assert!(auth.data.get("secret").is_none());

    let endpoint = registry.execute(&call(
        "api.upsertEndpoint",
        json!({ "endpoint": {
            "name": "Check in",
            "method": "POST",
            "path": "/checkInGuest",
            "body": "{\"reservationId\":\"{{reservationId}}\"}",
            "authProfileId": auth_id
        } }),
    ));
    assert!(endpoint.ok, "{}", endpoint.summary);
    let endpoint_id = endpoint.data["id"]
        .as_str()
        .expect("endpoint id")
        .to_owned();

    let scenario = registry.execute(&call(
        "api.upsertScenario",
        json!({ "scenario": {
            "name": "Flow",
            "steps": [
                { "name": "health", "method": "GET", "path": "/health",
                  "assertions": [{ "kind": "status", "path": "", "op": "eq", "expected": 200 }] },
                { "name": "check in", "method": "POST", "path": "/checkInGuest",
                  "body": "{\"reservationId\":\"{{reservationId}}\"}", "authProfileId": auth_id }
            ]
        } }),
    ));
    assert!(scenario.ok, "{}", scenario.summary);
    let scenario_id = scenario.data["id"]
        .as_str()
        .expect("scenario id")
        .to_owned();
    assert_eq!(scenario.data["steps"].as_array().map(Vec::len), Some(2));

    let listed = registry.execute(&call("api.listWorkbench", json!({})));
    assert!(listed.ok, "{}", listed.summary);
    assert_eq!(listed.data["endpoints"].as_array().map(Vec::len), Some(1));
    assert_eq!(listed.data["scenarios"].as_array().map(Vec::len), Some(1));
    assert_eq!(listed.data["authProfiles"][0]["secretSet"], json!(true));
    assert!(listed.data["authProfiles"][0].get("secret").is_none());

    let one_scenario = registry.execute(&call(
        "api.listWorkbench",
        json!({ "scenarioId": scenario_id }),
    ));
    assert!(one_scenario.ok, "{}", one_scenario.summary);
    assert_eq!(
        one_scenario.data["scenarios"].as_array().map(Vec::len),
        Some(1)
    );
    let one_endpoint = registry.execute(&call(
        "api.listWorkbench",
        json!({ "endpointId": endpoint_id }),
    ));
    assert!(one_endpoint.ok, "{}", one_endpoint.summary);
    assert_eq!(
        one_endpoint.data["endpoints"].as_array().map(Vec::len),
        Some(1)
    );
    let missing = registry.execute(&call(
        "api.listWorkbench",
        json!({ "scenarioId": "missing" }),
    ));
    assert!(!missing.ok);
    assert!(
        missing.summary.contains("unknown scenario"),
        "{}",
        missing.summary
    );

    let summary =
        crate::assistant_context::saved_workbench_summary(&store, &root).expect("saved summary");
    assert!(summary.contains("POST /checkInGuest"));
    assert!(summary.contains("Flow"));
    assert!(!summary.contains("tok-1"));

    let deleted = registry.execute(&call(
        "api.deleteScenario",
        json!({ "scenarioId": scenario_id }),
    ));
    assert!(deleted.ok);
    assert_eq!(deleted.data["deleted"], json!(true));
    let deleted = registry.execute(&call(
        "api.deleteEndpoint",
        json!({ "endpointId": endpoint_id }),
    ));
    assert!(deleted.ok);
    let listed = registry.execute(&call("api.listWorkbench", json!({})));
    assert_eq!(listed.data["endpoints"].as_array().map(Vec::len), Some(0));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn scenario_tools_validate_captures_assertions_duplicates_and_run_step() {
    fn start_ok_server(body: &'static str) -> (String, std::thread::JoinHandle<()>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let handle = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                use std::io::{Read, Write};
                let mut buffer = [0u8; 2048];
                let _ = stream.read(&mut buffer);
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(response.as_bytes());
            }
        });
        (format!("http://{addr}"), handle)
    }

    let root = temp_root();
    let store = Arc::new(Store::open(root.join("test.db")).expect("store"));
    let mut registry = fnscope_agent::ToolRegistry::new();
    for spec in specs() {
        registry.register_spec(spec);
    }
    register(&mut registry, root.clone(), Arc::clone(&store));

    let bad_capture = registry.execute(&call(
        "api.upsertScenario",
        json!({ "scenario": {
            "name": "Bad capture",
            "steps": [{ "method": "POST", "path": "/book",
                        "captures": [{ "name": "reservationId", "from": "body" }] }]
        } }),
    ));
    assert!(!bad_capture.ok);
    assert!(
        bad_capture.summary.contains("body.<dot.path>"),
        "{}",
        bad_capture.summary
    );

    let bad_assertion = registry.execute(&call(
        "api.upsertScenario",
        json!({ "scenario": {
            "name": "Bad assertion",
            "steps": [{ "method": "GET", "path": "/health",
                        "assertions": [{ "kind": "status", "path": "", "op": "eq", "expected": {} }] }]
        } }),
    ));
    assert!(!bad_assertion.ok);
    assert!(
        bad_assertion
            .summary
            .contains("status assertion expected must be an integer HTTP status"),
        "{}",
        bad_assertion.summary
    );

    let float_assertion = registry.execute(&call(
        "api.upsertScenario",
        json!({ "scenario": {
            "name": "Float assertion",
            "steps": [{ "method": "GET", "path": "/health",
                        "assertions": [{ "kind": "status", "path": "", "op": "eq", "expected": 200.5 }] }]
        } }),
    ));
    assert!(!float_assertion.ok);
    assert!(
        float_assertion.summary.contains("integer HTTP status"),
        "{}",
        float_assertion.summary
    );
    let negative = registry.execute(&call(
        "api.upsertScenario",
        json!({ "scenario": {
            "name": "Negative assertion",
            "steps": [{ "method": "GET", "path": "/health",
                        "assertions": [{ "kind": "status", "path": "", "op": "eq", "expected": -1 }] }]
        } }),
    ));
    assert!(!negative.ok);

    let created = registry.execute(&call(
        "api.upsertScenario",
        json!({ "scenario": {
            "name": "Guarded flow",
            "steps": [
                { "method": "POST", "path": "/book", "body": "{}",
                  "captures": [{ "name": "reservationId", "from": "body.id" }],
                  "assertions": [{ "kind": "status", "path": "", "op": "eq", "expected": 200 }] },
                { "method": "GET", "path": "/health",
                  "captures": [{ "name": "trace", "from": "header.X-Trace" }] }
            ]
        } }),
    ));
    assert!(created.ok, "{}", created.summary);
    let scenario_id = created.data["id"].as_str().expect("scenario id").to_owned();

    let duplicate = registry.execute(&call(
        "api.upsertScenario",
        json!({ "scenario": {
            "name": "Guarded flow",
            "steps": [{ "method": "GET", "path": "/health" }]
        } }),
    ));
    assert!(!duplicate.ok);
    assert!(
        duplicate.summary.contains("already exists"),
        "{}",
        duplicate.summary
    );
    assert!(
        duplicate.summary.contains(&scenario_id),
        "{}",
        duplicate.summary
    );

    let unknown_update = registry.execute(&call(
        "api.upsertScenario",
        json!({ "scenario": {
            "id": "ghost-id",
            "name": "Guarded flow",
            "steps": [{ "method": "GET", "path": "/health" }]
        } }),
    ));
    assert!(!unknown_update.ok);
    assert!(
        unknown_update.summary.contains("unknown scenario id"),
        "{}",
        unknown_update.summary
    );

    let padded = registry.execute(&call(
        "api.upsertScenario",
        json!({ "scenario": {
            "name": "  Padded capture  ",
            "steps": [{ "method": "GET", "path": "/health",
                        "captures": [{ "name": " code ", "from": " status " }] }]
        } }),
    ));
    assert!(padded.ok, "{}", padded.summary);
    assert_eq!(padded.data["name"], json!("Padded capture"));
    assert_eq!(
        padded.data["steps"][0]["captures"][0]["name"],
        json!("code")
    );
    assert_eq!(
        padded.data["steps"][0]["captures"][0]["from"],
        json!("status")
    );

    let bad_index = registry.execute(&call(
        "api.runStep",
        json!({ "scenarioId": scenario_id, "stepIndex": -1 }),
    ));
    assert!(!bad_index.ok);
    assert!(
        bad_index.summary.contains("non-negative integer"),
        "{}",
        bad_index.summary
    );
    let both_selectors = registry.execute(&call(
        "api.runStep",
        json!({ "scenarioId": scenario_id, "stepId": "x", "stepIndex": 0 }),
    ));
    assert!(!both_selectors.ok);
    assert!(
        both_selectors
            .summary
            .contains("either stepId or stepIndex"),
        "{}",
        both_selectors.summary
    );

    let updated = registry.execute(&call(
        "api.upsertScenario",
        json!({ "scenario": {
            "id": scenario_id,
            "name": "Guarded flow",
            "steps": [{ "method": "GET", "path": "/health" }]
        } }),
    ));
    assert!(updated.ok, "{}", updated.summary);
    assert_eq!(updated.data["steps"].as_array().map(Vec::len), Some(1));

    let no_selector = registry.execute(&call("api.runStep", json!({ "scenarioId": scenario_id })));
    assert!(!no_selector.ok);
    assert!(
        no_selector.summary.contains("stepId or stepIndex"),
        "{}",
        no_selector.summary
    );

    let out_of_range = registry.execute(&call(
        "api.runStep",
        json!({ "scenarioId": scenario_id, "stepIndex": 4 }),
    ));
    assert!(!out_of_range.ok);
    assert!(
        out_of_range.summary.contains("out of range"),
        "{}",
        out_of_range.summary
    );

    let (base_url, handle) = start_ok_server("{\"ok\":true}");
    let step = registry.execute(&call(
        "api.runStep",
        json!({ "scenarioId": scenario_id, "stepIndex": 0, "baseUrl": base_url }),
    ));
    handle.join().expect("server thread");
    assert!(step.ok, "{}", step.summary);
    assert_eq!(step.data["stepIndex"], json!(0));
    assert_eq!(step.data["report"]["ok"], json!(true));
    assert!(step.summary.contains("step 1"), "{}", step.summary);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn send_reports_unknown_endpoint_and_invalid_load_limits_cleanly() {
    let root = temp_root();
    let store = Arc::new(Store::open(root.join("test.db")).expect("store"));
    let mut registry = fnscope_agent::ToolRegistry::new();
    for spec in specs() {
        registry.register_spec(spec);
    }
    register(&mut registry, root.clone(), Arc::clone(&store));
    let missing = registry.execute(&call("api.sendRequest", json!({ "endpointId": "missing" })));
    assert!(!missing.ok);
    assert!(
        missing.summary.contains("unknown endpoint"),
        "{}",
        missing.summary
    );
    let bad_load = registry.execute(&call(
        "api.loadTest",
        json!({ "request": { "method": "GET", "path": "/health" },
                "baseUrl": "http://127.0.0.1:9",
                "virtualUsers": 0 }),
    ));
    assert!(!bad_load.ok);
    assert!(
        bad_load.summary.contains("at least 1"),
        "{}",
        bad_load.summary
    );
    let _ = std::fs::remove_dir_all(&root);
}

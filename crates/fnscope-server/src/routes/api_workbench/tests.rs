//! Focused unit tests for request preparation, assertions, scenarios, load and storage.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use fnscope_store::{
    ApiAssertion, ApiEndpoint, ApiHeader, ApiRequestSpec, ApiScenario, AuthProfile,
    ScenarioCapture, ScenarioStep, Store,
};
use serde_json::json;

use super::*;

fn map(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

fn profiles(profile: AuthProfile) -> HashMap<String, AuthProfile> {
    HashMap::from([(profile.id.clone(), profile)])
}

fn outcome(status: u16, body: &str) -> HttpOutcome {
    HttpOutcome {
        ok: true,
        method: "GET".to_owned(),
        url: "http://local/test".to_owned(),
        status: Some(status),
        status_text: "OK".to_owned(),
        headers: vec![("X-Trace".to_owned(), "trace-123".to_owned())],
        body: body.to_owned(),
        body_json: serde_json::from_str(body).ok(),
        duration_ms: 1.0,
        size_bytes: body.len(),
        error: None,
    }
}

/// Tiny blocking HTTP server that returns the queued responses in order.
#[test]
fn substitute_replaces_tokens_and_rejects_missing_variables() {
    let vars = map(&[("baseUrl", "http://local"), ("id", "rm_101")]);
    assert_eq!(
        substitute("{{baseUrl}}/rooms/{{ id }}", &vars).expect("resolve"),
        "http://local/rooms/rm_101"
    );
    let error = substitute("/rooms/{{missing}}", &vars).expect_err("missing must fail");
    assert!(error.contains("missing"), "{error}");
    assert_eq!(
        resolve_url("/rooms", &vars).expect("relative"),
        "http://local/rooms"
    );
    assert_eq!(
        resolve_url("https://example.test/x", &vars).expect("absolute"),
        "https://example.test/x"
    );
}

#[test]
fn prepare_request_applies_headers_auth_and_body() {
    let bearer = AuthProfile {
        id: "auth_b".to_owned(),
        name: "Bearer".to_owned(),
        kind: "bearer".to_owned(),
        secret: Some("tok-1".to_owned()),
        ..Default::default()
    };
    let spec = ApiRequestSpec {
        method: "post".to_owned(),
        path: "/book/{{id}}".to_owned(),
        headers: vec![ApiHeader {
            key: "X-Trace".to_owned(),
            value: "{{trace}}".to_owned(),
            enabled: true,
        }],
        body: "{\"room\":\"{{id}}\"}".to_owned(),
        auth_profile_id: Some("auth_b".to_owned()),
    };
    let prepared = prepare_request(
        &spec,
        "http://local",
        &map(&[("id", "rm_7"), ("trace", "t-1")]),
        &profiles(bearer),
    )
    .expect("prepare");
    assert_eq!(prepared.method, "POST");
    assert_eq!(prepared.url, "http://local/book/rm_7");
    assert!(prepared
        .headers
        .iter()
        .any(|(k, v)| k == "Authorization" && v == "Bearer tok-1"));
    assert!(prepared
        .headers
        .iter()
        .any(|(k, v)| k == "X-Trace" && v == "t-1"));
    assert!(prepared
        .headers
        .iter()
        .any(|(k, v)| k == "Content-Type" && v == "application/json"));
    assert_eq!(prepared.body, "{\"room\":\"rm_7\"}");

    let query = AuthProfile {
        id: "auth_q".to_owned(),
        name: "Key".to_owned(),
        kind: "apiKey".to_owned(),
        query_param: Some("api_key".to_owned()),
        secret: Some("a b".to_owned()),
        ..Default::default()
    };
    let query_spec = ApiRequestSpec {
        method: "GET".to_owned(),
        path: "/rooms".to_owned(),
        auth_profile_id: Some("auth_q".to_owned()),
        ..Default::default()
    };
    let prepared = prepare_request(
        &query_spec,
        "http://local",
        &HashMap::new(),
        &profiles(query),
    )
    .expect("query auth");
    assert_eq!(prepared.url, "http://local/rooms?api_key=a%20b");

    let basic = AuthProfile {
        id: "auth_ba".to_owned(),
        name: "Basic".to_owned(),
        kind: "basic".to_owned(),
        secret: Some("user:pass".to_owned()),
        ..Default::default()
    };
    let basic_spec = ApiRequestSpec {
        method: "GET".to_owned(),
        path: "/rooms".to_owned(),
        auth_profile_id: Some("auth_ba".to_owned()),
        ..Default::default()
    };
    let prepared = prepare_request(
        &basic_spec,
        "http://local",
        &HashMap::new(),
        &profiles(basic),
    )
    .expect("basic auth");
    assert!(prepared
        .headers
        .iter()
        .any(|(k, v)| k == "Authorization" && v == "Basic dXNlcjpwYXNz"));
}

#[test]
fn assertions_and_captures_cover_status_body_and_headers() {
    let response = outcome(201, "{\"reservation\":{\"id\":\"res_9\",\"total\":750}}");
    let make = |kind: &str, path: &str, op: &str, expected: serde_json::Value| ApiAssertion {
        id: "a".to_owned(),
        kind: kind.to_owned(),
        path: path.to_owned(),
        op: op.to_owned(),
        expected,
        label: String::new(),
    };
    assert!(eval_assertion(&make("status", "", "eq", json!(201)), &response).ok);
    assert!(
        eval_assertion(
            &make("body", "reservation.id", "eq", json!("res_9")),
            &response
        )
        .ok
    );
    assert!(
        eval_assertion(
            &make("body", "reservation.total", "gt", json!(700)),
            &response
        )
        .ok
    );
    assert!(
        eval_assertion(
            &make("header", "x-trace", "contains", json!("123")),
            &response
        )
        .ok
    );
    assert!(
        eval_assertion(
            &make("body", "reservation.id", "exists", json!(null)),
            &response
        )
        .ok
    );
    let failed = eval_assertion(&make("status", "", "eq", json!(200)), &response);
    assert!(!failed.ok);
    assert!(failed.message.contains("got 201"), "{}", failed.message);

    let capture = |name: &str, from: &str| ScenarioCapture {
        name: name.to_owned(),
        from: from.to_owned(),
    };
    assert_eq!(
        capture_value(&capture("reservationId", "body.reservation.id"), &response),
        Some("res_9".to_owned())
    );
    assert_eq!(
        capture_value(&capture("trace", "header.X-Trace"), &response),
        Some("trace-123".to_owned())
    );
    assert_eq!(
        capture_value(&capture("code", "status"), &response),
        Some("201".to_owned())
    );
    assert_eq!(
        json_path(&json!({"items":[{"id":"a"}]}), "items.0.id"),
        Some(&json!("a"))
    );
}

#[test]
fn load_rejects_out_of_range_limits() {
    let mut request = LoadRequest {
        base_url: "http://127.0.0.1:9".to_owned(),
        variables: HashMap::new(),
        request: ApiRequestSpec {
            method: "GET".to_owned(),
            path: "/".to_owned(),
            ..Default::default()
        },
        virtual_users: 0,
        concurrency: 4,
        duration_ms: 0,
        ramp_ms: 0,
    };
    assert!(run_load(request.clone(), &HashMap::new())
        .expect_err("zero users")
        .contains("at least 1"));
    request.virtual_users = MAX_VIRTUAL_USERS + 1;
    assert!(run_load(request.clone(), &HashMap::new())
        .expect_err("too many users")
        .contains("capped"));
    request.virtual_users = 10;
    request.concurrency = 0;
    assert!(run_load(request.clone(), &HashMap::new())
        .expect_err("zero workers")
        .contains("concurrency"));
    request.concurrency = MAX_CONCURRENCY + 1;
    assert!(run_load(request, &HashMap::new())
        .expect_err("too many workers")
        .contains("concurrency"));
}

#[test]
fn store_round_trips_endpoints_scenarios_and_masked_auth() {
    let dir = std::env::temp_dir().join(format!(
        "fnscope-api-workbench-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let store = Store::open(dir.join("test.db")).expect("store");
    let endpoint = ApiEndpoint {
        id: String::new(),
        name: "List rooms".to_owned(),
        request: ApiRequestSpec {
            method: "get".to_owned(),
            path: "/rooms".to_owned(),
            ..Default::default()
        },
        description: String::new(),
        created_at: String::new(),
        updated_at: String::new(),
    };
    let saved = store
        .save_api_endpoint(&dir, &endpoint)
        .expect("save endpoint");
    assert!(saved.id.starts_with("ep_"));
    assert_eq!(saved.request.method, "GET");
    assert_eq!(store.list_api_endpoints(&dir).expect("list").len(), 1);

    let scenario = ApiScenario {
        id: String::new(),
        name: "Flow".to_owned(),
        description: String::new(),
        steps: vec![ScenarioStep {
            id: String::new(),
            name: "step".to_owned(),
            request: ApiRequestSpec {
                method: "POST".to_owned(),
                path: "/book".to_owned(),
                ..Default::default()
            },
            captures: Vec::new(),
            assertions: Vec::new(),
        }],
        created_at: String::new(),
        updated_at: String::new(),
    };
    let saved = store
        .save_api_scenario(&dir, &scenario)
        .expect("save scenario");
    assert!(saved.id.starts_with("sc_"));
    assert!(saved.steps[0].id.starts_with("stp_"));
    assert_eq!(store.list_api_scenarios(&dir).expect("list").len(), 1);

    let auth = AuthProfile {
        id: String::new(),
        name: "Bearer".to_owned(),
        kind: "bearer".to_owned(),
        secret: Some("secret-1".to_owned()),
        ..Default::default()
    };
    let saved = store.save_auth_profile(&dir, &auth).expect("save auth");
    assert!(saved.id.starts_with("auth_"));
    let listed = store.list_auth_profiles(&dir).expect("list auth");
    assert_eq!(listed.len(), 1);
    let masked = listed[0].masked();
    assert_eq!(masked["secretSet"], json!(true));
    assert!(masked.get("secret").is_none());
    let serialized = serde_json::to_string(&listed[0]).expect("serialize");
    assert!(!serialized.contains("secret-1"));
    let update = AuthProfile {
        id: saved.id.clone(),
        name: "Bearer renamed".to_owned(),
        kind: "bearer".to_owned(),
        secret: None,
        ..Default::default()
    };
    let updated = store.save_auth_profile(&dir, &update).expect("update auth");
    assert_eq!(updated.secret.as_deref(), Some("secret-1"));
    assert!(store
        .delete_api_endpoint(&dir, &saved_ep_id(&store, &dir))
        .expect("delete"));
    let _ = std::fs::remove_dir_all(&dir);
}

fn saved_ep_id(store: &Store, dir: &std::path::Path) -> String {
    store
        .list_api_endpoints(dir)
        .expect("list")
        .first()
        .map(|endpoint| endpoint.id.clone())
        .unwrap_or_default()
}

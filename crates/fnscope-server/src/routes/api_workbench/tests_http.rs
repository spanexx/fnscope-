//! HTTP-backed tests: tiny loopback responder for scenario and load execution.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use fnscope_store::{
    ApiAssertion, ApiRequestSpec, ApiScenario, AuthProfile, ScenarioCapture, ScenarioStep,
};
use serde_json::json;

use super::*;

fn profiles(profile: AuthProfile) -> HashMap<String, AuthProfile> {
    HashMap::from([(profile.id.clone(), profile)])
}

fn start_server(
    responses: Vec<(u16, String)>,
) -> (String, Arc<Mutex<Vec<String>>>, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
    let port = listener.local_addr().expect("addr").port();
    let captured = Arc::new(Mutex::new(Vec::new()));
    let captured_clone = Arc::clone(&captured);
    let handle = std::thread::spawn(move || {
        for (status, body) in responses {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let mut buffer = Vec::new();
            let mut chunk = [0u8; 4096];
            let header_end;
            loop {
                let read = stream.read(&mut chunk).unwrap_or(0);
                if read == 0 {
                    header_end = buffer.len();
                    break;
                }
                buffer.extend_from_slice(&chunk[..read]);
                if let Some(position) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
                    header_end = position + 4;
                    break;
                }
            }
            let headers = String::from_utf8_lossy(&buffer[..header_end]).to_string();
            let content_length = headers
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    if name.eq_ignore_ascii_case("content-length") {
                        value.trim().parse::<usize>().ok()
                    } else {
                        None
                    }
                })
                .unwrap_or(0);
            while buffer.len() < header_end + content_length {
                let read = stream.read(&mut chunk).unwrap_or(0);
                if read == 0 {
                    break;
                }
                buffer.extend_from_slice(&chunk[..read]);
            }
            let body_text = String::from_utf8_lossy(&buffer[header_end..]).to_string();
            captured_clone
                .lock()
                .expect("capture lock")
                .push(format!("{headers}\n{body_text}"));
            let reason = match status {
                200 => "OK",
                201 => "Created",
                409 => "Conflict",
                _ => "Status",
            };
            let response = format!(
                "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        }
    });
    (format!("http://127.0.0.1:{port}"), captured, handle)
}

#[test]
fn scenario_captures_variables_and_applies_auth_to_next_step() {
    let (base_url, captured, handle) = start_server(vec![
        (
            201,
            "{\"reservation\":{\"id\":\"res_9\",\"status\":\"confirmed\"}}".to_owned(),
        ),
        (200, "{\"ok\":true}".to_owned()),
    ]);
    let auth = AuthProfile {
        id: "auth_1".to_owned(),
        name: "Bearer".to_owned(),
        kind: "bearer".to_owned(),
        secret: Some("test-token".to_owned()),
        ..Default::default()
    };
    let scenario = ApiScenario {
        id: "sc".to_owned(),
        name: "Stay".to_owned(),
        description: String::new(),
        steps: vec![
            ScenarioStep {
                id: "s1".to_owned(),
                name: "book".to_owned(),
                request: ApiRequestSpec {
                    method: "POST".to_owned(),
                    path: "/book".to_owned(),
                    body: "{}".to_owned(),
                    ..Default::default()
                },
                captures: vec![ScenarioCapture {
                    name: "reservationId".to_owned(),
                    from: "body.reservation.id".to_owned(),
                }],
                assertions: vec![ApiAssertion {
                    id: "a1".to_owned(),
                    kind: "status".to_owned(),
                    path: String::new(),
                    op: "eq".to_owned(),
                    expected: json!(201),
                    label: String::new(),
                }],
            },
            ScenarioStep {
                id: "s2".to_owned(),
                name: "check in".to_owned(),
                request: ApiRequestSpec {
                    method: "POST".to_owned(),
                    path: "/checkIn".to_owned(),
                    body: "{\"reservationId\":\"{{reservationId}}\"}".to_owned(),
                    auth_profile_id: Some("auth_1".to_owned()),
                    ..Default::default()
                },
                captures: Vec::new(),
                assertions: vec![ApiAssertion {
                    id: "a2".to_owned(),
                    kind: "status".to_owned(),
                    path: String::new(),
                    op: "eq".to_owned(),
                    expected: json!(200),
                    label: String::new(),
                }],
            },
        ],
        created_at: String::new(),
        updated_at: String::new(),
    };
    let report = run_scenario(&scenario, &base_url, &HashMap::new(), &profiles(auth), true);
    handle.join().expect("server thread");
    assert!(report.ok, "{:?}", report.steps);
    assert_eq!(report.passed_steps, 2);
    assert_eq!(report.assertions_passed, 2);
    assert_eq!(
        report.variables.get("reservationId").map(String::as_str),
        Some("res_9")
    );
    let requests = captured.lock().expect("requests");
    assert_eq!(requests.len(), 2);
    let second = requests[1].to_lowercase();
    assert!(
        second.contains("authorization: bearer test-token"),
        "{second}"
    );
    assert!(second.contains("res_9"), "{second}");
}

#[test]
fn scenario_failure_skips_remaining_steps() {
    let (base_url, captured, handle) = start_server(vec![(
        409,
        "{\"error\":\"ROOM_ALREADY_BOOKED\"}".to_owned(),
    )]);
    let scenario = ApiScenario {
        id: "sc".to_owned(),
        name: "Fail".to_owned(),
        description: String::new(),
        steps: vec![
            ScenarioStep {
                id: "s1".to_owned(),
                name: "book".to_owned(),
                request: ApiRequestSpec {
                    method: "POST".to_owned(),
                    path: "/book".to_owned(),
                    ..Default::default()
                },
                captures: Vec::new(),
                assertions: vec![ApiAssertion {
                    id: "a1".to_owned(),
                    kind: "status".to_owned(),
                    path: String::new(),
                    op: "eq".to_owned(),
                    expected: json!(201),
                    label: String::new(),
                }],
            },
            ScenarioStep {
                id: "s2".to_owned(),
                name: "never".to_owned(),
                request: ApiRequestSpec {
                    method: "GET".to_owned(),
                    path: "/never".to_owned(),
                    ..Default::default()
                },
                captures: Vec::new(),
                assertions: Vec::new(),
            },
        ],
        created_at: String::new(),
        updated_at: String::new(),
    };
    let report = run_scenario(&scenario, &base_url, &HashMap::new(), &HashMap::new(), true);
    handle.join().expect("server thread");
    assert!(!report.ok);
    assert_eq!(report.failed_steps, 1);
    assert_eq!(report.skipped_steps, 1);
    assert_eq!(report.steps[0].state, "failed");
    assert!(report.steps[0]
        .error
        .as_deref()
        .is_some_and(|text| text.contains("got 409")));
    assert_eq!(report.steps[1].state, "skipped");
    assert_eq!(captured.lock().expect("requests").len(), 1);
}

#[test]
fn load_simulation_reports_users_latency_and_status() {
    let responses = (0..20)
        .map(|_| (200u16, "{\"ok\":true}".to_owned()))
        .collect::<Vec<_>>();
    let (base_url, _captured, handle) = start_server(responses);
    let request = LoadRequest {
        base_url: base_url.clone(),
        variables: HashMap::new(),
        request: ApiRequestSpec {
            method: "GET".to_owned(),
            path: "/rooms".to_owned(),
            ..Default::default()
        },
        virtual_users: 20,
        concurrency: 4,
        duration_ms: 0,
        ramp_ms: 0,
    };
    let report = run_load(request, &HashMap::new()).expect("load");
    handle.join().expect("server thread");
    assert_eq!(report.requested_users, 20);
    assert_eq!(report.simulated_users, 20);
    assert_eq!(report.failed, 0);
    assert_eq!(report.verdict, "healthy");
    assert_eq!(report.status_counts.get("200"), Some(&20));
    assert!(!report.buckets.is_empty());
    assert!(report.rps > 0.0);
}

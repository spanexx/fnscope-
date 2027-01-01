use super::*;
use axum::body::Body;

fn request(uri: &str, headers: &[(&str, &str)]) -> Request {
    let mut builder = Request::builder().uri(uri);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    builder.body(Body::empty()).expect("valid request")
}

#[test]
fn daemon_token_accepts_bearer_header_query_and_cookie() {
    let bearer = request("/api/daemon/status", &[("authorization", "Bearer secret")]);
    assert!(daemon_token_authorized("secret", bearer.headers(), None));
    let header = request("/api/daemon/status", &[("x-fnscope-token", "secret")]);
    assert!(daemon_token_authorized("secret", header.headers(), None));
    let cookie = request(
        "/api/daemon/status",
        &[("cookie", "a=1; fnscope_token=secret")],
    );
    assert!(daemon_token_authorized("secret", cookie.headers(), None));
    assert!(daemon_token_authorized(
        "secret",
        &HeaderMap::new(),
        Some("secret")
    ));
}

#[test]
fn daemon_token_rejects_missing_or_wrong_token() {
    let wrong = request("/api/daemon/status", &[("authorization", "Bearer nope")]);
    assert!(!daemon_token_authorized(
        "secret",
        wrong.headers(),
        Some("other")
    ));
    assert!(!daemon_token_authorized("secret", &HeaderMap::new(), None));
}

#[test]
fn daemon_auth_decision_guards_api_but_allows_health_and_static_root() {
    let health = request("/api/health", &[]);
    assert!(matches!(
        daemon_auth_decision("secret", &health),
        DaemonAuth::Allowed(None)
    ));
    let root = request("/?token=secret", &[]);
    match daemon_auth_decision("secret", &root) {
        DaemonAuth::Allowed(Some(cookie)) => assert!(cookie.contains("fnscope_token=secret")),
        other => panic!("root with token must set cookie: {other:?}"),
    }
    let mutation = request("/api/workspace/refresh", &[]);
    match daemon_auth_decision("secret", &mutation) {
        DaemonAuth::Rejected(response) => {
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED)
        }
        other => panic!("unauthenticated API call must be rejected: {other:?}"),
    }
    let authorized = request(
        "/api/workspace/refresh",
        &[("authorization", "Bearer secret")],
    );
    assert!(matches!(
        daemon_auth_decision("secret", &authorized),
        DaemonAuth::Allowed(None)
    ));
}

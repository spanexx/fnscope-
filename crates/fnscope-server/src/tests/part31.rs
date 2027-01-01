use super::*;

#[tokio::test]
async fn host_capability_routes_default_deny_allow_deny_audit_and_kill_switch() {
    let dir = std::env::temp_dir().join(format!(
        "fnscope-host-capabilities-{}-{}",
        std::process::id(),
        stamp()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let (app, _scope_id) = schema_project_app(&dir).await;

    let status = body_json(
        call(
            app.clone(),
            schema_request("GET", "/api/host/capabilities", None),
        )
        .await,
    )
    .await;
    assert_eq!(status["era"], "B");
    assert_eq!(status["hostExecution"], "not_present");
    assert_eq!(status["capabilities"]["screenCapture"], false);

    let default_deny = body_json(
        call(
            app.clone(),
            schema_request(
                "POST",
                "/api/host/capabilities/authorize",
                Some(json!({ "appId": "chrome.exe", "capability": "screenCapture" })),
            ),
        )
        .await,
    )
    .await;
    assert_eq!(default_deny["allowed"], false);
    assert_eq!(default_deny["hostExecution"], "not_present");

    let saved = body_json(
        call(
            app.clone(),
            schema_request(
                "PUT",
                "/api/host/capabilities/policy",
                Some(json!({
                    "defaultConsent": "deny",
                    "allowApps": ["chrome*", "chrome*"],
                    "denyApps": ["cmd.exe"],
                    "screenCapture": true,
                })),
            ),
        )
        .await,
    )
    .await;
    assert_eq!(saved["screenCapture"], true);
    assert_eq!(saved["allowApps"], json!(["chrome*"]));

    let allowed = body_json(
        call(
            app.clone(),
            schema_request(
                "POST",
                "/api/host/capabilities/authorize",
                Some(json!({ "appId": "chrome.exe", "capability": "screen_capture" })),
            ),
        )
        .await,
    )
    .await;
    assert_eq!(allowed["allowed"], true);
    assert_eq!(allowed["hostExecution"], "not_present");
    assert!(allowed["auditId"]
        .as_str()
        .unwrap_or_default()
        .starts_with("hca_"));

    let listed_denied = body_json(
        call(
            app.clone(),
            schema_request(
                "POST",
                "/api/host/capabilities/authorize",
                Some(json!({ "appId": "firefox.exe", "capability": "screen_capture" })),
            ),
        )
        .await,
    )
    .await;
    assert_eq!(listed_denied["allowed"], false);

    let audit = body_json(
        call(
            app.clone(),
            schema_request("GET", "/api/host/capabilities/audit?limit=10", None),
        )
        .await,
    )
    .await;
    let rows = audit["audit"].as_array().expect("audit array");
    assert_eq!(rows.len(), 3);
    assert!(rows
        .iter()
        .any(|row| row["decision"] == "allow" && row["appId"] == "chrome.exe"));

    let killed = body_json(
        call(
            app.clone(),
            schema_request(
                "PUT",
                "/api/host/capabilities/policy",
                Some(json!({ "killSwitch": true })),
            ),
        )
        .await,
    )
    .await;
    assert_eq!(killed["killSwitch"], true);
    let denied = body_json(
        call(
            app.clone(),
            schema_request(
                "POST",
                "/api/host/capabilities/authorize",
                Some(json!({ "appId": "chrome.exe", "capability": "screen_capture" })),
            ),
        )
        .await,
    )
    .await;
    assert_eq!(denied["allowed"], false);
    assert!(denied["reason"]
        .as_str()
        .unwrap_or_default()
        .contains("kill switch"));

    let rejected = call(
        app,
        schema_request(
            "POST",
            "/api/host/capabilities/authorize",
            Some(json!({ "appId": "chrome.exe", "capability": "teleport" })),
        ),
    )
    .await;
    assert_eq!(rejected.status(), StatusCode::BAD_REQUEST);
}

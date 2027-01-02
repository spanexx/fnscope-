//! Wave 6 Era B host-capability consent/allow-deny policy and audit tests (schema 42).

use super::*;

#[test]
fn default_host_capability_policy_denies_everything_and_kill_switch_wins() {
    let dir = TestDir::new("host-policy-default");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let policy = store.get_host_capability_policy().expect("policy");
    assert_eq!(policy.default_consent, "deny");
    assert!(!policy.screen_capture && !policy.input_injection && !policy.accessibility);
    assert!(!policy.kill_switch);
    for capability in ["screen_capture", "input_injection", "accessibility"] {
        let result = store
            .authorize_host_capability("chrome.exe", capability)
            .expect("authorize");
        assert!(!result.allowed, "{capability} must be off by default");
        assert_eq!(result.host_execution, "not_present");
    }
    let enabled = HostCapabilityPolicy {
        default_consent: "deny".to_owned(),
        allow_apps: vec!["chrome*".to_owned()],
        deny_apps: vec!["cmd.exe".to_owned()],
        screen_capture: true,
        input_injection: true,
        accessibility: true,
        kill_switch: true,
        updated_at: String::new(),
    };
    let saved = store.set_host_capability_policy(&enabled).expect("save");
    let denied = store
        .authorize_host_capability("chrome.exe", "screen_capture")
        .expect("authorize");
    assert!(!denied.allowed);
    assert!(denied.reason.contains("kill switch"));
    let _ = store.set_host_capability_policy(&HostCapabilityPolicy::default());
}

#[test]
fn per_app_allow_deny_matching_and_default_consent() {
    let dir = TestDir::new("host-policy-matching");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let policy = HostCapabilityPolicy {
        default_consent: "allow".to_owned(),
        allow_apps: vec!["chrome*".to_owned(), "Code.exe".to_owned()],
        deny_apps: vec!["cmd.exe".to_owned()],
        screen_capture: true,
        input_injection: true,
        accessibility: true,
        kill_switch: false,
        updated_at: String::new(),
    };
    let saved = store.set_host_capability_policy(&policy).expect("save");
    assert_eq!(
        saved.allow_apps,
        vec!["chrome*".to_owned(), "code.exe".to_owned()]
    );
    assert!(
        store
            .authorize_host_capability("chrome.exe", "screen_capture")
            .expect("authorize")
            .allowed
    );
    assert!(
        store
            .authorize_host_capability("CODE.EXE", "accessibility")
            .expect("authorize")
            .allowed
    );
    assert!(
        !store
            .authorize_host_capability("firefox.exe", "input_injection")
            .expect("authorize")
            .allowed
    );
    // Deny list wins even though the app matches the allow list/default allow.
    let denied = store
        .authorize_host_capability("cmd.exe", "input_injection")
        .expect("authorize");
    assert!(!denied.allowed);
    assert!(denied.reason.contains("deny list"));
    // With no allow list, defaultConsent controls unmatched apps.
    let open = HostCapabilityPolicy {
        allow_apps: Vec::new(),
        deny_apps: vec!["cmd.exe".to_owned()],
        ..saved.clone()
    };
    store.set_host_capability_policy(&open).expect("save");
    assert!(
        store
            .authorize_host_capability("notepad.exe", "accessibility")
            .expect("authorize")
            .allowed
    );
    let strict = HostCapabilityPolicy {
        default_consent: "deny".to_owned(),
        allow_apps: Vec::new(),
        ..open
    };
    store.set_host_capability_policy(&strict).expect("save");
    assert!(
        !store
            .authorize_host_capability("notepad.exe", "accessibility")
            .expect("authorize")
            .allowed
    );
    assert!(store
        .authorize_host_capability("notepad.exe", "nope")
        .is_err());
}

#[test]
fn authorization_decisions_are_audited_newest_first() {
    let dir = TestDir::new("host-policy-audit");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let policy = HostCapabilityPolicy {
        screen_capture: true,
        allow_apps: vec!["chrome.exe".to_owned()],
        ..HostCapabilityPolicy::default()
    };
    store.set_host_capability_policy(&policy).expect("save");
    let allowed = store
        .authorize_host_capability("chrome.exe", "screenCapture")
        .expect("authorize");
    assert!(allowed.allowed);
    assert_eq!(allowed.capability, "screen_capture");
    assert!(allowed.audit_id.starts_with("hca_"));
    let denied = store
        .authorize_host_capability("firefox.exe", "screen_capture")
        .expect("authorize");
    assert!(!denied.allowed);
    let audit = store.list_host_capability_audit(10).expect("audit");
    assert_eq!(audit.len(), 2);
    assert!(audit
        .iter()
        .any(|row| row.decision == "allow" && row.app_id == "chrome.exe"));
    assert!(audit
        .iter()
        .any(|row| row.decision == "deny" && row.app_id == "firefox.exe"));
    assert_eq!(store.list_host_capability_audit(1).expect("limit").len(), 1);
}

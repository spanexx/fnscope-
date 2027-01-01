use std::net::SocketAddr;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use fnscope_daemon::{probe_health, DaemonConfig, DaemonRuntime, DaemonStart};
use serde_json::Value;

fn temp_config(label: &str) -> DaemonConfig {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "fnscope-daemon-it-{label}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    DaemonConfig::for_db(
        Some(&dir.join("fnscope.db")),
        SocketAddr::from(([127, 0, 0, 1], 0)),
    )
}

fn agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(5)))
        .http_status_as_error(false)
        .build();
    ureq::Agent::new_with_config(config)
}

fn cleanup(config: &DaemonConfig) {
    if let Some(parent) = config.db_path.parent() {
        let _ = std::fs::remove_dir_all(parent);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn daemon_lifecycle_publishes_discovery_enforces_token_and_reuses_instance() {
    let config = temp_config("lifecycle");
    let runtime = match DaemonRuntime::start(config.clone())
        .await
        .expect("start daemon")
    {
        DaemonStart::Running(runtime) => runtime,
        DaemonStart::AlreadyRunning(existing) => panic!("unexpected existing daemon {existing:?}"),
    };
    let discovery = runtime.discovery().clone();
    let token = runtime.token().to_owned();
    assert!(discovery.port > 0);
    assert_eq!(discovery.pid, std::process::id());
    assert!(config.discovery_path.is_file());
    assert!(config.token_path.is_file());
    let health = probe_health(discovery.port).expect("healthy daemon");
    assert_eq!(health.pid, discovery.pid);
    assert_eq!(health.schema, fnscope_store::STORE_SCHEMA_VERSION);

    let base = format!("http://127.0.0.1:{}", discovery.port);
    let http = agent();
    let unauth = http
        .get(&format!("{base}/api/daemon/status"))
        .call()
        .expect("status response");
    assert_eq!(unauth.status().as_u16(), 401);

    let authorized = http
        .get(&format!("{base}/api/daemon/status"))
        .header("authorization", &format!("Bearer {token}"))
        .call()
        .expect("authenticated status");
    assert_eq!(authorized.status().as_u16(), 200);
    let mut response = authorized;
    let body: Value = serde_json::from_str(&response.body_mut().read_to_string().unwrap()).unwrap();
    assert_eq!(body["daemon"], true);
    assert_eq!(body["authRequired"], true);
    assert_eq!(body["pid"], discovery.pid);

    let root = http
        .get(&format!("{base}/?token={token}"))
        .call()
        .expect("tokenized root");
    assert_eq!(root.status().as_u16(), 200);
    let cookie = root
        .headers()
        .get("set-cookie")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    assert!(
        cookie.contains("fnscope_token="),
        "cookie missing: {cookie:?}"
    );

    let unauth_refresh = http
        .post(&format!("{base}/api/workspace/refresh"))
        .send_empty()
        .expect("unauth refresh response");
    assert_eq!(unauth_refresh.status().as_u16(), 401);
    let auth_refresh = http
        .post(&format!("{base}/api/workspace/refresh"))
        .header("authorization", &format!("Bearer {token}"))
        .send_empty()
        .expect("auth refresh response");
    assert_eq!(auth_refresh.status().as_u16(), 200);

    match DaemonRuntime::start(config.clone())
        .await
        .expect("second start")
    {
        DaemonStart::AlreadyRunning(existing) => {
            assert_eq!(existing.pid, discovery.pid);
            assert_eq!(existing.port, discovery.port);
        }
        DaemonStart::Running(_) => panic!("second start must reuse the healthy daemon"),
    }

    runtime.shutdown().await;
    assert!(!config.discovery_path.exists());
    assert!(!config.lock_path.exists());
    assert!(probe_health(discovery.port).is_none());

    let restarted = match DaemonRuntime::start(config.clone()).await.expect("restart") {
        DaemonStart::Running(runtime) => runtime,
        DaemonStart::AlreadyRunning(existing) => panic!("restart reused stale {existing:?}"),
    };
    restarted.shutdown().await;
    cleanup(&config);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stale_discovery_is_replaced_and_auth_rejects_wrong_token() {
    let config = temp_config("stale");
    config.ensure_dirs().expect("dirs");
    let stale = fnscope_daemon::DaemonDiscovery {
        port: 9,
        pid: 0,
        version: "old".to_owned(),
        started_at: "2020-01-01T00:00:00Z".to_owned(),
        schema: 1,
        token_file: config.token_path.clone(),
        db: Some(config.db_path.clone()),
        ui_hash: "old".to_owned(),
    };
    std::fs::write(&config.discovery_path, serde_json::to_vec(&stale).unwrap()).unwrap();
    let runtime = match DaemonRuntime::start(config.clone())
        .await
        .expect("start over stale")
    {
        DaemonStart::Running(runtime) => runtime,
        DaemonStart::AlreadyRunning(existing) => panic!("stale reused {existing:?}"),
    };
    let discovery = runtime.discovery().clone();
    let base = format!("http://127.0.0.1:{}", discovery.port);
    let http = agent();
    let wrong = http
        .get(&format!("{base}/api/daemon/status"))
        .header("authorization", "Bearer wrong")
        .call()
        .expect("wrong token response");
    assert_eq!(wrong.status().as_u16(), 401);
    runtime.shutdown().await;
    cleanup(&config);
}

use super::*;
use std::time::{Duration, Instant};

fn command_request(command: &str) -> CreateRequest {
    CreateRequest {
        owner: "agent".to_owned(),
        title: None,
        command: Some(command.to_owned()),
        cwd: None,
        scope_id: None,
        rows: Some(24),
        cols: Some(80),
    }
}

fn user_request() -> CreateRequest {
    CreateRequest {
        owner: "user".to_owned(),
        title: None,
        command: None,
        cwd: None,
        scope_id: None,
        rows: Some(24),
        cols: Some(80),
    }
}

fn wait_until_done(session: &Arc<Session>) -> bool {
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(10) {
        if session.is_done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    false
}

fn wait_until_removed(registry: &SessionRegistry, id: &str, budget: Duration) -> bool {
    let started = Instant::now();
    while started.elapsed() < budget {
        if registry.get(id).is_none() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    false
}

fn sleep_command() -> &'static str {
    if cfg!(windows) {
        "Start-Sleep -Seconds 30"
    } else {
        "sleep 30"
    }
}

#[test]
fn a_command_session_exits_with_a_clean_digest() {
    let registry = SessionRegistry::new();
    let view = registry
        .create(command_request("printf terminal-ok"))
        .expect("create");
    assert_eq!(owner_label(view.owner), "agent");
    let session = registry.get(&view.id).expect("session");
    assert!(wait_until_done(&session), "command did not finish");
    let code = session.exit_code().expect("exit code");
    let digest = session.digest("printf terminal-ok", code, session.elapsed_ms());
    assert!(digest.contains("terminal-ok"), "digest: {digest}");
    assert!(!digest.contains('\u{1b}'), "digest contains an escape");
    assert!(digest.starts_with("printf terminal-ok \u{b7} exit 0"));
    assert!(registry.remove(&view.id));
    assert!(registry.get(&view.id).is_none());
}

#[test]
fn a_user_shell_accepts_input_and_returns_a_tail() {
    let registry = SessionRegistry::new();
    let view = registry.create(user_request()).expect("create");
    let session = registry.get(&view.id).expect("session");
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(5) {
        let tail = session.tail(25);
        if tail.contains('$') || tail.contains('#') || tail.contains('>') {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    session.write("echo shell-$((1+1))-ok\r").expect("write");
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(10) {
        if session.tail(25).contains("shell-2-ok") {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let tail = session.tail(25);
    assert!(
        tail.contains("shell-2-ok"),
        "tail: {tail:?} status: {:?} exit: {:?}",
        session.status(),
        session.exit_code()
    );
    registry.remove(&view.id);
}

#[test]
fn a_command_session_accepts_input() {
    let command = if cfg!(windows) {
        "$line = [Console]::In.ReadLine(); Write-Output $line"
    } else {
        "cat"
    };
    let registry = SessionRegistry::new();
    let view = registry.create(command_request(command)).expect("create");
    let session = registry.get(&view.id).expect("session");
    std::thread::sleep(Duration::from_millis(300));
    session.write("hello-input\r").expect("write");
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(10) {
        if session.tail(25).contains("hello-input") {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let tail = session.tail(25);
    assert!(tail.contains("hello-input"), "tail: {tail:?}");
    registry.remove(&view.id);
}

#[test]
fn list_is_oldest_first_and_resize_is_accepted() {
    let registry = SessionRegistry::new();
    let first = registry.create(user_request()).expect("first");
    let second = registry.create(user_request()).expect("second");
    let sessions = registry.list();
    assert_eq!(
        sessions.first().map(|view| view.id.as_str()),
        Some(first.id.as_str())
    );
    assert!(sessions.iter().any(|view| view.id == second.id));
    let session = registry.get(&second.id).expect("second session");
    session.resize(40, 100).expect("resize");
    registry.remove(&first.id);
    registry.remove(&second.id);
}

#[test]
fn evicts_oldest_exited_session_when_the_cap_is_full() {
    let registry = SessionRegistry::new().with_max_sessions(2);
    let first = registry
        .create(command_request("printf first"))
        .expect("first");
    let first_session = registry.get(&first.id).expect("first session");
    assert!(wait_until_done(&first_session));
    let second = registry
        .create(command_request("printf second"))
        .expect("second");
    let second_session = registry.get(&second.id).expect("second session");
    assert!(wait_until_done(&second_session));
    let live = registry
        .create(command_request(sleep_command()))
        .expect("live");
    assert!(
        registry.get(&first.id).is_none(),
        "oldest exited session must be evicted"
    );
    assert!(registry.get(&second.id).is_some());
    assert!(registry.get(&live.id).is_some());
    registry.shutdown_all();
}

#[test]
fn refuses_a_new_session_when_every_slot_is_live() {
    let registry = SessionRegistry::new().with_max_sessions(1);
    let live = registry
        .create(command_request(sleep_command()))
        .expect("live");
    let error = match registry.create(command_request("printf extra")) {
        Ok(_) => panic!("a live session must not be evicted for a new one"),
        Err(error) => error,
    };
    assert!(error.contains("too many terminal sessions"), "{error}");
    assert!(registry.get(&live.id).is_some());
    registry.shutdown_all();
}

#[test]
fn expired_exited_sessions_are_reaped_in_the_background() {
    let policy = LifecyclePolicy {
        agent_exited_ttl: Duration::from_millis(60),
        user_exited_ttl: Duration::from_millis(60),
        sweep_interval: Duration::from_millis(20),
    };
    let registry = SessionRegistry::with_policy(policy);
    let created = registry
        .create(command_request("printf ttl"))
        .expect("create");
    let session = registry.get(&created.id).expect("session");
    assert!(wait_until_done(&session));
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        if registry.sessions.lock().expect("map").is_empty() {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("expired exited session was never reaped");
}

#[test]
fn a_per_session_retire_grace_delays_agent_cleanup() {
    let policy = LifecyclePolicy {
        agent_exited_ttl: Duration::from_secs(30),
        user_exited_ttl: Duration::from_secs(30),
        sweep_interval: Duration::from_millis(20),
    };
    let registry = SessionRegistry::with_policy(policy);
    let created = registry
        .create(command_request("printf grace"))
        .expect("create");
    let session = registry.get(&created.id).expect("session");
    session.set_retire_grace(Duration::from_millis(60));
    assert!(wait_until_done(&session));
    assert!(wait_until_removed(
        &registry,
        &created.id,
        Duration::from_secs(2)
    ));
}

#[test]
fn remove_for_project_kills_bound_sessions_and_leaves_other_scopes() {
    let root = std::env::temp_dir().join(format!(
        "fnscope-terminal-project-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    std::fs::create_dir_all(&root).expect("project root");
    let registry = SessionRegistry::new();
    let mut scoped = command_request(sleep_command());
    scoped.scope_id = Some("project-a".to_owned());
    scoped.cwd = Some(root.to_string_lossy().into_owned());
    let bound = registry.create(scoped).expect("bound");
    let mut other_request = command_request(sleep_command());
    other_request.scope_id = Some("project-b".to_owned());
    let other = registry.create(other_request).expect("other");
    assert_eq!(
        registry.remove_for_project("project-a", &root),
        1,
        "only project-a session is removed"
    );
    assert!(registry.get(&bound.id).is_none());
    assert!(registry.get(&other.id).is_some());
    registry.shutdown_all();
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn shutdown_kills_every_session_and_clears_the_registry() {
    let registry = SessionRegistry::new();
    let first = registry
        .create(command_request(sleep_command()))
        .expect("first");
    let second = registry.create(user_request()).expect("second");
    let first_session = registry.get(&first.id).expect("first session");
    let second_session = registry.get(&second.id).expect("second session");
    assert_eq!(registry.shutdown_all(), 2);
    assert!(first_session.is_done());
    assert!(second_session.is_done());
    assert!(registry.list().is_empty());
}

#[cfg(unix)]
#[test]
fn process_tree_kill_reaches_children_in_the_pty_group() {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let marker = std::env::temp_dir().join(format!(
        "fnscope-terminal-child-{}-{stamp}",
        std::process::id()
    ));
    let registry = SessionRegistry::new();
    let command = format!("sleep 30 & echo $! > '{}'; wait", marker.to_string_lossy());
    let created = registry.create(command_request(&command)).expect("create");
    let deadline = Instant::now() + Duration::from_secs(5);
    let pid = loop {
        if let Ok(text) = std::fs::read_to_string(&marker) {
            if let Ok(pid) = text.trim().parse::<i32>() {
                break pid;
            }
        }
        assert!(Instant::now() < deadline, "child pid marker never appeared");
        std::thread::sleep(Duration::from_millis(25));
    };
    assert_eq!(registry.shutdown_all(), 1);
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        // SAFETY: signal 0 only checks whether the recorded pid still exists.
        let alive = unsafe { libc::kill(pid, 0) } == 0;
        if !alive || Instant::now() >= deadline {
            assert!(!alive, "child process {pid} survived session teardown");
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = std::fs::remove_file(marker);
}

#[test]
fn remove_for_scope_kills_only_terminals_owned_by_that_scope() {
    let registry = SessionRegistry::new();
    let mut alpha = command_request("echo alpha");
    alpha.scope_id = Some("alpha".to_owned());
    let alpha = registry.create(alpha).expect("alpha session");
    let mut beta = command_request("echo beta");
    beta.scope_id = Some("beta".to_owned());
    let beta = registry.create(beta).expect("beta session");
    assert_eq!(registry.remove_for_scope("alpha"), 1);
    assert!(registry.get(&alpha.id).is_none());
    assert!(registry.get(&beta.id).is_some());
    assert!(registry.remove(&beta.id));
}

#[test]
fn status_and_owner_labels_are_stable() {
    assert_eq!(status_label(SessionStatus::AwaitingInput), "awaiting_input");
    assert_eq!(owner_label(Owner::Agent), "agent");
}

#[test]
fn awaiting_input_keeps_its_explicit_wire_name() {
    assert_eq!(
        serde_json::to_string(&SessionStatus::AwaitingInput).expect("serialize"),
        "\"awaiting_input\""
    );
    assert_eq!(
        serde_json::to_string(&SessionStatus::Running).expect("serialize"),
        "\"running\""
    );
}

use super::opencode_v2::ApiVersion;
use super::*;
use std::sync::atomic::AtomicUsize;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_sidecar_dir(label: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(1);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = env::temp_dir().join(format!(
        "fnscope-sidecar-adapter-{label}-{}-{nanos}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    fs::create_dir_all(&dir).expect("sidecar test dir");
    fs::write(dir.join("opencode.json"), "{}").expect("config");
    fs::write(dir.join("opencode.log"), "log").expect("log");
    dir
}

fn idle_child() -> Child {
    let mut command = if cfg!(windows) {
        let mut command = Command::new("cmd");
        command.args(["/C", "ping", "-n", "30", "127.0.0.1"]);
        command
    } else {
        let mut command = Command::new("sleep");
        command.arg("30");
        command
    };
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    hide_console(&mut command);
    command.spawn().expect("spawn idle test child")
}

fn sidecar_for(dir: PathBuf, child: Child) -> Sidecar {
    Sidecar {
        base_url: "http://127.0.0.1:1".to_owned(),
        child: Mutex::new(child),
        log_path: dir.join("opencode.log"),
        directory: dir,
        config_json: "{}".to_owned(),
        turn_env: String::new(),
        api_version: ApiVersion::V1,
        auth_header: None,
        server_version: None,
        dir_cleanup: AtomicBool::new(true),
    }
}

#[test]
fn sidecar_shutdown_idle_terminates_process_and_removes_directory_once() {
    let dir = temp_sidecar_dir("shutdown");
    let sidecar = sidecar_for(dir.clone(), idle_child());
    assert!(sidecar.is_alive());
    assert!(dir.exists());

    sidecar.shutdown_idle();
    assert!(!sidecar.is_alive());
    assert!(!dir.exists());
    sidecar.shutdown_idle();
    assert!(!dir.exists());
}

#[test]
fn sidecar_release_temp_ownership_protects_replacement_directory() {
    let dir = temp_sidecar_dir("shared");
    let old = sidecar_for(dir.clone(), idle_child());
    old.release_temp_ownership();
    old.shutdown_idle();
    assert!(!old.is_alive());
    assert!(
        dir.exists(),
        "released directory belongs to the replacement"
    );

    fs::write(dir.join("opencode.json"), "replacement").expect("replacement config");
    drop(old);
    assert!(dir.exists());
    assert_eq!(
        fs::read_to_string(dir.join("opencode.json")).expect("replacement config readable"),
        "replacement"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn failed_sidecar_spawn_removes_the_scope_temp_directory() {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let key = format!("failed-spawn-{}-{stamp}", std::process::id());
    let directory = env::temp_dir()
        .join(SIDECAR_TEMP_DIR)
        .join(sanitize_component(&key));
    let root = env::temp_dir();
    let missing_binary = root.join(format!("fnscope-missing-opencode-{stamp}"));
    let result = spawn_sidecar(
        &missing_binary,
        &key,
        "project",
        &root,
        "http://127.0.0.1:1",
        None,
        "{}",
        "mcp",
        "build",
        "full",
        None,
        None,
    );
    assert!(result.is_err(), "missing binary must fail startup");
    assert!(
        !directory.exists(),
        "failed spawn must remove its per-scope temp directory"
    );
    let _ = fs::remove_dir_all(&directory);
}

#[test]
fn sidecar_drop_terminates_process_and_removes_directory() {
    let dir = temp_sidecar_dir("drop");
    let sidecar = sidecar_for(dir.clone(), idle_child());
    drop(sidecar);
    assert!(!dir.exists());
}

use super::*;
use crate::temp_owner;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn unique_scope(tag: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("spill-test-{tag}-{}-{nanos}", std::process::id())
}

fn temp_root(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "fnscope-spill-{tag}-{}-{nanos}",
        std::process::id()
    ))
}

fn age_file(path: &Path, seconds: u64) {
    let file = fs::File::options()
        .write(true)
        .open(path)
        .expect("open for mtime");
    file.set_modified(UNIX_EPOCH + Duration::from_secs(seconds))
        .expect("set mtime");
}

fn age_file_before(path: &Path, now: SystemTime, seconds: u64) {
    let file = fs::File::options()
        .write(true)
        .open(path)
        .expect("open for mtime");
    file.set_modified(now - Duration::from_secs(seconds))
        .expect("set mtime");
}

#[test]
fn spill_writes_complete_content_under_the_scope_folder() {
    let scope = unique_scope("complete");
    let content = format!("first\n{}\nlast", "x".repeat(30_000));
    let path = write_file(&scope, "call-1.json", &content).expect("spill write");
    assert!(path.starts_with(spill_root()));
    assert_eq!(fs::read_to_string(&path).expect("read spill"), content);
    assert!(temp_owner::read_owner_pid(&scope_dir(&scope)).is_some());
    assert!(is_inside_spill_root(&path));
    assert_eq!(total_lines(&content), 3);
    let _ = remove_scope_dir(&scope);
}

#[test]
fn previews_are_character_safe_and_bounded() {
    let text = format!("{}TAIL", "é".repeat(50));
    let head = head_preview(&text, 10);
    let tail = tail_preview(&text, 4);
    assert_eq!(head.chars().count(), 10);
    assert_eq!(tail, "TAIL");
    assert_eq!(total_lines(""), 0);
}

#[test]
fn cleanup_removes_stale_files_and_keeps_fresh_ones() {
    let root = temp_root("cleanup");
    let scope = root.join("s9");
    fs::create_dir_all(&scope).expect("scope");
    let stale = scope.join("old.txt");
    let fresh = scope.join("new.txt");
    fs::write(&stale, "old").expect("stale");
    fs::write(&fresh, "new").expect("fresh");
    let now = SystemTime::now();
    age_file_before(&stale, now, 120);
    age_file_before(&fresh, now, 5);
    let removed = cleanup_expired_at(&root, now, Duration::from_secs(60));
    assert_eq!(removed, 1);
    assert!(!stale.exists());
    assert!(fresh.exists());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn scope_components_cannot_escape_the_spill_root() {
    let escaped = sanitize_component("../../etc");
    assert!(!escaped.contains('/') && !escaped.contains('\\'));
    assert!(!escaped.starts_with('.'));
    assert_eq!(sanitize_component(".."), "_.");
    assert_eq!(sanitize_component("s2.1"), "s2.1");
}

#[test]
fn cap_evicts_the_oldest_files_outside_the_protected_scope() {
    let root = temp_root("cap");
    let old_scope = root.join("old");
    let live_scope = root.join("live");
    fs::create_dir_all(&old_scope).expect("old scope");
    fs::create_dir_all(&live_scope).expect("live scope");
    let oldest = old_scope.join("a.txt");
    let middle = root.join("b.txt");
    let protected = live_scope.join("ctx.md");
    for path in [&oldest, &middle, &protected] {
        fs::write(path, "0123456789").expect("seed file");
    }
    age_file(&oldest, 10);
    age_file(&middle, 20);
    age_file(&protected, 5);
    let removed = enforce_cap_at(&root, 20, &live_scope);
    assert_eq!(removed, 1);
    assert!(!oldest.exists(), "oldest file evicted");
    assert!(middle.exists(), "newer file kept");
    assert!(protected.exists(), "protected scope is never evicted");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn scope_cap_evicts_the_oldest_files_inside_the_active_scope() {
    let root = temp_root("scope-cap");
    let live_scope = root.join("live");
    fs::create_dir_all(&live_scope).expect("live scope");
    let oldest = live_scope.join("a.txt");
    let newer = live_scope.join("b.txt");
    let protected = live_scope.join("c.txt");
    for path in [&oldest, &newer, &protected] {
        fs::write(path, "0123456789").expect("seed file");
    }
    age_file(&oldest, 10);
    age_file(&newer, 20);
    age_file(&protected, 5);
    let removed = enforce_scope_cap_at(&live_scope, 20, &protected);
    assert_eq!(removed, 1);
    assert!(!oldest.exists(), "oldest active-scope file evicted");
    assert!(newer.exists());
    assert!(protected.exists(), "the just-written file stays readable");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn write_caps_the_active_scope_while_preserving_the_newest_file() {
    let root = temp_root("write-scope-cap");
    let scope = unique_scope("write-cap");
    let content = "0123456789";
    let first =
        super::write_file_capped(&root, &scope, "a.txt", content, 15, 1024).expect("first write");
    let now = SystemTime::now();
    let file = fs::File::options()
        .write(true)
        .open(&first)
        .expect("open first");
    file.set_modified(now - Duration::from_secs(60))
        .expect("age first");
    let second =
        super::write_file_capped(&root, &scope, "b.txt", content, 15, 1024).expect("second write");
    assert!(!first.exists(), "older file in the active scope evicted");
    assert!(second.is_file(), "just-written file stays readable");
    assert!(temp_owner::read_owner_pid(&root.join(&scope)).is_some());
    super::lock_created().remove(&scope);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn cleanup_turn_removes_the_scope_folder_and_registry_entry() {
    let scope = unique_scope("turn");
    let path = write_file(&scope, "call.json", "{}").expect("spill write");
    assert!(path.is_file());
    assert!(created_dirs().contains(&scope));
    assert!(cleanup_turn(&scope));
    assert!(!scope_dir(&scope).exists());
    assert!(!created_dirs().contains(&scope));
    assert!(!cleanup_turn(&scope), "second cleanup is a no-op");
}

#[test]
fn turn_scope_guard_removes_the_spill_folder_on_drop() {
    let scope = unique_scope("guard");
    let path = write_file(&scope, "call.json", "{}").expect("spill write");
    assert!(path.is_file());
    {
        let _guard = TurnScopeGuard::new(&scope);
    }
    assert!(!scope_dir(&scope).exists());
    assert!(!created_dirs().contains(&scope));
}

#[test]
fn dead_instance_sweep_removes_dead_owned_scopes_and_keeps_live_ones() {
    let root = temp_root("sweep");
    let dead = root.join("dead");
    let live = root.join("live");
    fs::create_dir_all(&dead).expect("dead dir");
    fs::create_dir_all(&live).expect("live dir");
    fs::write(dead.join(temp_owner::OWNER_MARKER), "4000000").expect("dead marker");
    temp_owner::write_owner(&live).expect("live marker");
    fs::write(dead.join("old.txt"), "old").expect("dead file");
    fs::write(live.join("new.txt"), "new").expect("live file");
    let removed = sweep_dead_at(&root, |pid| pid == std::process::id());
    assert_eq!(removed, 1);
    assert!(!dead.exists());
    assert!(live.exists());
    let _ = fs::remove_dir_all(&root);
}

/// Runs the registry assertions in a child test process.
///
/// `CREATED` is process-global, so draining it beside another spill test in
/// the same binary could delete that test's folder mid-read. The child runs
/// exactly this test alone, and its registry starts empty.
#[test]
fn written_scopes_are_removed_once_by_the_created_registry() {
    const CHILD_ENV: &str = "FNSCOPE_SPILL_REGISTRY_CHILD";
    if std::env::var_os(CHILD_ENV).is_none() {
        let exe = std::env::current_exe().expect("current test binary");
        let status = std::process::Command::new(exe)
            .args([
                "spill::tests::written_scopes_are_removed_once_by_the_created_registry",
                "--exact",
            ])
            .env(CHILD_ENV, "1")
            .status()
            .expect("child test process");
        assert!(status.success(), "isolated registry test failed");
        return;
    }

    let scope = unique_scope("registry");
    let path = write_file(&scope, "call.json", "{}").expect("spill write");
    assert!(path.is_file());
    assert!(created_dirs().contains(&scope));
    assert!(remove_created_dirs() >= 1);
    assert!(!scope_dir(&scope).exists());
    assert_eq!(
        remove_created_dirs(),
        0,
        "a drained registry removes nothing"
    );
}

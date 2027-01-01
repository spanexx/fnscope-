use super::support::{FakeSidecar, Harness};
use super::IdleShutdownPolicy;
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

#[test]
fn idle_sidecar_is_reaped_after_timeout_and_reacquire_spawns_cleanly() {
    let h = Harness::new(IdleShutdownPolicy::from_secs(5));
    let lease = h.acquire("project-1");
    let first_dir = lease.dir().to_path_buf();
    assert!(!lease.reused());
    assert_eq!(h.log.spawns.load(Ordering::SeqCst), 1);
    assert_eq!(h.scheduler.live_count(), 0);
    assert!(first_dir.exists());
    drop(lease);
    assert_eq!(h.scheduler.live_count(), 1);

    assert_eq!(h.scheduler.advance_to(5_999, false), 0);
    assert_eq!(h.log.shutdowns.load(Ordering::SeqCst), 0);
    assert!(first_dir.exists());

    assert_eq!(h.scheduler.advance_to(6_000, false), 1);
    assert_eq!(h.log.shutdowns.load(Ordering::SeqCst), 1);
    assert!(!first_dir.exists());

    let fresh = h.acquire("project-1");
    assert!(!fresh.reused());
    assert_eq!(h.log.spawns.load(Ordering::SeqCst), 2);
    let second_dir = fresh.dir().to_path_buf();
    assert_ne!(first_dir, second_dir);
    assert!(second_dir.exists());
    drop(fresh);
    h.scheduler.advance(5_000, false);
    assert_eq!(h.log.shutdowns.load(Ordering::SeqCst), 2);
    assert!(!second_dir.exists());
}

#[test]
fn active_lease_blocks_reap_and_stale_timer_cannot_kill_reacquired_sidecar() {
    let h = Harness::new(IdleShutdownPolicy::from_secs(5));
    let lease = h.acquire("project-1");
    drop(lease);
    assert_eq!(h.scheduler.live_count(), 1);

    h.clock.advance(2_000);
    let active = h.acquire("project-1");
    assert!(active.reused());
    assert_eq!(h.log.spawns.load(Ordering::SeqCst), 1);
    assert_eq!(h.scheduler.live_count(), 0);
    let dir = active.dir().to_path_buf();

    h.clock.advance(3_000);
    assert_eq!(h.scheduler.fire_due(true), 1);
    assert_eq!(h.log.shutdowns.load(Ordering::SeqCst), 0);
    assert!(dir.exists());

    drop(active);
    assert_eq!(h.scheduler.live_count(), 1);
    h.scheduler.advance(5_000, false);
    assert_eq!(h.log.shutdowns.load(Ordering::SeqCst), 1);
    assert!(!dir.exists());
}

#[test]
fn replacement_with_active_lease_releases_temp_ownership_and_new_generation_reaps() {
    let h = Harness::new(IdleShutdownPolicy::from_secs(5));
    let old = h.acquire("project-1");
    let old_dir = old.dir().to_path_buf();
    let seen = Arc::new(AtomicUsize::new(0));
    let seen_before = Arc::clone(&seen);
    let log = Arc::clone(&h.log);
    let old_dir_before = old_dir.clone();
    let new = h
        .pool
        .ensure(
            "project-1",
            |_| false,
            |sidecar| {
                assert_eq!(sidecar.dir(), old_dir_before.as_path());
                assert!(old_dir_before.exists());
                seen_before.fetch_add(1, Ordering::SeqCst);
            },
            || Ok::<_, String>(FakeSidecar::new("project-1", &log)),
        )
        .expect("replace fake sidecar");
    assert_eq!(seen.load(Ordering::SeqCst), 1);
    assert!(!new.reused());
    assert_eq!(h.log.spawns.load(Ordering::SeqCst), 2);
    assert_eq!(h.log.released.load(Ordering::SeqCst), 1);
    assert_eq!(h.log.shutdowns.load(Ordering::SeqCst), 0);
    assert!(old_dir.exists());
    assert_ne!(old_dir, new.dir());

    drop(old);
    assert_eq!(h.scheduler.live_count(), 0);
    drop(new);
    assert_eq!(h.scheduler.live_count(), 1);
    h.scheduler.advance(5_000, false);
    assert_eq!(h.log.shutdowns.load(Ordering::SeqCst), 1);
    let _ = fs::remove_dir_all(old_dir);
}

#[test]
fn watcher_sidecars_reap_independently_from_the_main_scope() {
    let h = Harness::new(IdleShutdownPolicy::from_secs(5));
    let main = h.acquire("project-1");
    let main_dir = main.dir().to_path_buf();
    let watcher = h.acquire("project-1#watcher:wat_1");
    let watcher_dir = watcher.dir().to_path_buf();

    drop(main);
    h.scheduler.advance(5_000, false);
    assert_eq!(h.log.shutdowns.load(Ordering::SeqCst), 1);
    assert!(!main_dir.exists());
    assert!(watcher_dir.exists());

    drop(watcher);
    h.scheduler.advance(5_000, false);
    assert_eq!(h.log.shutdowns.load(Ordering::SeqCst), 2);
    assert!(!watcher_dir.exists());

    let fresh = h.acquire("project-1#watcher:wat_1");
    assert!(!fresh.reused());
    assert_eq!(h.log.spawns.load(Ordering::SeqCst), 3);
    assert!(fresh.dir().exists());
    drop(fresh);
    h.scheduler.advance(5_000, false);
    assert_eq!(h.log.shutdowns.load(Ordering::SeqCst), 3);
}

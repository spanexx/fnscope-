use super::support::{FakeLog, FakeSidecar, Harness};
use super::{IdleShutdownPolicy, SidecarPool, ThreadTimerScheduler, TimerScheduler, TimerToken};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[test]
fn remove_project_prunes_main_and_watcher_sidecars_timers_and_dirs() {
    let h = Harness::new(IdleShutdownPolicy::from_secs(5));
    let main = h.acquire("project-1");
    let main_dir = main.dir().to_path_buf();
    drop(main);
    let watcher = h.acquire("project-1#watcher:wat_1");
    let watcher_dir = watcher.dir().to_path_buf();
    drop(watcher);
    let other = h.acquire("project-2");
    let other_dir = other.dir().to_path_buf();
    drop(other);
    let ten = h.acquire("project-10");
    let ten_dir = ten.dir().to_path_buf();
    drop(ten);
    assert_eq!(h.scheduler.live_count(), 4);

    assert!(h.pool.remove_project("project-1"));
    assert_eq!(h.log.shutdowns.load(Ordering::SeqCst), 2);
    assert!(!main_dir.exists() && !watcher_dir.exists());
    assert_eq!(h.scheduler.live_count(), 2);
    assert!(!h.pool.remove_project("missing"));

    h.clock.advance(5_000);
    let _ = h.scheduler.fire_due(true);
    assert_eq!(h.log.shutdowns.load(Ordering::SeqCst), 4);
    assert!(!other_dir.exists() && !ten_dir.exists());
}

#[test]
fn cleanup_with_active_watcher_lease_clears_timer_without_extra_shutdown() {
    let h = Harness::new(IdleShutdownPolicy::from_secs(5));
    let lease = h.acquire("project-1#watcher:live");
    let dir = lease.dir().to_path_buf();
    assert!(h.pool.remove_project("project-1"));
    assert_eq!(h.log.shutdowns.load(Ordering::SeqCst), 1);
    assert!(!dir.exists());
    drop(lease);
    assert_eq!(h.scheduler.live_count(), 0);
    h.scheduler.advance(5_000, true);
    assert_eq!(h.log.shutdowns.load(Ordering::SeqCst), 1);

    let fresh = h.acquire("project-1#watcher:live");
    assert!(!fresh.reused());
    drop(fresh);
    h.scheduler.advance(5_000, false);
    assert_eq!(h.log.shutdowns.load(Ordering::SeqCst), 2);
}

#[test]
fn shutdown_clears_sidecars_timers_and_allows_clean_recreation() {
    let h = Harness::new(IdleShutdownPolicy::from_secs(5));
    let main = h.acquire("project-1");
    let main_dir = main.dir().to_path_buf();
    drop(main);
    let watcher = h.acquire("project-1#watcher:wat_1");
    let watcher_dir = watcher.dir().to_path_buf();
    drop(watcher);
    assert_eq!(h.scheduler.live_count(), 2);

    h.pool.shutdown();
    assert_eq!(h.log.shutdowns.load(Ordering::SeqCst), 2);
    assert!(!main_dir.exists() && !watcher_dir.exists());
    assert_eq!(h.scheduler.live_count(), 0);
    h.clock.advance(5_000);
    let _ = h.scheduler.fire_due(true);
    assert_eq!(h.log.shutdowns.load(Ordering::SeqCst), 2);

    let fresh = h.acquire("project-1");
    assert!(!fresh.reused());
    let fresh_dir = fresh.dir().to_path_buf();
    assert!(fresh_dir.exists());
    drop(fresh);
    h.scheduler.advance(5_000, false);
    assert_eq!(h.log.shutdowns.load(Ordering::SeqCst), 3);
    assert!(!fresh_dir.exists());
}

#[test]
fn pool_drop_cleans_sidecars_and_stale_callbacks_are_inert() {
    let h = Harness::new(IdleShutdownPolicy::from_secs(5));
    let main = h.acquire("project-1");
    let main_dir = main.dir().to_path_buf();
    drop(main);
    let watcher = h.acquire("project-1#watcher:wat_1");
    let watcher_dir = watcher.dir().to_path_buf();
    drop(watcher);
    assert_eq!(h.scheduler.live_count(), 2);

    let Harness {
        clock,
        scheduler,
        log,
        pool,
    } = h;
    drop(pool);
    assert_eq!(log.shutdowns.load(Ordering::SeqCst), 2);
    assert!(!main_dir.exists() && !watcher_dir.exists());
    clock.advance(5_000);
    let _ = scheduler.fire_due(true);
    assert_eq!(log.shutdowns.load(Ordering::SeqCst), 2);
}

#[test]
fn thread_timer_scheduler_cancels_joins_and_fires() {
    let scheduler = ThreadTimerScheduler;
    let ran = Arc::new(AtomicUsize::new(0));
    let ran_cancel = Arc::clone(&ran);
    let token = scheduler.schedule(
        Duration::from_secs(60),
        Box::new(move || {
            ran_cancel.fetch_add(1, Ordering::SeqCst);
        }),
    );
    token.cancel();
    token.wait_finished();
    assert_eq!(ran.load(Ordering::SeqCst), 0);

    let fired = Arc::new(AtomicUsize::new(0));
    let fired_signal = Arc::clone(&fired);
    let token = scheduler.schedule(
        Duration::from_millis(20),
        Box::new(move || {
            fired_signal.fetch_add(1, Ordering::SeqCst);
        }),
    );
    token.wait_finished();
    assert_eq!(fired.load(Ordering::SeqCst), 1);
}

#[test]
fn production_pool_reaps_after_short_timeout() {
    let policy = IdleShutdownPolicy {
        timeout: Some(Duration::from_millis(30)),
    };
    let log = Arc::new(FakeLog::default());
    let pool = SidecarPool::with_policy(policy);
    let lease = pool
        .ensure(
            "project-1",
            |_| true,
            |_| {},
            || Ok::<_, String>(FakeSidecar::new("production", &log)),
        )
        .expect("acquire");
    let dir = lease.dir().to_path_buf();
    assert!(dir.exists());
    drop(lease);
    let deadline = Instant::now() + Duration::from_secs(3);
    while log.shutdowns.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(log.shutdowns.load(Ordering::SeqCst), 1);
    assert!(!dir.exists());
}

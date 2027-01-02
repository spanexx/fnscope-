use super::{
    IdleShutdownPolicy, IdleSidecar, SidecarClock, SidecarLease, SidecarPool, TimerScheduler,
    TimerToken,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub(crate) struct TestClock {
    now: AtomicU64,
}

impl TestClock {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            now: AtomicU64::new(1_000),
        })
    }

    pub(crate) fn advance(&self, millis: u64) {
        self.now.fetch_add(millis, Ordering::SeqCst);
    }

    pub(crate) fn set(&self, millis: u64) {
        self.now.store(millis, Ordering::SeqCst);
    }
}

impl SidecarClock for TestClock {
    fn now_ms(&self) -> u64 {
        self.now.load(Ordering::SeqCst)
    }
}

struct TestTimerSignal {
    cancelled: AtomicBool,
}

struct PendingTimer {
    due_ms: u64,
    token: Arc<TestTimerSignal>,
    callback: Mutex<Option<Box<dyn FnOnce() + Send + 'static>>>,
}

#[derive(Clone)]
pub(crate) struct TestScheduler {
    clock: Arc<TestClock>,
    pending: Arc<Mutex<Vec<PendingTimer>>>,
}

impl TestScheduler {
    pub(crate) fn new(clock: Arc<TestClock>) -> Self {
        Self {
            clock,
            pending: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub(crate) fn fire_due(&self, include_cancelled: bool) -> usize {
        let mut fired = 0;
        loop {
            let next = {
                let mut pending = self
                    .pending
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                let index = pending.iter().position(|timer| {
                    timer.due_ms <= self.clock.now_ms()
                        && (include_cancelled || !timer.token.cancelled.load(Ordering::SeqCst))
                });
                index.map(|index| pending.remove(index))
            };
            let Some(timer) = next else {
                break;
            };
            if !include_cancelled && timer.token.cancelled.load(Ordering::SeqCst) {
                continue;
            }
            let callback = {
                let mut guard = timer
                    .callback
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                guard.take()
            };
            if let Some(callback) = callback {
                callback();
                fired += 1;
            }
        }
        fired
    }

    pub(crate) fn advance_to(&self, millis: u64, include_cancelled: bool) -> usize {
        self.clock.set(millis);
        self.fire_due(include_cancelled)
    }

    pub(crate) fn advance(&self, millis: u64, include_cancelled: bool) -> usize {
        self.clock.advance(millis);
        self.fire_due(include_cancelled)
    }

    pub(crate) fn live_count(&self) -> usize {
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .iter()
            .filter(|timer| !timer.token.cancelled.load(Ordering::SeqCst))
            .count()
    }
}

struct TestTimerToken {
    signal: Arc<TestTimerSignal>,
}

impl TimerToken for TestTimerToken {
    fn cancel(&self) {
        self.signal.cancelled.store(true, Ordering::SeqCst);
    }

    fn wait_finished(&self) {}
}

impl TimerScheduler for TestScheduler {
    fn schedule(
        &self,
        delay: Duration,
        callback: Box<dyn FnOnce() + Send + 'static>,
    ) -> Box<dyn TimerToken> {
        let signal = Arc::new(TestTimerSignal {
            cancelled: AtomicBool::new(false),
        });
        let due_ms = self
            .clock
            .now_ms()
            .saturating_add(u64::try_from(delay.as_millis()).unwrap_or(u64::MAX));
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(PendingTimer {
                due_ms,
                token: Arc::clone(&signal),
                callback: Mutex::new(Some(callback)),
            });
        Box::new(TestTimerToken { signal })
    }
}

#[derive(Default)]
pub(crate) struct FakeLog {
    pub(crate) spawns: AtomicUsize,
    pub(crate) shutdowns: AtomicUsize,
    pub(crate) released: AtomicUsize,
}

pub(crate) struct FakeSidecar {
    temp_dir: PathBuf,
    log: Arc<FakeLog>,
}

impl FakeSidecar {
    pub(crate) fn new(label: &str, log: &Arc<FakeLog>) -> Self {
        log.spawns.fetch_add(1, Ordering::SeqCst);
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let safe_label: String = label
            .chars()
            .map(|ch| {
                if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') {
                    ch
                } else {
                    '_'
                }
            })
            .collect();
        let temp_dir = std::env::temp_dir().join(format!(
            "fnscope-lifecycle-{safe_label}-{}-{nanos}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir_all(&temp_dir).expect("fake sidecar dir");
        fs::write(temp_dir.join("opencode.log"), "log").expect("fake log");
        Self {
            temp_dir,
            log: Arc::clone(log),
        }
    }

    pub(crate) fn dir(&self) -> &Path {
        &self.temp_dir
    }
}

impl IdleSidecar for FakeSidecar {
    fn shutdown_idle(&self) {
        // Remove the temp dir before signaling shutdown so waiters that poll
        // `shutdowns` never observe the directory still present.
        let _ = fs::remove_dir_all(&self.temp_dir);
        self.log.shutdowns.fetch_add(1, Ordering::SeqCst);
    }

    fn release_temp_ownership(&self) {
        self.log.released.fetch_add(1, Ordering::SeqCst);
    }
}

pub(crate) struct Harness {
    pub(crate) clock: Arc<TestClock>,
    pub(crate) scheduler: TestScheduler,
    pub(crate) log: Arc<FakeLog>,
    pub(crate) pool: SidecarPool<FakeSidecar>,
}

impl Harness {
    pub(crate) fn new(policy: IdleShutdownPolicy) -> Self {
        let clock = TestClock::new();
        let scheduler = TestScheduler::new(Arc::clone(&clock));
        let log = Arc::new(FakeLog::default());
        let clock_dyn: Arc<dyn SidecarClock> = clock.clone();
        let pool = SidecarPool::with_parts(policy, clock_dyn, Box::new(scheduler.clone()));
        Self {
            clock,
            scheduler,
            log,
            pool,
        }
    }

    pub(crate) fn acquire(&self, key: &str) -> SidecarLease<FakeSidecar> {
        self.acquire_with(key, |_| true)
    }

    pub(crate) fn acquire_with(
        &self,
        key: &str,
        accept: impl FnOnce(&FakeSidecar) -> bool,
    ) -> SidecarLease<FakeSidecar> {
        let log = Arc::clone(&self.log);
        let label = key.to_owned();
        self.pool
            .ensure(
                key,
                accept,
                |_| {},
                move || Ok::<_, String>(FakeSidecar::new(&label, &log)),
            )
            .expect("acquire fake sidecar")
    }
}

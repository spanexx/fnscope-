//! Production clock and cancellable one-shot timer threads for idle shutdown.
//!
//! Each idle timer owns one short-lived thread blocked on a condition variable
//! until its deadline or cancellation, so there is no permanent polling loop.

use super::{SidecarClock, TimerScheduler, TimerToken};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub(super) struct SystemClock {
    origin: Instant,
}

impl SystemClock {
    pub(super) fn new() -> Self {
        Self {
            origin: Instant::now(),
        }
    }
}

impl SidecarClock for SystemClock {
    fn now_ms(&self) -> u64 {
        u64::try_from(self.origin.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
}

#[derive(Default)]
struct TimerSignalState {
    cancelled: bool,
}

struct TimerSignal {
    state: Mutex<TimerSignalState>,
    wake: Condvar,
}

struct ThreadTimerToken {
    signal: Arc<TimerSignal>,
    handle: Mutex<Option<JoinHandle<()>>>,
}

impl TimerToken for ThreadTimerToken {
    fn cancel(&self) {
        let mut state = self
            .signal
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.cancelled = true;
        drop(state);
        self.signal.wake.notify_all();
    }

    fn wait_finished(&self) {
        let handle = self
            .handle
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        if let Some(handle) = handle {
            let _ = handle.join();
        }
    }
}

impl Drop for ThreadTimerToken {
    fn drop(&mut self) {
        self.cancel();
    }
}

pub(crate) struct ThreadTimerScheduler;

impl TimerScheduler for ThreadTimerScheduler {
    fn schedule(
        &self,
        delay: Duration,
        callback: Box<dyn FnOnce() + Send + 'static>,
    ) -> Box<dyn TimerToken> {
        let signal = Arc::new(TimerSignal {
            state: Mutex::new(TimerSignalState::default()),
            wake: Condvar::new(),
        });
        let thread_signal = Arc::clone(&signal);
        let deadline = Instant::now() + delay;
        let handle = std::thread::Builder::new()
            .name("fnscope-opencode-idle".to_owned())
            .spawn(move || {
                let mut state = thread_signal
                    .state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                loop {
                    if state.cancelled {
                        return;
                    }
                    let now = Instant::now();
                    if now >= deadline {
                        break;
                    }
                    let (guard, _) = thread_signal
                        .wake
                        .wait_timeout(state, deadline - now)
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    state = guard;
                }
                if state.cancelled {
                    return;
                }
                drop(state);
                callback();
            })
            .ok();
        Box::new(ThreadTimerToken {
            signal,
            handle: Mutex::new(handle),
        })
    }
}

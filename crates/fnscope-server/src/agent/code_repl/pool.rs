//! Bounded pool of warm QuickJS REPL workers with idle TTL and LRU eviction.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use super::{worker_loop, ReplRequest, WorkerKey};

/// Most warm QuickJS interpreters kept alive at once across all sessions.
#[cfg(not(test))]
pub(super) const MAX_WARM_WORKERS: usize = 4;
/// Test builds run many harnesses in parallel, so they keep a larger bounded pool.
#[cfg(test)]
pub(super) const MAX_WARM_WORKERS: usize = 128;
/// Idle time after which a warm worker exits and releases its QuickJS runtime.
pub(super) const WORKER_IDLE_TTL: Duration = Duration::from_secs(10 * 60);
/// Stack reserved for each REPL worker thread; the engine sees a 1 MiB JS stack.
pub(super) const WORKER_STACK_BYTES: usize = 8 * 1024 * 1024;

/// One pooled worker entry; clones share the same request channel sender.
#[derive(Clone)]
pub(super) struct WorkerHandle {
    /// Generation used to ignore stale release/evict calls after replacement.
    pub(super) generation: u64,
    /// Channel whose disconnection makes the worker thread exit on its next poll.
    pub(super) sender: mpsc::Sender<ReplRequest>,
    /// Last acquisition or completion instant for LRU and idle expiry.
    last_used: Instant,
    /// Number of in-flight requests using this entry; idle means zero.
    busy: usize,
    /// Project scope that owns this worker, for project removal cleanup.
    project_scope_id: String,
}

type WorkerMap = HashMap<WorkerKey, WorkerHandle>;

static NEXT_WORKER: AtomicU64 = AtomicU64::new(1);
static WORKERS: OnceLock<Mutex<WorkerMap>> = OnceLock::new();

fn workers() -> &'static Mutex<WorkerMap> {
    WORKERS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn lock_workers() -> MutexGuard<'static, WorkerMap> {
    workers()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Removes idle entries whose last use is older than `ttl`.
fn sweep_idle(map: &mut WorkerMap, now: Instant, ttl: Duration) {
    map.retain(|_, handle| {
        handle.busy > 0 || now.saturating_duration_since(handle.last_used) < ttl
    });
}

/// Evicts least-recently-used entries, preferring idle ones, until one slot is free.
fn make_room(map: &mut WorkerMap, max_workers: usize) {
    while map.len() >= max_workers {
        let victim = map
            .iter()
            .min_by_key(|(_, handle)| (handle.busy > 0, handle.last_used))
            .map(|(key, _)| key.clone());
        match victim {
            Some(key) => {
                map.remove(&key);
            }
            None => break,
        }
    }
}

/// Removes every entry bound to one session key namespace.
fn retain_session(map: &mut WorkerMap, session_id: &str) {
    map.retain(|key, _| key.1.as_str() != session_id);
}

/// Removes every entry bound to one project scope.
fn retain_project(map: &mut WorkerMap, project_scope_id: &str) {
    map.retain(|_, handle| handle.project_scope_id != project_scope_id);
}

/// Drains every worker entry, dropping senders outside the map lock.
fn drain_workers(map: &mut WorkerMap) -> Vec<WorkerHandle> {
    map.drain().map(|(_, handle)| handle).collect()
}

/// Acquires an idle worker or spawns a new warm one, marking it busy in the map.
pub(super) fn acquire_worker(key: &WorkerKey, project_scope_id: &str) -> WorkerHandle {
    let mut map = lock_workers();
    let now = Instant::now();
    sweep_idle(&mut map, now, WORKER_IDLE_TTL);
    if let Some(handle) = map.get_mut(key) {
        handle.busy += 1;
        handle.last_used = now;
        if !project_scope_id.is_empty() {
            handle.project_scope_id = project_scope_id.to_owned();
        }
        return handle.clone();
    }
    let (tx, rx) = mpsc::channel::<ReplRequest>();
    let generation = NEXT_WORKER.fetch_add(1, Ordering::Relaxed);
    let thread_key = key.1.clone();
    let spawned = std::thread::Builder::new()
        .name(format!(
            "fnscope-repl-{}",
            &thread_key.chars().take(8).collect::<String>()
        ))
        .stack_size(WORKER_STACK_BYTES)
        .spawn(move || worker_loop(rx, WORKER_IDLE_TTL));
    if spawned.is_err() {
        // The failed closure dropped the receiver, so this sender is already dead.
        return WorkerHandle {
            generation,
            sender: tx,
            last_used: now,
            busy: 0,
            project_scope_id: project_scope_id.to_owned(),
        };
    }
    make_room(&mut map, MAX_WARM_WORKERS);
    let handle = WorkerHandle {
        generation,
        sender: tx,
        last_used: now,
        busy: 1,
        project_scope_id: project_scope_id.to_owned(),
    };
    map.insert(key.clone(), handle.clone());
    handle
}

/// Marks one completed request idle and refreshes its LRU timestamp.
pub(super) fn release_worker(key: &WorkerKey, generation: u64) {
    let mut map = lock_workers();
    if let Some(handle) = map
        .get_mut(key)
        .filter(|entry| entry.generation == generation)
    {
        handle.busy = handle.busy.saturating_sub(1);
        handle.last_used = Instant::now();
    }
}

/// Removes one worker entry only when its generation still matches.
pub(super) fn evict_worker(key: &WorkerKey, generation: u64) {
    let mut map = lock_workers();
    if map
        .get(key)
        .is_some_and(|stored| stored.generation == generation)
    {
        map.remove(key);
    }
}

/// Evicts every warm worker bound to one assistant session.
pub(super) fn evict_session(session_id: &str) {
    if session_id.is_empty() {
        return;
    }
    let mut map = lock_workers();
    retain_session(&mut map, session_id);
}

/// Evicts every warm worker bound to one project scope.
pub(super) fn evict_project(project_scope_id: &str) {
    if project_scope_id.is_empty() {
        return;
    }
    let mut map = lock_workers();
    retain_project(&mut map, project_scope_id);
}

/// Evicts warm workers for the given assistant session ids (exact or `:<id>` suffix).
pub(super) fn evict_sessions(session_ids: &[String]) -> usize {
    if session_ids.is_empty() {
        return 0;
    }
    let mut map = lock_workers();
    let before = map.len();
    map.retain(|key, _| {
        !session_ids
            .iter()
            .any(|id| key.1 == *id || key.1.ends_with(&format!(":{id}")))
    });
    before - map.len()
}

/// Evicts warm workers for exact snapshot keys.
pub(super) fn evict_snapshot_keys(keys: &[String]) -> usize {
    if keys.is_empty() {
        return 0;
    }
    let mut map = lock_workers();
    let before = map.len();
    map.retain(|key, _| !keys.iter().any(|snapshot| key.1 == *snapshot));
    before - map.len()
}

/// Drops every warm worker sender so all worker threads exit (server shutdown).
pub(super) fn shutdown_all() {
    let drained = {
        let mut map = lock_workers();
        drain_workers(&mut map)
    };
    drop(drained);
}

#[cfg(test)]
pub(super) fn has_worker(key: &WorkerKey) -> bool {
    lock_workers().contains_key(key)
}

#[cfg(test)]
pub(super) fn poison_for_test(key: WorkerKey) {
    let (dead_tx, dead_rx) = mpsc::channel::<ReplRequest>();
    drop(dead_rx);
    lock_workers().insert(
        key,
        WorkerHandle {
            generation: 0,
            sender: dead_tx,
            last_used: Instant::now(),
            busy: 0,
            project_scope_id: String::new(),
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::RecvTimeoutError;

    fn handle(project_scope_id: &str, last_used: Instant, busy: usize) -> WorkerHandle {
        let (sender, _receiver) = mpsc::channel::<ReplRequest>();
        WorkerHandle {
            generation: 1,
            sender,
            last_used,
            busy,
            project_scope_id: project_scope_id.to_owned(),
        }
    }

    fn key(engine: &str, session: &str) -> WorkerKey {
        (engine.to_owned(), session.to_owned())
    }

    #[test]
    fn idle_ttl_evicts_only_expired_idle_workers_and_disconnects_them() {
        let base = Instant::now();
        let ttl = Duration::from_secs(60);
        let now = base + ttl + Duration::from_secs(1);
        let (expired_sender, expired_receiver) = mpsc::channel::<ReplRequest>();
        let mut map = WorkerMap::new();
        map.insert(
            key("builtin", "expired"),
            WorkerHandle {
                generation: 1,
                sender: expired_sender,
                last_used: base,
                busy: 0,
                project_scope_id: "p".to_owned(),
            },
        );
        map.insert(key("builtin", "busy"), handle("p", base, 1));
        map.insert(key("builtin", "fresh"), handle("p", now, 0));

        sweep_idle(&mut map, now, ttl);

        assert!(!map.contains_key(&key("builtin", "expired")));
        assert!(map.contains_key(&key("builtin", "busy")));
        assert!(map.contains_key(&key("builtin", "fresh")));
        assert!(matches!(
            expired_receiver.recv_timeout(Duration::from_millis(10)),
            Err(RecvTimeoutError::Disconnected)
        ));
    }

    #[test]
    fn worker_map_stays_bounded_and_evicts_the_eldest_idle_entry() {
        const BOUND: usize = 4;
        let base = Instant::now();
        let mut map = WorkerMap::new();
        for index in 0..(BOUND + 4) {
            make_room(&mut map, BOUND);
            let last_used = base + Duration::from_secs(index as u64);
            map.insert(
                key("builtin", &format!("s{index}")),
                handle("p", last_used, 0),
            );
        }
        assert_eq!(map.len(), BOUND);
        for index in 0..4 {
            assert!(!map.contains_key(&key("builtin", &format!("s{index}"))));
        }
        for index in 4..(BOUND + 4) {
            assert!(map.contains_key(&key("builtin", &format!("s{index}"))));
        }
    }

    #[test]
    fn make_room_prefers_idle_workers_over_busy_ones() {
        let base = Instant::now();
        let mut map = WorkerMap::new();
        map.insert(key("builtin", "busy-oldest"), handle("p", base, 1));
        let idle_newer = base + Duration::from_secs(5);
        map.insert(key("builtin", "idle-newer"), handle("p", idle_newer, 0));
        make_room(&mut map, 2);
        assert!(!map.contains_key(&key("builtin", "idle-newer")));
        assert!(map.contains_key(&key("builtin", "busy-oldest")));
    }

    #[test]
    fn session_and_project_eviction_remove_only_matching_workers() {
        let base = Instant::now();
        let mut map = WorkerMap::new();
        map.insert(key("builtin", "as_keep"), handle("project-one", base, 0));
        map.insert(key("mcp", "as_keep"), handle("project-two", base, 0));
        map.insert(key("builtin", "as_drop"), handle("project-one", base, 0));

        retain_session(&mut map, "as_drop");
        assert!(!map.contains_key(&key("builtin", "as_drop")));
        assert_eq!(map.len(), 2);

        retain_project(&mut map, "project-one");
        assert!(!map.contains_key(&key("builtin", "as_keep")));
        assert!(map.contains_key(&key("mcp", "as_keep")));
    }

    #[test]
    fn shutdown_drain_removes_every_worker_and_disconnects_senders() {
        let base = Instant::now();
        let (first_sender, first_receiver) = mpsc::channel::<ReplRequest>();
        let (second_sender, second_receiver) = mpsc::channel::<ReplRequest>();
        let mut map = WorkerMap::new();
        map.insert(
            key("builtin", "as_one"),
            WorkerHandle {
                generation: 1,
                sender: first_sender,
                last_used: base,
                busy: 0,
                project_scope_id: "p".to_owned(),
            },
        );
        map.insert(
            key("builtin", "as_two"),
            WorkerHandle {
                generation: 2,
                sender: second_sender,
                last_used: base,
                busy: 0,
                project_scope_id: "p".to_owned(),
            },
        );

        let drained = drain_workers(&mut map);
        assert!(map.is_empty());
        drop(drained);
        assert!(matches!(
            first_receiver.recv_timeout(Duration::from_millis(10)),
            Err(RecvTimeoutError::Disconnected)
        ));
        assert!(matches!(
            second_receiver.recv_timeout(Duration::from_millis(10)),
            Err(RecvTimeoutError::Disconnected)
        ));
    }
}

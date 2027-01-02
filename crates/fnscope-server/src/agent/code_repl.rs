//! Session-scoped QuickJS REPL: one warm interpreter per session plus snapshots.

use std::sync::atomic::AtomicU8;
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use fnscope_agent::CancelToken;
use fnscope_store::Store;
use rquickjs::{Context, Ctx, Runtime};

use crate::agent::code_mode::{
    eval_failure, install_bridge, interrupted, lock_clock, lock_host, pump_jobs, read_result,
    wrapper_script, CodeRunHost, QuickJsRun, RunClock, CODE_MEMORY_LIMIT_BYTES,
    CODE_STACK_LIMIT_BYTES, INTERRUPT_CANCEL, INTERRUPT_NONE, INTERRUPT_TIMEOUT, SDK_SOURCE,
};
use crate::agent::trace::Tracer;
use snapshot::{restore_snapshot, snapshot_key, BASELINE_SCRIPT, SNAPSHOT_SCRIPT};

mod pool;
mod scanner;
mod snapshot;
use scanner::rewrite_declarations;

type WorkerKey = (String, String);

struct ReplRequest {
    host: Arc<Mutex<CodeRunHost>>,
    code: String,
    clock: Arc<Mutex<RunClock>>,
    interrupt: Arc<AtomicU8>,
    cancel: CancelToken,
    limit: Duration,
    store: Arc<Store>,
    project_scope_id: String,
    engine_id: String,
    session_id: String,
    reply: mpsc::SyncSender<QuickJsRun>,
}

/// Worker namespace for a Code Mode host: builtin loop vs MCP/OpenCode bridge.
pub(crate) fn engine_id(headless: bool) -> &'static str {
    if headless {
        "mcp"
    } else {
        "builtin"
    }
}

fn worker_key(engine_id: &str, session_id: &str) -> WorkerKey {
    (engine_id.to_owned(), session_id.to_owned())
}

/// Runs one `code.run` script in the session's warm QuickJS interpreter.
pub(crate) fn run_session(
    session_id: &str,
    store: Arc<Store>,
    project_scope_id: &str,
    engine_id: &str,
    host: Arc<Mutex<CodeRunHost>>,
    code: &str,
    clock: Arc<Mutex<RunClock>>,
    interrupt: Arc<AtomicU8>,
    cancel: CancelToken,
    limit: Duration,
) -> QuickJsRun {
    let key = worker_key(engine_id, session_id);
    let (reply_tx, reply_rx) = mpsc::sync_channel(1);
    let mut pending = Some(ReplRequest {
        host,
        code: code.to_owned(),
        clock,
        interrupt,
        cancel,
        limit,
        store,
        project_scope_id: project_scope_id.to_owned(),
        engine_id: engine_id.to_owned(),
        session_id: session_id.to_owned(),
        reply: reply_tx,
    });
    let mut used_generation = None;
    for _ in 0..2 {
        let handle = pool::acquire_worker(&key, project_scope_id);
        match handle.sender.send(pending.take().expect("pending request")) {
            Ok(()) => {
                used_generation = Some(handle.generation);
                break;
            }
            Err(error) => {
                pool::evict_worker(&key, handle.generation);
                pending = Some(error.0);
            }
        }
    }
    let Some(generation) = used_generation else {
        return QuickJsRun::failure("the Code Mode REPL worker stopped".to_owned());
    };
    match reply_rx.recv() {
        Ok(result) => {
            pool::release_worker(&key, generation);
            result
        }
        Err(_) => {
            pool::evict_worker(&key, generation);
            QuickJsRun::failure("the Code Mode REPL worker stopped".to_owned())
        }
    }
}

/// Evicts every warm REPL worker bound to one assistant session.
pub(crate) fn evict_session(session_id: &str) {
    pool::evict_session(session_id);
}

/// Evicts every warm REPL worker bound to one project scope.
pub(crate) fn evict_project(project_scope_id: &str) {
    pool::evict_project(project_scope_id);
}

/// Drops every warm REPL worker so their threads and QuickJS runtimes exit.
pub(crate) fn shutdown_all() {
    pool::shutdown_all();
}

/// Evicts warm REPL workers for the given assistant session ids.
pub(crate) fn evict_sessions(session_ids: &[String]) -> usize {
    pool::evict_sessions(session_ids)
}

/// Evicts warm REPL workers for exact snapshot keys.
pub(crate) fn evict_snapshot_keys(keys: &[String]) -> usize {
    pool::evict_snapshot_keys(keys)
}

fn worker_loop(rx: mpsc::Receiver<ReplRequest>, idle_ttl: Duration) {
    let mut inner: Option<(Runtime, Context)> = None;
    let mut restored = false;
    loop {
        let request = match rx.recv_timeout(idle_ttl) {
            Ok(request) => request,
            Err(mpsc::RecvTimeoutError::Timeout | mpsc::RecvTimeoutError::Disconnected) => break,
        };
        let ReplRequest {
            host,
            code,
            clock,
            interrupt,
            cancel,
            limit,
            store,
            project_scope_id,
            engine_id,
            session_id,
            reply,
        } = request;
        if inner.is_none() {
            let runtime = match Runtime::new() {
                Ok(runtime) => runtime,
                Err(error) => {
                    let _ = reply.send(QuickJsRun::failure(format!(
                        "cannot start the code runtime: {error}"
                    )));
                    continue;
                }
            };
            let _ = runtime.set_memory_limit(CODE_MEMORY_LIMIT_BYTES);
            runtime.set_max_stack_size(CODE_STACK_LIMIT_BYTES);
            match Context::full(&runtime) {
                Ok(context) => {
                    let _ = context.with(|ctx| ctx.eval::<(), _>(BASELINE_SCRIPT));
                    inner = Some((runtime, context));
                }
                Err(error) => {
                    let _ = reply.send(QuickJsRun::failure(format!(
                        "cannot create the code context: {error}"
                    )));
                    continue;
                }
            }
        }
        let Some((owned_runtime, context)) = inner.as_ref() else {
            let _ = reply.send(QuickJsRun::failure(
                "code context was not created".to_owned(),
            ));
            continue;
        };
        {
            let cancel_for_interrupt = cancel.clone();
            let interrupt_for_handler = Arc::clone(&interrupt);
            let clock_for_handler = Arc::clone(&clock);
            owned_runtime.set_interrupt_handler(Some(Box::new(move || {
                if cancel_for_interrupt.is_cancelled() {
                    let _ = interrupt_for_handler.compare_exchange(
                        INTERRUPT_NONE,
                        INTERRUPT_CANCEL,
                        std::sync::atomic::Ordering::SeqCst,
                        std::sync::atomic::Ordering::SeqCst,
                    );
                    return true;
                }
                if lock_clock(&clock_for_handler).expired() {
                    let _ = interrupt_for_handler.compare_exchange(
                        INTERRUPT_NONE,
                        INTERRUPT_TIMEOUT,
                        std::sync::atomic::Ordering::SeqCst,
                        std::sync::atomic::Ordering::SeqCst,
                    );
                    return true;
                }
                false
            })));
        }
        let runtime_ptr = context.get_runtime_ptr();
        if !restored {
            restored = true;
            let key = snapshot_key(&engine_id, &session_id);
            if let Ok(Some(snapshot)) = store.get_repl_snapshot(&key) {
                if snapshot.engine_id == engine_id {
                    context.with(|ctx| {
                        restore_snapshot(
                            &ctx,
                            &store,
                            &session_id,
                            &project_scope_id,
                            &engine_id,
                            &snapshot.snapshot_json,
                        )
                    });
                }
            }
        }
        let script = repl_wrapper_script(&rewrite_declarations(&code));
        let result = context.with(|ctx: Ctx<'_>| {
            run_existing_context(&ctx, runtime_ptr, host, &script, &interrupt, limit)
        });
        owned_runtime.set_interrupt_handler(None);
        if let Ok(snapshot) = context.with(|ctx: Ctx<'_>| ctx.eval::<String, _>(SNAPSHOT_SCRIPT)) {
            persist_snapshot(
                &store,
                &engine_id,
                &session_id,
                &project_scope_id,
                &snapshot,
            );
        }
        let _ = reply.send(result);
    }
}

/// Persists one session snapshot unless it exceeds the store's size cap.
fn persist_snapshot(
    store: &Arc<Store>,
    engine_id: &str,
    session_id: &str,
    project_scope_id: &str,
    snapshot: &str,
) {
    if snapshot.len() > fnscope_store::MAX_REPL_SNAPSHOT_BYTES {
        Tracer::new(Arc::clone(store), session_id, project_scope_id, None).record(
            "code.repl_snapshot",
            format!(
                "REPL snapshot skipped: {} bytes exceeds the {} byte limit",
                snapshot.len(),
                fnscope_store::MAX_REPL_SNAPSHOT_BYTES
            ),
            None,
        );
        return;
    }
    let key = snapshot_key(engine_id, session_id);
    if let Err(error) = store.put_repl_snapshot(&key, project_scope_id, engine_id, snapshot) {
        Tracer::new(Arc::clone(store), session_id, project_scope_id, None).record(
            "code.repl_snapshot",
            format!("could not persist REPL snapshot: {error}"),
            None,
        );
    }
}

/// Runs one REPL cell in an already-created persistent QuickJS context.
fn run_existing_context(
    ctx: &Ctx<'_>,
    runtime_ptr: *mut rquickjs_sys::JSRuntime,
    host: Arc<Mutex<CodeRunHost>>,
    script: &str,
    interrupt: &Arc<AtomicU8>,
    limit: Duration,
) -> QuickJsRun {
    if let Err(error) = install_bridge(ctx, Arc::clone(&host)) {
        return QuickJsRun::failure(format!("cannot install the fnscope bridge: {error}"));
    }
    if let Err(error) = ctx.eval::<(), _>(SDK_SOURCE) {
        return eval_failure(ctx, &error, interrupt, limit);
    }
    if let Err(error) = ctx.eval::<(), _>(script) {
        return eval_failure(ctx, &error, interrupt, limit);
    }
    if let Err(message) = pump_jobs(ctx, runtime_ptr, &host, interrupt) {
        return QuickJsRun::failure(message);
    }
    if let Some(reason) = interrupted(interrupt, limit) {
        return QuickJsRun::failure(reason);
    }
    let stopped = {
        let host = lock_host(&host);
        host.stop.clone()
    };
    if let Some(reason) = stopped {
        return QuickJsRun::failure(reason);
    }
    read_result(ctx)
}

/// Wraps one cell so its helper declarations never collide with wrapper globals.
pub(crate) fn repl_wrapper_script(code: &str) -> String {
    format!("{{\n{}\n}}", wrapper_script(code))
}

/// Replaces a live worker entry with a dead channel for a restart test.
#[cfg(test)]
pub(crate) fn poison_worker_for_test(engine_id: &str, session_id: &str) {
    pool::poison_for_test(worker_key(engine_id, session_id));
}

/// Seeds one idle worker entry under a unique session for lifecycle tests.
#[cfg(test)]
pub(crate) fn seed_idle_worker_for_test(engine_id: &str, session_id: &str, project_scope_id: &str) {
    let key = worker_key(engine_id, session_id);
    let handle = pool::acquire_worker(&key, project_scope_id);
    pool::release_worker(&key, handle.generation);
}

/// Reports whether the pool still holds a worker entry for one engine/session.
#[cfg(test)]
pub(crate) fn has_worker_for_test(engine_id: &str, session_id: &str) -> bool {
    pool::has_worker(&worker_key(engine_id, session_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repl_wrapper_avoids_top_level_const_collisions() {
        let wrapped = repl_wrapper_script("return 1");
        assert!(wrapped.starts_with("{\n"));
        assert!(wrapped.ends_with("\n}"));
        assert!(wrapped.contains("globalThis.__fnscopeResultText"));
    }

    #[test]
    fn worker_keys_isolate_engines_sharing_a_session() {
        assert_ne!(worker_key("builtin", "as_1"), worker_key("mcp", "as_1"));
        assert_eq!(worker_key("mcp", "as_1"), worker_key("mcp", "as_1"));
        assert_eq!(engine_id(false), "builtin");
        assert_ne!(engine_id(true), engine_id(false));
    }

    #[test]
    fn dead_worker_sender_is_evicted_and_replaced() {
        let key = worker_key("test-engine", "as_dead_worker");
        pool::poison_for_test(key.clone());
        pool::evict_worker(&key, 0);
        assert!(!pool::has_worker(&key));
        let fresh = pool::acquire_worker(&key, "");
        assert_ne!(fresh.generation, 0);
        pool::evict_worker(&key, fresh.generation);
    }

    #[test]
    fn evict_session_removes_all_engines_for_only_that_session() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let session = format!("as_evict_{stamp}");
        let other = format!("as_keep_{stamp}");
        let engine = format!("test-evict-{stamp}");
        seed_idle_worker_for_test(&engine, &session, "project-one");
        seed_idle_worker_for_test(&engine, &other, "project-two");
        assert!(has_worker_for_test(&engine, &session));
        evict_session(&session);
        assert!(!has_worker_for_test(&engine, &session));
        assert!(has_worker_for_test(&engine, &other));
        evict_session(&other);
    }
}

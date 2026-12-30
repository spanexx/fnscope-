//! Session-scoped QuickJS REPL: one warm interpreter per session plus snapshots.

use std::collections::HashMap;
use std::sync::atomic::AtomicU8;
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::Duration;

use fnscope_agent::CancelToken;
use fnscope_store::Store;
use rquickjs::{Context, Ctx, Runtime};

use crate::agent::code_mode::{
    eval_failure, install_bridge, interrupted, lock_clock, lock_host, pump_jobs, read_result,
    wrapper_script, CodeRunHost, QuickJsRun, RunClock, CODE_MEMORY_LIMIT_BYTES,
    CODE_STACK_LIMIT_BYTES, INTERRUPT_CANCEL, INTERRUPT_NONE, INTERRUPT_TIMEOUT, SDK_SOURCE,
};

static WORKERS: OnceLock<Mutex<HashMap<String, mpsc::Sender<ReplRequest>>>> = OnceLock::new();

fn workers() -> &'static Mutex<HashMap<String, mpsc::Sender<ReplRequest>>> {
    WORKERS.get_or_init(|| Mutex::new(HashMap::new()))
}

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
    let sender = worker_sender(session_id);
    let (reply_tx, reply_rx) = mpsc::sync_channel(1);
    let request = ReplRequest {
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
    };
    if sender.send(request).is_err() {
        return QuickJsRun::failure("the Code Mode REPL worker stopped".to_owned());
    }
    match reply_rx.recv() {
        Ok(result) => result,
        Err(_) => QuickJsRun::failure("the Code Mode REPL worker stopped".to_owned()),
    }
}

fn worker_sender(session_id: &str) -> mpsc::Sender<ReplRequest> {
    let mut map = workers()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(sender) = map.get(session_id) {
        return sender.clone();
    }
    let (tx, rx) = mpsc::channel::<ReplRequest>();
    let key = session_id.to_owned();
    let spawned = std::thread::Builder::new()
        .name(format!(
            "fnscope-repl-{}",
            &key.chars().take(8).collect::<String>()
        ))
        .stack_size(8 * 1024 * 1024)
        .spawn(move || worker_loop(rx));
    if spawned.is_err() {
        // Fall back to a dead channel; run_session reports the failure.
        return tx;
    }
    map.insert(key, tx.clone());
    tx
}

fn worker_loop(rx: mpsc::Receiver<ReplRequest>) {
    let mut inner: Option<(Runtime, Context)> = None;
    let mut restored = false;
    while let Ok(request) = rx.recv() {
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
                Ok(context) => inner = Some((runtime, context)),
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
            if let Ok(Some(snapshot)) = store.get_repl_snapshot(&session_id) {
                let restore_script =
                    format!("Object.assign(globalThis, {});", snapshot.snapshot_json);
                let _ = context.with(|ctx| ctx.eval::<(), _>(restore_script.as_str()));
            }
        }
        let script = repl_wrapper_script(&rewrite_declarations(&code));
        let result = context.with(|ctx: Ctx<'_>| {
            run_existing_context(&ctx, runtime_ptr, host, &script, &interrupt, limit)
        });
        if let Ok(snapshot) = context.with(|ctx: Ctx<'_>| ctx.eval::<String, _>(SNAPSHOT_SCRIPT)) {
            let _ = store.put_repl_snapshot(&session_id, &project_scope_id, &engine_id, &snapshot);
        }
        let _ = reply.send(result);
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

const SNAPSHOT_SCRIPT: &str = r#"JSON.stringify((() => {
  const out = {};
  for (const key of Object.keys(globalThis)) {
    if (key === 'globalThis' || key === 'fnscope' || key.startsWith('__fnscope')) continue;
    const value = globalThis[key];
    if (typeof value === 'function' || typeof value === 'symbol') continue;
    try {
      const text = JSON.stringify(value);
      if (text !== undefined) out[key] = JSON.parse(text);
    } catch (error) {}
  }
  return out;
})())"#;

/// Hoists top-level `const`/`let`/`var`/function/class declarations onto globalThis
/// so later cells see the same helper names; declarations inside blocks stay local.
pub(crate) fn rewrite_declarations(code: &str) -> String {
    let mut out = String::with_capacity(code.len() + 64);
    let mut depth = 0i32;
    for line in code.split_inclusive('\n') {
        let trimmed = line.trim_start();
        let indent_len = line.len() - trimmed.len();
        let indent = &line[..indent_len];
        let body = line[indent_len..].trim_end_matches(['\r', '\n']);
        let newline = &line[indent_len + body.len()..];
        let rewritten = if depth == 0 {
            rewrite_top_level(body)
        } else {
            body.to_owned()
        };
        out.push_str(indent);
        out.push_str(&rewritten);
        out.push_str(newline);
        depth = (depth + brace_delta(body)).max(0);
    }
    out
}

fn rewrite_top_level(body: &str) -> String {
    for keyword in ["const ", "let ", "var "] {
        if let Some(rest) = body.strip_prefix(keyword) {
            if let Some((name, tail)) = split_identifier(rest) {
                let after = tail.trim_start();
                if after.starts_with('=') || after.starts_with(':') {
                    return format!(
                        "globalThis.{name} = {}",
                        after.trim_start_matches('=').trim_start()
                    );
                }
            }
        }
    }
    for prefix in ["async function ", "function ", "class "] {
        if let Some(rest) = body.strip_prefix(prefix) {
            if let Some((name, tail)) = split_identifier(rest) {
                return match prefix {
                    "async function " => format!("globalThis.{name} = async function {name}{tail}"),
                    "function " => format!("globalThis.{name} = function {name}{tail}"),
                    _ => format!("globalThis.{name} = class {name}{tail}"),
                };
            }
        }
    }
    body.to_owned()
}

fn split_identifier(rest: &str) -> Option<(&str, &str)> {
    let mut end = 0;
    for (index, ch) in rest.char_indices() {
        if ch.is_alphanumeric() || ch == '_' || ch == '$' {
            end = index + ch.len_utf8();
        } else {
            break;
        }
    }
    if end == 0 {
        return None;
    }
    Some((&rest[..end], &rest[end..]))
}

fn brace_delta(text: &str) -> i32 {
    let mut delta = 0;
    let mut chars = text.chars().peekable();
    let mut quote: Option<char> = None;
    while let Some(ch) = chars.next() {
        if let Some(active) = quote {
            if ch == '\\' {
                chars.next();
            } else if ch == active {
                quote = None;
            }
            continue;
        }
        if ch == '\'' || ch == '"' || ch == '`' {
            quote = Some(ch);
            continue;
        }
        if ch == '/' && chars.peek() == Some(&'/') {
            break;
        }
        match ch {
            '{' => delta += 1,
            '}' => delta -= 1,
            _ => {}
        }
    }
    delta
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_level_declarations_are_hoisted_but_block_locals_are_not() {
        let source =
            "const token = 41;\nfunction double(x) {\n  const inner = x * 2;\n  return inner;\n}\n";
        let rewritten = rewrite_declarations(source);
        assert!(rewritten.starts_with("globalThis.token = 41;"));
        assert!(rewritten.contains("globalThis.double = function double(x) {"));
        assert!(rewritten.contains("  const inner = x * 2;"));
    }

    #[test]
    fn repl_wrapper_avoids_top_level_const_collisions() {
        let wrapped = repl_wrapper_script("return 1");
        assert!(wrapped.starts_with("{\n"));
        assert!(wrapped.ends_with("\n}"));
        assert!(wrapped.contains("globalThis.__fnscopeResultText"));
    }
}

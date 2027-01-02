//! Snapshot capture and restore scripts for persistent QuickJS cells.

use std::sync::Arc;

use fnscope_store::{Store, MAX_REPL_SNAPSHOT_BYTES};
use rquickjs::Ctx;
use serde_json::{json, Value};

use crate::agent::trace::Tracer;

/// Records the engine's own globals so snapshots only carry user-created names.
pub(super) const BASELINE_SCRIPT: &str =
    "globalThis.__fnscopeBaseline = Object.getOwnPropertyNames(globalThis);";

/// Serializes only enumerable, configurable, JSON-safe user globals.
pub(super) const SNAPSHOT_SCRIPT: &str = r#"JSON.stringify((() => {
  const out = {};
  const baseline = Array.isArray(globalThis.__fnscopeBaseline) ? globalThis.__fnscopeBaseline : [];
  for (const key of Object.getOwnPropertyNames(globalThis)) {
    if (key === 'globalThis' || key === 'fnscope' || key === 'console' || key.startsWith('__fnscope')) continue;
    if (baseline.indexOf(key) >= 0) continue;
    const desc = Object.getOwnPropertyDescriptor(globalThis, key);
    if (!desc || !desc.enumerable || !desc.configurable || desc.get || desc.set) continue;
    const value = desc.value;
    if (typeof value === 'function' || typeof value === 'symbol' || typeof value === 'undefined' || typeof value === 'bigint') continue;
    if (typeof value === 'number' && !Number.isFinite(value)) continue;
    try {
      const text = JSON.stringify(value, function (_key, item) {
        if (typeof item === 'number' && !Number.isFinite(item)) throw new Error('non-finite');
        if (typeof item === 'function' || typeof item === 'symbol' || typeof item === 'bigint') throw new Error('not JSON-safe');
        return item;
      });
      if (text === undefined) continue;
      out[key] = JSON.parse(text);
    } catch (error) {}
  }
  return out;
})())"#;

/// Snapshot storage key: non-builtin engines get their own row namespace.
pub(super) fn snapshot_key(engine_id: &str, session_id: &str) -> String {
    if engine_id == "builtin" {
        session_id.to_owned()
    } else {
        format!("{engine_id}:{session_id}")
    }
}

/// Builds the restore script that applies each saved global in its own try/catch.
fn restore_script(snapshot_json: &str) -> String {
    format!(
        r#"(() => {{
  const snapshot = ({snapshot_json});
  const failures = [];
  if (!snapshot || typeof snapshot !== 'object') return JSON.stringify(failures);
  for (const key of Object.keys(snapshot)) {{
    try {{
      const current = Object.getOwnPropertyDescriptor(globalThis, key);
      if (current && !current.configurable) {{
        if ('value' in current && current.writable) {{
          globalThis[key] = snapshot[key];
        }} else {{
          failures.push({{ key: key, error: 'global is not configurable' }});
        }}
        continue;
      }}
      Object.defineProperty(globalThis, key, {{
        value: snapshot[key],
        writable: true,
        enumerable: true,
        configurable: true,
      }});
    }} catch (error) {{
      failures.push({{ key: key, error: String(error) }});
    }}
  }}
  return JSON.stringify(failures);
}})()"#
    )
}

/// Restores one snapshot, tracing every entry the fresh context refused.
pub(super) fn restore_snapshot(
    ctx: &Ctx<'_>,
    store: &Arc<Store>,
    session_id: &str,
    scope_id: &str,
    engine_id: &str,
    snapshot_json: &str,
) {
    if snapshot_json.len() > MAX_REPL_SNAPSHOT_BYTES {
        trace(
            store,
            session_id,
            scope_id,
            format!(
                "snapshot was {} bytes and skipped (limit {MAX_REPL_SNAPSHOT_BYTES})",
                snapshot_json.len()
            ),
            json!({ "engine": engine_id }),
        );
        return;
    }
    if serde_json::from_str::<Value>(snapshot_json).is_err() {
        trace(
            store,
            session_id,
            scope_id,
            "snapshot JSON was invalid and skipped",
            json!({ "engine": engine_id }),
        );
        return;
    }
    let script = restore_script(snapshot_json);
    match ctx.eval::<String, _>(script.as_str()) {
        Ok(raw) => {
            let failures = serde_json::from_str::<Vec<Value>>(&raw).unwrap_or_default();
            if !failures.is_empty() {
                trace(
                    store,
                    session_id,
                    scope_id,
                    format!("{} snapshot entries were not restored", failures.len()),
                    json!({ "engine": engine_id, "failures": failures }),
                );
            }
        }
        Err(error) => trace(
            store,
            session_id,
            scope_id,
            format!("snapshot restore failed: {error}"),
            json!({ "engine": engine_id }),
        ),
    }
}

fn trace(
    store: &Arc<Store>,
    session_id: &str,
    scope_id: &str,
    message: impl Into<String>,
    data: Value,
) {
    Tracer::new(Arc::clone(store), session_id, scope_id, None).record(
        "code.repl_restore",
        message,
        Some(data),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use rquickjs::{Context, Runtime};

    #[test]
    fn snapshot_skips_non_finite_builtins_and_restores_user_helpers() {
        let runtime = Runtime::new().expect("runtime");
        let context = Context::full(&runtime).expect("context");
        let snapshot = context.with(|ctx| -> String {
            ctx.eval::<(), _>(BASELINE_SCRIPT).expect("baseline");
            ctx.eval::<(), _>(
                "globalThis.helper = 41; globalThis.nanValue = 0 / 0; globalThis.infValue = 1 / 0;",
            )
            .expect("user code");
            ctx.eval::<String, _>(SNAPSHOT_SCRIPT).expect("snapshot")
        });
        let parsed: Value = serde_json::from_str(&snapshot).expect("snapshot json");
        assert_eq!(parsed["helper"], 41);
        assert!(parsed.get("nanValue").is_none(), "{parsed}");
        assert!(parsed.get("infValue").is_none(), "{parsed}");
        assert!(parsed.get("Infinity").is_none(), "{parsed}");
        assert!(parsed.get("NaN").is_none(), "{parsed}");

        let runtime = Runtime::new().expect("runtime");
        let context = Context::full(&runtime).expect("context");
        let failures = context.with(|ctx| -> String {
            ctx.eval::<(), _>(BASELINE_SCRIPT).expect("baseline");
            ctx.eval::<String, _>(restore_script(&snapshot).as_str())
                .expect("restore")
        });
        assert_eq!(failures, "[]");
        let helper = context.with(|ctx| ctx.eval::<i64, _>("globalThis.helper").expect("helper"));
        assert_eq!(helper, 41);
    }

    #[test]
    fn restore_skips_non_writable_globals_but_keeps_other_entries() {
        let runtime = Runtime::new().expect("runtime");
        let context = Context::full(&runtime).expect("context");
        let failures = context.with(|ctx| -> Value {
            ctx.eval::<(), _>(BASELINE_SCRIPT).expect("baseline");
            let raw = ctx
                .eval::<String, _>(restore_script(r#"{"Infinity":null,"helper":7}"#).as_str())
                .expect("restore");
            let helper = ctx.eval::<i64, _>("globalThis.helper").expect("helper");
            assert_eq!(helper, 7);
            serde_json::from_str(&raw).expect("failures json")
        });
        let failures = failures.as_array().expect("failures array");
        assert_eq!(failures.len(), 1, "{failures:?}");
        assert_eq!(failures[0]["key"], "Infinity");
    }

    #[test]
    fn non_builtin_engine_snapshot_keys_do_not_collide() {
        assert_eq!(snapshot_key("builtin", "as_1"), "as_1");
        assert_eq!(snapshot_key("mcp", "as_1"), "mcp:as_1");
        assert_ne!(
            snapshot_key("mcp", "as_1"),
            snapshot_key("opencode", "as_1")
        );
    }
}

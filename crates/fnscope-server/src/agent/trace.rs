//! Append-only diagnostic traces for agent runs.
//!
//! Traces carry runtime, sidecar, poll-loop and MCP-bridge details that are too
//! noisy for the user-facing event log but are exactly what is needed to explain
//! a strange assistant session after the fact. Every entry is persisted beside
//! the scope's events and mirrored to a plain log file for live tailing.

use fnscope_store::Store;
use serde::Serialize;
use serde_json::Value;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

/// Size cap for one plain-text `fnscope-trace.log` before it rotates to `.1`.
pub const TRACE_LOG_CAP_BYTES: u64 = 1_048_576;

/// One trace entry as the browser and the session export read it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TraceView {
    /// Owning execution scope, e.g. `s2`.
    pub scope_id: String,
    /// Monotonic per scope.
    pub seq: i64,
    /// Creation instant.
    pub at: String,
    /// Trace stage, e.g. `turn.start` or `mcp.call`.
    pub stage: String,
    /// Human-readable one-line detail.
    pub message: String,
    /// Structured detail when the stage carries structured data.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

/// Body of the per-scope trace route.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScopeTraceResponse {
    /// Scope whose trace was requested.
    pub scope_id: String,
    /// Trace entries in seq order.
    pub entries: Vec<TraceView>,
}

/// Loads persisted trace entries after `after_seq` (0 means all), oldest first.
pub fn load_scope_trace(
    store: &Store,
    session_id: &str,
    scope_id: &str,
    after_seq: i64,
) -> anyhow::Result<ScopeTraceResponse> {
    let entries = store
        .list_agent_traces(session_id, scope_id, after_seq)?
        .into_iter()
        .map(|row| TraceView {
            scope_id: row.scope_id,
            seq: row.seq,
            at: row.created_at,
            stage: row.stage,
            message: row.message,
            data: row
                .data_json
                .as_deref()
                .and_then(|raw| serde_json::from_str::<Value>(raw).ok()),
        })
        .collect();
    Ok(ScopeTraceResponse {
        scope_id: scope_id.to_owned(),
        entries,
    })
}

/// Records trace entries to SQLite and appends readable lines to a log file.
///
/// Tracing must never fail a turn, so persistence errors are swallowed after the
/// file mirror has had its chance to record the line.
pub struct Tracer {
    store: Arc<Store>,
    session_id: String,
    scope_id: String,
    log_path: Option<PathBuf>,
}

impl Tracer {
    /// Creates a tracer for one execution scope inside an assistant session.
    pub fn new(
        store: Arc<Store>,
        session_id: impl Into<String>,
        scope_id: impl Into<String>,
        log_path: Option<PathBuf>,
    ) -> Self {
        Self {
            store,
            session_id: session_id.into(),
            scope_id: scope_id.into(),
            log_path,
        }
    }

    /// Execution scope this tracer writes to.
    pub fn scope_id(&self) -> &str {
        &self.scope_id
    }

    /// Records one trace entry; `data: None` keeps only the message line.
    pub fn record(&self, stage: &str, message: impl Into<String>, data: Option<Value>) {
        let message = message.into();
        let data_json = data
            .filter(|value| !value.is_null())
            .map(|value| value.to_string());
        let stored = self.store.append_agent_trace(
            &self.session_id,
            &self.scope_id,
            stage,
            &message,
            data_json.as_deref(),
        );
        let at = match &stored {
            Ok(row) => row.created_at.clone(),
            Err(_) => unix_millis_text(),
        };
        if let Some(path) = &self.log_path {
            let line = match &data_json {
                Some(data) => format!("{at} [{}] {stage}: {message} {data}\n", self.scope_id),
                None => format!("{at} [{}] {stage}: {message}\n", self.scope_id),
            };
            append_trace_line(path, &line);
        }
    }
}

/// Backup path keeping the previous rotated trace log.
fn rotated_log_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".1");
    PathBuf::from(name)
}

/// Appends one line to the plain trace mirror, rotating once it would pass the cap.
fn append_trace_line(path: &Path, line: &str) {
    append_trace_line_capped(path, line, TRACE_LOG_CAP_BYTES);
}

/// Testable bounded append; rotates the current log to `.1` before overflow.
fn append_trace_line_capped(path: &Path, line: &str, cap: u64) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let existing = std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
    if existing > 0 && existing.saturating_add(line.len() as u64) > cap {
        let backup = rotated_log_path(path);
        let _ = std::fs::remove_file(&backup);
        let _ = std::fs::rename(path, &backup);
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = file.write_all(line.as_bytes());
    }
}

/// Wall-clock milliseconds since the epoch as a fallback timestamp.
fn unix_millis_text() -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    format!("{millis}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use fnscope_store::Store;
    use serde_json::json;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_store(label: &str) -> (PathBuf, Store) {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "fnscope-trace-{label}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).expect("temp dir");
        let store = Store::open(root.join("fnscope.db")).expect("store");
        (root, store)
    }

    #[test]
    fn tracer_persists_loads_and_mirrors_to_the_log_file() {
        let (root, store) = temp_store("mirror");
        let store = Arc::new(store);
        let session = store
            .get_or_create_assistant_session(&root.to_string_lossy())
            .expect("session");
        store
            .open_agent_scope("s1", &session.id, 1, None, "build", "Execution Scope")
            .expect("scope");
        let log_path = root.join("nested").join("fnscope-trace.log");
        let tracer = Tracer::new(
            Arc::clone(&store),
            session.id.clone(),
            "s1",
            Some(log_path.clone()),
        );
        tracer.record(
            "turn.start",
            "runtime=opencode",
            Some(json!({ "mode": "build" })),
        );
        tracer.record("turn.finish", "reason=final", None);

        let loaded = load_scope_trace(&store, &session.id, "s1", 0).expect("load trace");
        assert_eq!(loaded.scope_id, "s1");
        assert_eq!(loaded.entries.len(), 2);
        assert_eq!(loaded.entries[0].stage, "turn.start");
        assert_eq!(loaded.entries[0].data, Some(json!({ "mode": "build" })));
        assert_eq!(loaded.entries[1].message, "reason=final");
        assert!(loaded.entries[1].data.is_none());

        let text = std::fs::read_to_string(&log_path).expect("log file");
        assert!(text.contains("[s1] turn.start: runtime=opencode"));
        assert!(text.contains("[s1] turn.finish: reason=final"));
    }

    #[test]
    fn trace_log_rotates_to_backup_before_exceeding_the_cap() {
        let root = std::env::temp_dir().join(format!(
            "fnscope-trace-rotate-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let log = root.join("fnscope-trace.log");
        let first = format!("first {}\n", "a".repeat(80));
        let second = format!("second {}\n", "b".repeat(80));
        append_trace_line_capped(&log, &first, 120);
        append_trace_line_capped(&log, &second, 120);
        let rotated = rotated_log_path(&log);
        assert!(rotated.is_file(), "previous log rotated to .1");
        assert_eq!(std::fs::read_to_string(&rotated).expect("rotated"), first);
        assert_eq!(std::fs::read_to_string(&log).expect("current"), second);
        assert!(std::fs::metadata(&log).expect("meta").len() <= 120);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn tracer_survives_a_missing_scope_without_panicking() {
        let (root, store) = temp_store("missing-scope");
        let store = Arc::new(store);
        let log_path = root.join("fnscope-trace.log");
        let tracer = Tracer::new(
            Arc::clone(&store),
            "as_missing",
            "s404",
            Some(log_path.clone()),
        );
        tracer.record("turn.start", "orphan", None);
        assert!(load_scope_trace(&store, "as_missing", "s404", 0)
            .expect("load")
            .entries
            .is_empty());
        let text = std::fs::read_to_string(&log_path).expect("log file");
        assert!(text.contains("turn.start: orphan"));
    }
}

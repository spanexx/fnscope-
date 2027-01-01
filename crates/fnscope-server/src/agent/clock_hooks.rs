//! Thin producers for the append-only work receipt ledger.
//!
//! Receipt writes are best-effort here: a ledger failure must never fail the
//! user's turn or file edit, while the clock snapshot remains read-only.

use std::path::Path;

use fnscope_store::{
    Store, RECEIPT_LAST_EDIT, RECEIPT_LAST_TEST_PASS, RECEIPT_LAST_USER_INPUT,
    RECEIPT_LAST_WATCHER_NUDGE, RECEIPT_LAST_WORKER_RUN,
};
use serde_json::json;

/// Canonical project key used by receipts and counters, with a path-text fallback.
pub(crate) fn project_key(root: &Path) -> String {
    fnscope_store::canonical_root(root).unwrap_or_else(|_| {
        root.to_string_lossy()
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_owned()
    })
}

/// Records a human prompt on the Project Conductor main session.
pub(crate) fn record_user_input(
    store: &Store,
    scope_key: &str,
    question: &str,
    session_id: &str,
    user_seq: i64,
) {
    let _ = store.append_work_receipt(
        scope_key,
        RECEIPT_LAST_USER_INPUT,
        Some("human"),
        question,
        &json!({ "sessionId": session_id, "userSeq": user_seq }),
    );
}

/// Records a successful workspace file write or patch.
pub(crate) fn record_edit(store: &Store, root: &Path, path: &str, functions: usize, action: &str) {
    let _ = store.append_work_receipt(
        &project_key(root),
        RECEIPT_LAST_EDIT,
        Some("agent"),
        &format!("{action} {path}"),
        &json!({ "path": path, "functions": functions }),
    );
}

/// Records a watcher nudge/continue verdict for its canonical project.
pub(crate) fn record_watcher_nudge(
    store: &Store,
    project_root: Option<&str>,
    fallback_scope_id: &str,
    watcher_id: &str,
    verdict: &str,
    rationale: &str,
    has_next_prompt: bool,
) {
    if !matches!(verdict, "nudge" | "continue") {
        return;
    }
    let key = project_root.unwrap_or(fallback_scope_id);
    let actor = format!("watcher:{watcher_id}");
    let _ = store.append_work_receipt(
        key,
        RECEIPT_LAST_WATCHER_NUDGE,
        Some(&actor),
        rationale,
        &json!({
            "watcherId": watcher_id,
            "verdict": verdict,
            "hasNextPrompt": has_next_prompt,
        }),
    );
}

/// Records one completed durable worker turn.
pub(crate) fn record_worker_run(
    store: &Store,
    project_scope_id: &str,
    child_session_id: &str,
    label: &str,
    status: &str,
    turn_id: Option<&str>,
) {
    let _ = store.append_work_receipt(
        project_scope_id,
        RECEIPT_LAST_WORKER_RUN,
        Some("worker"),
        &format!("{label}: {status}"),
        &json!({ "sessionId": child_session_id, "status": status, "turnId": turn_id }),
    );
}

/// Conservative test-command classifier for the `last_test_pass` receipt.
pub(crate) fn looks_like_test_command(command: &str) -> bool {
    let lower = command.to_ascii_lowercase();
    [
        "cargo test",
        "cargo nextest run",
        "npm test",
        "npm run test",
        "pnpm test",
        "yarn test",
        "bun test",
        "pytest",
        "go test",
        "node --test",
        "vitest",
        "jest",
        "dotnet test",
        "mvn test",
        "gradle test",
        "ctest",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

/// Records a passing test-like shell command.
pub(crate) fn record_test_pass(store: &Store, root: &Path, command: &str, shell_id: &str) {
    if !looks_like_test_command(command) {
        return;
    }
    let _ = store.append_work_receipt(
        &project_key(root),
        RECEIPT_LAST_TEST_PASS,
        Some("agent"),
        &format!("passed `{command}`"),
        &json!({ "shellId": shell_id, "exitCode": 0 }),
    );
}

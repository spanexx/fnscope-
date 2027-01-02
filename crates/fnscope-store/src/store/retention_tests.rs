use super::*;
use crate::{canonical_root, Store};
use chrono::{Duration as ChronoDuration, Utc};
use serde_json::json;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_store(label: &str) -> (std::path::PathBuf, Store) {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "fnscope-retention-{label}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let store = Store::open(dir.join("fnscope.db")).expect("store");
    (dir, store)
}

fn old_stamp() -> String {
    "2020-01-01T00:00:00+00:00".to_owned()
}

fn now_stamp() -> String {
    Utc::now().to_rfc3339()
}

fn mid_stamp() -> String {
    (Utc::now() - ChronoDuration::days(2)).to_rfc3339()
}

#[test]
fn retention_bounds_derived_ledgers_and_keeps_conversation_history() {
    let (dir, store) = temp_store("ledgers");
    let root = dir.join("project");
    std::fs::create_dir_all(&root).expect("project");
    let key = canonical_root(&root).expect("canonical root");
    let session = store
        .get_or_create_assistant_session(&key)
        .expect("session");
    let trace_session = store
        .get_or_create_assistant_session("/trace/project")
        .expect("trace session");
    let message = store
        .append_assistant_message(&session.id, "user", "keep me", "complete", None, None)
        .expect("message");
    let old = old_stamp();
    let recent = now_stamp();
    let mid = mid_stamp();
    let connection = store.lock();
    for index in 0..12 {
        let stamp = if index % 2 == 0 { &old } else { &recent };
        connection
            .execute(
                "INSERT INTO work_receipts
                     (id, project_scope_id, kind, actor, summary, payload_json, created_at)
                 VALUES (?1, ?2, 'last_edit', 'agent', 'r', '{}', ?3)",
                rusqlite::params![format!("rcp_{index}"), &key, stamp],
            )
            .expect("receipt");
    }
    for (index, status) in [
        "done",
        "failed",
        "cancelled",
        "superseded",
        "expired",
        "running",
    ]
    .into_iter()
    .enumerate()
    {
        connection
            .execute(
                "INSERT INTO watcher_claims
                     (project_scope_id, claim_id, intent_key, source_watcher_id, status,
                      created_at, updated_at)
                 VALUES (?1, ?2, ?3, 'wat', ?4, ?5, ?5)",
                rusqlite::params![
                    format!("project-{}", index),
                    format!("wcl_{index}"),
                    format!("intent-{index}"),
                    status,
                    if index == 5 { &recent } else { &old },
                ],
            )
            .expect("claim");
    }
    connection
        .execute(
            "INSERT INTO session_waits
                 (id, project_scope_id, assistant_session_id, owner_key, turn_id,
                  wait_kind, predicate_json, status, created_at, updated_at)
             VALUES ('wat_old', ?1, ?2, 'main', 'trn', 'timer', '{}', 'fired', ?3, ?3)",
            rusqlite::params![&key, &session.id, &old],
        )
        .expect("old wait");
    connection
        .execute(
            "INSERT INTO session_waits
                 (id, project_scope_id, assistant_session_id, owner_key, turn_id,
                  wait_kind, predicate_json, status, created_at, updated_at)
             VALUES ('wat_waiting', ?1, ?2, 'main', 'trn', 'timer', '{}', 'waiting', ?3, ?3)",
            rusqlite::params![&key, &session.id, &recent],
        )
        .expect("waiting wait");
    connection
        .execute(
            "INSERT INTO ask_user_questions
                 (id, project_scope_id, assistant_session_id, owner_key, turn_id,
                  question_json, status, created_at, answered_at)
             VALUES ('ask_old', ?1, ?2, 'main', 'trn', '{}', 'answered', ?3, ?3)",
            rusqlite::params![&key, &session.id, &old],
        )
        .expect("old question");
    connection
        .execute(
            "INSERT INTO subagent_messages
                 (id, project_scope_id, parent_session_id, child_session_id, sender,
                  text, status, created_at)
             VALUES ('sbm_old', ?1, ?2, 'fs_child', 'parent', 'old', 'delivered', ?3)",
            rusqlite::params![&key, &session.id, &old],
        )
        .expect("old message");
    connection
        .execute(
            "INSERT INTO subagent_messages
                 (id, project_scope_id, parent_session_id, child_session_id, sender,
                  text, status, created_at)
             VALUES ('sbm_queued', ?1, ?2, 'fs_child', 'parent', 'queued', 'queued', ?3)",
            rusqlite::params![&key, &session.id, &old],
        )
        .expect("queued message");
    connection
        .execute(
            "INSERT INTO agent_sessions
                 (id, project_scope_id, session_kind, owner_key, engine_id,
                  event_scope_id, interaction_mode, status, created_at, updated_at)
             VALUES ('fs_closed', ?1, 'subagent', 'subagent:1', 'builtin', 's1', 'supervised',
                     'closed', ?2, ?2)",
            rusqlite::params![&key, &old],
        )
        .expect("closed session");
    connection
        .execute(
            "INSERT INTO worker_assignments
                 (session_id, project_scope_id, profile_id, status, created_at, updated_at)
             VALUES ('fs_closed', ?1, '', 'closed', ?2, ?2)",
            rusqlite::params![&key, &old],
        )
        .expect("assignment");
    connection
        .execute(
            "INSERT INTO worker_leases
                 (session_id, project_scope_id, lease_key, acquired_at, released_at)
             VALUES ('fs_closed', ?1, 'lease', ?2, ?2)",
            rusqlite::params![&key, &old],
        )
        .expect("lease");
    connection
        .execute(
            "INSERT INTO host_capability_audit
                 (id, capability, app_id, decision, reason, created_at)
             VALUES ('hca_old', 'screen_capture', 'app', 'deny', 'old', ?1)",
            [&old],
        )
        .expect("audit");
    connection
        .execute(
            "INSERT INTO enrich_cache
                 (ast_hash, step_titles_json, step_details_json, defaults_json, tags_json,
                  updated_at)
             VALUES ('stale-hash', '[]', '[]', '{}', '[]', ?1)",
            [&recent],
        )
        .expect("stale cache");
    connection
        .execute(
            "INSERT INTO enrich_cache
                 (ast_hash, step_titles_json, step_details_json, defaults_json, tags_json,
                  updated_at)
             VALUES ('live-hash', '[]', '[]', '{}', '[]', ?1)",
            [&recent],
        )
        .expect("live cache");
    connection
        .execute(
            "INSERT INTO projects
                 (root, display_root, label, note, tool, schema_version, generated_at,
                  function_count, file_count, revision, updated_at)
             VALUES (?1, '.', 'p', '', 'fnscope', '1', ?2, 0, 0, 1, ?2)",
            rusqlite::params![&key, &recent],
        )
        .expect("project");
    let project_id: i64 = connection
        .query_row("SELECT id FROM projects WHERE root = ?1", [&key], |row| {
            row.get(0)
        })
        .expect("project id");
    connection
        .execute(
            "INSERT INTO functions
                 (project_id, id, position, name, module, file_path, line, ast_hash,
                  version, runtime, purity, timeout_ms, description, source_code,
                  returns_type, permissions_json, tags_json)
             VALUES (?1, 'fn', 0, 'fn', 'm', 'f', 1, 'live-hash', '1', 'node', 'pure', 1000,
                     '', '', '{}', '{}', '[]')",
            [project_id],
        )
        .expect("live fn");
    connection
        .execute(
            "INSERT INTO agent_scopes
                 (session_id, id, assistant_seq, mode, status, opened_at)
             VALUES (?1, 's1', 1, 'build', 'sealed', ?2)",
            rusqlite::params![&trace_session.id, &old],
        )
        .expect("scope");
    for index in 0..4 {
        let stamp = match index {
            0 => &old,
            _ => &mid,
        };
        connection
            .execute(
                "INSERT INTO agent_events
                     (id, session_id, scope_id, seq, kind, payload_json, created_at)
                 VALUES (?1, ?2, 's1', ?3, 'Observation', ?4, ?5)",
                rusqlite::params![
                    format!("ae_{index}"),
                    &trace_session.id,
                    index as i64,
                    json!({"blob": "x".repeat(12_000)}).to_string(),
                    stamp,
                ],
            )
            .expect("event");
        connection
            .execute(
                "INSERT INTO agent_traces
                     (session_id, scope_id, seq, stage, message, data_json, created_at)
                 VALUES (?1, 's1', ?2, 'stage', 'msg', ?3, ?4)",
                rusqlite::params![
                    &trace_session.id,
                    index as i64,
                    json!({"blob": "y".repeat(12_000)}).to_string(),
                    stamp,
                ],
            )
            .expect("trace");
    }
    drop(connection);

    let report = store
        .apply_retention_with(&RetentionPolicy::default(), Utc::now())
        .expect("retention");
    assert!(report.receipts_deleted >= 6, "{report:?}");
    assert!(report.watcher_claims_deleted >= 5, "{report:?}");
    assert!(report.waits_deleted >= 1, "{report:?}");
    assert!(report.questions_deleted >= 1, "{report:?}");
    assert!(report.subagent_messages_deleted >= 1, "{report:?}");
    assert!(report.agent_sessions_deleted >= 1, "{report:?}");
    assert!(report.worker_assignments_deleted >= 1, "{report:?}");
    assert!(report.worker_leases_deleted >= 1, "{report:?}");
    assert!(report.host_audit_deleted >= 1, "{report:?}");
    assert!(report.enrich_cache_deleted >= 1, "{report:?}");
    assert!(report.agent_events_deleted >= 1, "{report:?}");
    assert!(report.agent_traces_deleted >= 1, "{report:?}");
    assert!(report.event_payloads_truncated >= 1, "{report:?}");
    assert!(report.trace_payloads_truncated >= 1, "{report:?}");

    {
        let connection = store.lock();
        let count = |sql: &str| -> i64 {
            connection
                .query_row(sql, [], |row| row.get(0))
                .expect("count")
        };
        assert_eq!(
            count("SELECT COUNT(*) FROM session_waits WHERE id = 'wat_old'"),
            0
        );
        assert_eq!(
            count("SELECT COUNT(*) FROM session_waits WHERE id = 'wat_waiting'"),
            1
        );
        assert_eq!(
            count("SELECT COUNT(*) FROM subagent_messages WHERE id = 'sbm_queued'"),
            1
        );
        assert_eq!(
            count("SELECT COUNT(*) FROM watcher_claims WHERE status = 'running'"),
            1
        );
        assert_eq!(
            count("SELECT COUNT(*) FROM enrich_cache WHERE ast_hash = 'stale-hash'"),
            0
        );
        assert_eq!(
            count("SELECT COUNT(*) FROM enrich_cache WHERE ast_hash = 'live-hash'"),
            1
        );
        let event_payload: String = connection
            .query_row(
                "SELECT payload_json FROM agent_events WHERE id = 'ae_1'",
                [],
                |row| row.get(0),
            )
            .expect("kept event");
        assert!(event_payload.len() < 8192, "payload was not truncated");
        assert!(event_payload.contains("truncated"));
    }
    assert_eq!(
        store
            .list_assistant_messages(&session.id, 10)
            .expect("messages")
            .len(),
        1,
        "conversation history must not be pruned"
    );
    assert!(!message.content.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn retention_respects_row_caps_even_for_recent_rows() {
    let (dir, store) = temp_store("caps");
    let key = "/cap/project";
    {
        let connection = store.lock();
        for index in 0..15 {
            connection
                .execute(
                    "INSERT INTO work_receipts
                         (id, project_scope_id, kind, actor, summary, payload_json, created_at)
                     VALUES (?1, ?2, 'last_edit', 'agent', 'r', '{}', ?3)",
                    rusqlite::params![format!("rcp_{index:02}"), key, now_stamp()],
                )
                .expect("receipt");
        }
    }
    let policy = RetentionPolicy {
        receipts_per_scope_limit: 5,
        ..RetentionPolicy::default()
    };
    let report = store
        .apply_retention_with(&policy, Utc::now())
        .expect("retention");
    assert_eq!(report.receipts_deleted, 10);
    assert_eq!(
        store
            .list_work_receipts(Some(key), None, 100)
            .expect("receipts")
            .len(),
        5
    );
    let _ = std::fs::remove_dir_all(dir);
}

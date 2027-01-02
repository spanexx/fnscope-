use super::*;
use crate::{canonical_root, scope_id_for_root, AgentSession};
use serde_json::json;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_store(label: &str) -> (std::path::PathBuf, Store) {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "fnscope-cleanup-{label}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let store = Store::open(dir.join("fnscope.db")).expect("store");
    (dir, store)
}

fn now_stamp() -> String {
    chrono::Utc::now().to_rfc3339()
}

fn test_agent_session(scope: &str, id: &str, parent: &str) -> AgentSession {
    AgentSession {
        id: id.to_owned(),
        project_scope_id: scope.to_owned(),
        session_kind: "subagent".to_owned(),
        parent_session_id: Some(parent.to_owned()),
        parent_action_id: None,
        owner_key: Some("subagent:test".to_owned()),
        engine_id: "builtin".to_owned(),
        external_session_id: None,
        event_scope_id: "s1.1".to_owned(),
        label: "child".to_owned(),
        interaction_mode: "supervised".to_owned(),
        model: None,
        thinking: None,
        status: "running".to_owned(),
        created_at: now_stamp(),
        updated_at: now_stamp(),
    }
}

#[test]
fn forgetting_a_project_removes_every_listed_table_and_scope_aliases() {
    let (dir, store) = temp_store("forget-all");
    let root = dir.join("project");
    std::fs::create_dir_all(&root).expect("project");
    let repo = fnscope_model::ProjectBlueprint {
        name: "forget-all".to_owned(),
        language: "Rust".to_owned(),
        framework: None,
        database: None,
        notes: None,
    };
    store.create_project(&root, &repo).expect("project");
    let key = canonical_root(&root).expect("canonical");
    let scope_id = scope_id_for_root(&key);
    let session = store
        .get_or_create_assistant_session(&key)
        .expect("session");
    store
        .append_assistant_message(&session.id, "user", "hi", "complete", None, None)
        .expect("message");
    store
        .create_session_wait(
            &scope_id,
            &session.id,
            "trn",
            "timer",
            &json!({"seconds": 1}),
            None,
        )
        .expect("wait");
    store
        .append_work_receipt(
            &key,
            crate::RECEIPT_LAST_EDIT,
            Some("agent"),
            "x",
            &json!({}),
        )
        .expect("receipt");
    {
        let connection = store.lock();
        connection
            .execute(
                "INSERT INTO watcher_claims
                     (project_scope_id, claim_id, intent_key, source_watcher_id, status,
                      created_at, updated_at)
                 VALUES (?1, 'wcl_forget', 'intent', 'wat', 'done', ?2, ?2)",
                rusqlite::params![&scope_id, now_stamp()],
            )
            .expect("claim");
        connection
            .execute(
                "INSERT INTO worker_assignments
                     (session_id, project_scope_id, profile_id, status, created_at, updated_at)
                 VALUES ('fs_forget', ?1, '', 'active', ?2, ?2)",
                rusqlite::params![&scope_id, now_stamp()],
            )
            .expect("assignment");
        connection
            .execute(
                "INSERT INTO worker_leases
                     (session_id, project_scope_id, lease_key, acquired_at)
                 VALUES ('fs_forget', ?1, 'lease', ?2)",
                rusqlite::params![&scope_id, now_stamp()],
            )
            .expect("lease");
        connection
            .execute(
                "INSERT INTO skill_promotions
                     (id, project_root, source_skill_id, name, instructions, created_at)
                 VALUES ('promo_forget', ?1, 'sk', 'n', 'i', ?2)",
                rusqlite::params![&key, now_stamp()],
            )
            .expect("promotion");
        connection
            .execute(
                "INSERT INTO api_endpoints
                     (id, project_root, name, method, path, created_at, updated_at)
                 VALUES ('ep_forget', ?1, 'n', 'GET', '/', ?2, ?2)",
                rusqlite::params![&key, now_stamp()],
            )
            .expect("endpoint");
        connection
            .execute(
                "INSERT INTO api_scenarios
                     (id, project_root, name, created_at, updated_at)
                 VALUES ('sc_forget', ?1, 'n', ?2, ?2)",
                rusqlite::params![&key, now_stamp()],
            )
            .expect("scenario");
        connection
            .execute(
                "INSERT INTO api_auth_profiles
                     (id, project_root, name, kind, created_at, updated_at)
                 VALUES ('auth_forget', ?1, 'n', 'bearer', ?2, ?2)",
                rusqlite::params![&key, now_stamp()],
            )
            .expect("auth");
    }
    assert!(store.forget(&root).expect("forget"));
    let connection = store.lock();
    let remaining = |sql: &str| -> i64 {
        connection
            .query_row(sql, rusqlite::params![&key, &scope_id], |row| row.get(0))
            .expect("count")
    };
    assert_eq!(
        remaining("SELECT COUNT(*) FROM watcher_claims WHERE project_scope_id IN (?1, ?2)"),
        0
    );
    assert_eq!(
        remaining("SELECT COUNT(*) FROM worker_assignments WHERE project_scope_id IN (?1, ?2)"),
        0
    );
    assert_eq!(
        remaining("SELECT COUNT(*) FROM worker_leases WHERE project_scope_id IN (?1, ?2)"),
        0
    );
    assert_eq!(
        remaining("SELECT COUNT(*) FROM skill_promotions WHERE project_root IN (?1, ?2)"),
        0
    );
    for table in ["api_endpoints", "api_scenarios", "api_auth_profiles"] {
        assert_eq!(
            remaining(&format!(
                "SELECT COUNT(*) FROM {table} WHERE project_root IN (?1, ?2)"
            )),
            0
        );
    }
    for table in [
        "session_waits",
        "ask_user_questions",
        "turns",
        "durability_journal",
        "subagent_messages",
        "repl_snapshots",
        "work_receipts",
        "agent_sessions",
        "watcher_scope_state",
        "open_findings",
    ] {
        assert_eq!(
            remaining(&format!(
                "SELECT COUNT(*) FROM {table} WHERE project_scope_id IN (?1, ?2)"
            )),
            0,
            "{table} kept orphan rows"
        );
    }
    assert_eq!(
        remaining("SELECT COUNT(*) FROM assistant_sessions WHERE scope_id IN (?1, ?2)"),
        0
    );
    drop(connection);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn deleting_a_watcher_session_clears_its_derived_work_and_children() {
    let (dir, store) = temp_store("watcher-reset");
    let scope = "/reset/project";
    let main = store
        .get_or_create_assistant_session(scope)
        .expect("main session");
    let watcher = store
        .get_or_create_assistant_session_for_owner(scope, "watcher:wat_x")
        .expect("watcher session");
    store
        .append_assistant_message(&main.id, "user", "keep", "complete", None, None)
        .expect("main message");
    store
        .append_assistant_message(&watcher.id, "user", "reset", "complete", None, None)
        .expect("watcher message");
    store
        .create_session_wait(
            scope,
            &watcher.id,
            "trn_w",
            "timer",
            &json!({"seconds": 1}),
            None,
        )
        .expect("wait");
    store
        .create_ask_user_question(scope, &watcher.id, "trn_w", &json!({"questions": []}))
        .expect("question");
    let turn = store
        .create_turn(
            scope,
            "watcher:wat_x",
            Some("watcher:wat_x"),
            "watcher",
            "running",
        )
        .expect("turn");
    store
        .append_durability_journal(
            scope,
            Some(watcher.id.as_str()),
            &turn.id,
            "started",
            "running",
            &json!({}),
        )
        .expect("journal");
    store
        .put_repl_snapshot(&format!("mcp:{}", watcher.id), scope, "mcp", "{}")
        .expect("snapshot");
    let child = {
        let session = test_agent_session(scope, "fs_child_reset", &watcher.id);
        store.register_agent_session(&session).expect("child")
    };
    store
        .enqueue_subagent_message(
            scope,
            &watcher.id,
            &child.id,
            Some(turn.id.as_str()),
            "parent",
            "work",
        )
        .expect("message");
    store
        .create_worker_assignment(&child.id, scope, "", "", &[], &[], "lease")
        .expect("assignment");
    store
        .acquire_worker_lease(&child.id, scope, 1)
        .expect("lease");
    store
        .append_work_receipt(
            scope,
            crate::RECEIPT_LAST_WATCHER_NUDGE,
            Some("watcher:wat_x"),
            "nudge",
            &json!({}),
        )
        .expect("watcher receipt");
    store
        .append_work_receipt(
            scope,
            crate::RECEIPT_LAST_EDIT,
            Some("agent"),
            "edit",
            &json!({}),
        )
        .expect("main receipt");

    assert!(store
        .delete_assistant_session_for_owner(scope, "watcher:wat_x")
        .expect("delete watcher"));
    assert!(!store
        .delete_assistant_session_for_owner(scope, "watcher:wat_x")
        .expect("delete twice"));
    {
        let connection = store.lock();
        let count = |sql: &str, param: &str| -> i64 {
            connection
                .query_row(sql, [param], |row| row.get(0))
                .expect("count")
        };
        assert_eq!(
            count(
                "SELECT COUNT(*) FROM session_waits WHERE assistant_session_id = ?1",
                &watcher.id
            ),
            0
        );
        assert_eq!(
            count(
                "SELECT COUNT(*) FROM ask_user_questions WHERE assistant_session_id = ?1",
                &watcher.id
            ),
            0
        );
        assert_eq!(
            count(
                "SELECT COUNT(*) FROM turns WHERE owner_key = ?1",
                "watcher:wat_x"
            ),
            0
        );
        assert_eq!(
            count(
                "SELECT COUNT(*) FROM durability_journal WHERE assistant_session_id = ?1",
                &watcher.id
            ),
            0
        );
        assert_eq!(
            count(
                "SELECT COUNT(*) FROM durability_journal WHERE turn_id = ?1",
                &turn.id
            ),
            0
        );
        assert_eq!(
            count(
                "SELECT COUNT(*) FROM repl_snapshots WHERE project_scope_id = ?1",
                scope
            ),
            0
        );
        assert_eq!(
            count(
                "SELECT COUNT(*) FROM agent_sessions WHERE id = ?1",
                &child.id
            ),
            0
        );
        assert_eq!(
            count(
                "SELECT COUNT(*) FROM subagent_messages WHERE child_session_id = ?1",
                &child.id
            ),
            0
        );
        assert_eq!(
            count(
                "SELECT COUNT(*) FROM worker_assignments WHERE session_id = ?1",
                &child.id
            ),
            0
        );
        assert_eq!(
            count(
                "SELECT COUNT(*) FROM worker_leases WHERE session_id = ?1",
                &child.id
            ),
            0
        );
        assert_eq!(
            count(
                "SELECT COUNT(*) FROM work_receipts WHERE actor = ?1",
                "watcher:wat_x"
            ),
            0
        );
        assert_eq!(
            count(
                "SELECT COUNT(*) FROM work_receipts WHERE actor = ?1",
                "agent"
            ),
            1
        );
        assert_eq!(
            count(
                "SELECT COUNT(*) FROM assistant_sessions WHERE id = ?1",
                &main.id
            ),
            1
        );
    }
    assert_eq!(
        store
            .list_assistant_messages(&main.id, 10)
            .expect("main messages")
            .len(),
        1
    );
    let _ = std::fs::remove_dir_all(dir);
}

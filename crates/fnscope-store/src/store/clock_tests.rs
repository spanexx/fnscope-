use super::*;
use serde_json::json;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_store(label: &str) -> (std::path::PathBuf, Store) {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "fnscope-clock-{label}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let store = Store::open(dir.join("fnscope.db")).expect("store");
    (dir, store)
}

#[test]
fn receipts_are_append_only_latest_per_kind_and_update_scope_and_global_counters() {
    let (dir, store) = temp_store("receipts");
    let first = store
        .append_work_receipt(
            "/project/a",
            RECEIPT_LAST_EDIT,
            Some("agent"),
            "wrote src/a.ts",
            &json!({ "path": "src/a.ts" }),
        )
        .expect("first receipt");
    assert!(first.id.starts_with("rcp_"));
    store
        .append_work_receipt(
            "/project/a",
            RECEIPT_LAST_USER_INPUT,
            Some("human"),
            "please fix the parser",
            &json!({ "seq": 1 }),
        )
        .expect("user receipt");
    store
        .append_work_receipt(
            "/project/a",
            RECEIPT_LAST_EDIT,
            Some("agent"),
            "patched src/a.ts",
            &json!({ "path": "src/a.ts", "linesAdded": 1 }),
        )
        .expect("second edit");
    assert!(store
        .append_work_receipt("/project/a", "not_a_receipt", None, "ignored", &json!({}))
        .is_err());
    let list = store
        .list_work_receipts(Some("/project/a"), Some(RECEIPT_LAST_EDIT), 10)
        .expect("list");
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].summary, "patched src/a.ts");
    assert_eq!(
        store
            .get_cadence_counter("/project/a", "receipts.last_edit")
            .expect("counter")
            .expect("row")
            .value,
        2
    );
    assert_eq!(
        store
            .get_cadence_counter(GLOBAL_SCOPE_KEY, "receipts.total")
            .expect("global counter")
            .expect("row")
            .value,
        3
    );
    let snapshot = store
        .clock_snapshot_at("/project/a", Utc::now() + chrono::Duration::seconds(90))
        .expect("snapshot");
    assert_eq!(snapshot.receipts.len(), 2);
    assert_eq!(snapshot.receipts[0].kind, RECEIPT_LAST_EDIT);
    assert_eq!(snapshot.receipts[0].summary, "patched src/a.ts");
    assert!(snapshot.receipts[0].age_seconds >= 90);
    assert_eq!(snapshot.receipts[1].kind, RECEIPT_LAST_USER_INPUT);
    assert_eq!(snapshot.counters.len(), 3);
    assert_eq!(snapshot.global_counters.len(), 3);
    assert!(snapshot.local_time.contains('T'));
    assert!(!snapshot.timezone_offset.is_empty());
    assert!(!snapshot.now.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn forget_removes_project_receipts_and_counters_but_keeps_global_rows() {
    let (dir, store) = temp_store("forget");
    let root = dir.join("project");
    std::fs::create_dir_all(&root).expect("project dir");
    store
        .create_project(
            &root,
            &fnscope_model::ProjectBlueprint {
                name: "clock".to_owned(),
                language: "Rust".to_owned(),
                framework: None,
                database: None,
                notes: None,
            },
        )
        .expect("project");
    let key = crate::canonical_root(&root).expect("canonical root");
    store
        .append_work_receipt(&key, RECEIPT_LAST_EDIT, None, "edited", &json!({}))
        .expect("scope receipt");
    store
        .append_work_receipt(
            GLOBAL_SCOPE_KEY,
            RECEIPT_LAST_EDIT,
            None,
            "global",
            &json!({}),
        )
        .expect("global receipt");
    store
        .increment_cadence_counter(&key, "tokens.used", 5)
        .expect("scope counter");
    assert!(store.forget(&root).expect("forget"));
    assert!(store
        .list_work_receipts(Some(&key), None, 10)
        .expect("scope receipts")
        .is_empty());
    assert!(store
        .list_cadence_counters(&key)
        .expect("scope counters")
        .is_empty());
    assert_eq!(
        store
            .list_work_receipts(Some(GLOBAL_SCOPE_KEY), None, 10)
            .expect("global receipts")
            .len(),
        1
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn cadence_counters_increment_and_are_isolated_by_scope() {
    let (dir, store) = temp_store("counters");
    assert_eq!(
        store
            .increment_cadence_counter("/project/a", "tokens.used", 120)
            .expect("increment"),
        120
    );
    assert_eq!(
        store
            .increment_cadence_counter("/project/a", "tokens.used", 30)
            .expect("increment"),
        150
    );
    assert_eq!(
        store
            .increment_cadence_counter(GLOBAL_SCOPE_KEY, "tokens.used", 150)
            .expect("global increment"),
        150
    );
    assert_eq!(
        store
            .get_cadence_counter("/project/a", "tokens.used")
            .expect("get")
            .expect("row")
            .value,
        150
    );
    assert!(store
        .list_cadence_counters("/project/b")
        .expect("list")
        .is_empty());
    let snapshot = store.clock_snapshot("/project/a").expect("snapshot");
    assert_eq!(snapshot.counters[0].counter_key, "tokens.used");
    assert_eq!(snapshot.global_counters[0].value, 150);
    assert!(store
        .increment_cadence_counter("/project/a", " ", 1)
        .is_err());
    let _ = std::fs::remove_dir_all(dir);
}

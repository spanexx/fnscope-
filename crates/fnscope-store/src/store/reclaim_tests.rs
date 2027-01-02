use super::*;
use crate::Store;
use serde_json::json;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_dir(label: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "fnscope-reclaim-{label}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

#[test]
fn new_databases_use_incremental_auto_vacuum_and_reclaim_pages() {
    let dir = temp_dir("new");
    let db = dir.join("fnscope.db");
    let store = Store::open(&db).expect("store");
    let initial = store.database_space().expect("space");
    assert_eq!(initial.auto_vacuum, 2, "new DB must use INCREMENTAL");
    let payload = "z".repeat(1024 * 1024);
    for index in 0..8 {
        store
            .append_work_receipt(
                "/reclaim/project",
                crate::RECEIPT_LAST_EDIT,
                Some("agent"),
                "big",
                &json!({ "blob": payload, "index": index }),
            )
            .expect("receipt");
    }
    {
        let connection = store.lock();
        connection
            .execute("DELETE FROM work_receipts", [])
            .expect("delete receipts");
    }
    let before = store.database_space().expect("space before");
    assert!(before.freelist_count > 0, "deleted rows should free pages");
    let reclaimed = store.reclaim_pages(4096).expect("reclaim");
    assert!(reclaimed > 0, "incremental vacuum should remove free pages");
    let after = store.database_space().expect("space after");
    assert!(after.freelist_count < before.freelist_count);
    drop(store);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn existing_database_compacts_once_and_preserves_rows() {
    let dir = temp_dir("legacy");
    let db = dir.join("legacy.db");
    {
        let connection = rusqlite::Connection::open(&db).expect("raw db");
        connection
            .execute_batch(
                "CREATE TABLE legacy_blob (id INTEGER PRIMARY KEY, body BLOB);
                 INSERT INTO legacy_blob (body) VALUES (zeroblob(1048576));",
            )
            .expect("seed legacy");
        for _ in 0..24 {
            connection
                .execute(
                    "INSERT INTO legacy_blob (body) VALUES (zeroblob(65536))",
                    [],
                )
                .expect("seed row");
        }
        connection
            .execute("DELETE FROM legacy_blob WHERE id > 2", [])
            .expect("delete rows");
    }
    let store = Store::open(&db).expect("open legacy");
    assert_eq!(
        store.database_space().expect("legacy space").auto_vacuum,
        0,
        "opening an existing DB must not run a live startup VACUUM"
    );
    let before = store.database_space().expect("before");
    assert!(before.freelist_count > 0);
    let compacted = store
        .compact_if_needed(0)
        .expect("compact")
        .expect("legacy DB is mostly free");
    assert_eq!(compacted.auto_vacuum, 2);
    assert!(compacted.page_count < before.page_count);
    assert!(compacted.freelist_count < before.freelist_count);
    let remaining: i64 = {
        let connection = store.lock();
        connection
            .query_row("SELECT COUNT(*) FROM legacy_blob", [], |row| row.get(0))
            .expect("rows")
    };
    assert_eq!(remaining, 2);
    assert_eq!(
        store.database_space().expect("after").auto_vacuum,
        2,
        "incremental auto-vacuum persists after compaction"
    );
    drop(store);
    let _ = std::fs::remove_dir_all(dir);
}

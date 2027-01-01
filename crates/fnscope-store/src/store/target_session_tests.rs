use super::*;
use serde_json::json;
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn waits_and_questions_store_target_session_owner_key() {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "fnscope-target-session-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let store = Store::open(dir.join("fnscope.db")).expect("store");
    let main = store
        .get_or_create_assistant_session("/project/a")
        .expect("main session");
    let watcher = store
        .get_or_create_assistant_session_for_owner("/project/a", "watcher:w1")
        .expect("watcher session");

    let main_wait = store
        .create_session_wait(
            "/project/a",
            &main.id,
            "trn_main",
            "timer",
            &json!({ "seconds": 1 }),
            None,
        )
        .expect("main wait");
    assert_eq!(main_wait.owner_key, "main");
    let watcher_wait = store
        .create_session_wait(
            "/project/a",
            &watcher.id,
            "trn_watcher",
            "timer",
            &json!({ "seconds": 1 }),
            None,
        )
        .expect("watcher wait");
    assert_eq!(watcher_wait.owner_key, "watcher:w1");
    let reloaded = store
        .get_session_wait(&watcher_wait.id)
        .expect("get wait")
        .expect("row");
    assert_eq!(reloaded.assistant_session_id, watcher.id);
    assert_eq!(reloaded.owner_key, "watcher:w1");

    let main_question = store
        .create_ask_user_question(
            "/project/a",
            &main.id,
            "trn_main",
            &json!({ "questions": [{ "question": "Main?", "header": "M", "options": [] }] }),
        )
        .expect("main question");
    assert_eq!(main_question.owner_key, "main");
    let watcher_question = store
        .create_ask_user_question(
            "/project/a",
            &watcher.id,
            "trn_watcher",
            &json!({ "questions": [{ "question": "Watcher?", "header": "W", "options": [] }] }),
        )
        .expect("watcher question");
    assert_eq!(watcher_question.owner_key, "watcher:w1");
    let reloaded = store
        .get_ask_user_question(&watcher_question.id)
        .expect("get question")
        .expect("row");
    assert_eq!(reloaded.assistant_session_id, watcher.id);
    assert_eq!(reloaded.owner_key, "watcher:w1");

    // Legacy fixture sessions without an assistant row default to main.
    let legacy_wait = store
        .create_session_wait(
            "/project/a",
            "as_missing",
            "trn_legacy",
            "timer",
            &json!({ "seconds": 1 }),
            None,
        )
        .expect("legacy wait");
    assert_eq!(legacy_wait.owner_key, "main");
    let _ = std::fs::remove_dir_all(dir);
}

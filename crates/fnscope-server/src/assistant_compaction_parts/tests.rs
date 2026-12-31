use std::collections::VecDeque;
use std::fs;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use fnscope_store::Store;

use super::*;
use crate::assistant::{AssistantBackend, AssistantMessage};
use crate::assistant_compaction::{prepare_checkpoint, run_manual_compaction, CompactionSettings};

struct FakeBackend {
    replies: Mutex<VecDeque<Result<String, String>>>,
    calls: Mutex<usize>,
}

impl FakeBackend {
    fn new(replies: Vec<Result<String, String>>) -> Arc<Self> {
        Arc::new(Self {
            replies: Mutex::new(replies.into()),
            calls: Mutex::new(0),
        })
    }

    fn calls(&self) -> usize {
        *self.calls.lock().expect("calls")
    }
}

impl AssistantBackend for FakeBackend {
    fn answer(
        &self,
        _system: &str,
        _history: &[AssistantMessage],
        _prompt: &str,
        _image: Option<&str>,
    ) -> Result<String, String> {
        *self.calls.lock().expect("calls") += 1;
        self.replies
            .lock()
            .expect("replies")
            .pop_front()
            .unwrap_or_else(|| Err("no reply queued".to_owned()))
    }
}

fn temp_store(label: &str) -> (Arc<Store>, std::path::PathBuf) {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "fnscope-compaction-run-{label}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("temp dir");
    let store = Arc::new(Store::open(dir.join("fnscope.db")).expect("store"));
    (store, dir)
}

fn seed_turns(store: &Store, session_id: &str, count: usize, chars: usize) {
    for index in 0..count {
        let role = if index % 2 == 0 { "user" } else { "assistant" };
        let content = format!("turn {index} {}", "x".repeat(chars));
        store
            .append_assistant_message(session_id, role, &content, "complete", None, None)
            .expect("message");
    }
}

fn archived_for(
    store: &Store,
    session: fnscope_store::AssistantSession,
    user_seq: i64,
    assistant_seq: i64,
) -> crate::ArchivedAsk {
    let messages = store
        .list_assistant_messages(&session.id, 10_000)
        .expect("messages");
    crate::ArchivedAsk {
        session_id: session.id.clone(),
        user_seq,
        assistant_seq,
        session,
        messages,
    }
}

fn summary_reply() -> String {
    "## Objective\n- Ship compaction\n\n## Requirements\n- (none)\n\n## Decisions\n- (none)\n\n\
     ## Work State\n### Completed\n- checkpoint\n### Active\n- (none)\n### Blocked\n- (none)\n\n\
     ## Next Move\n1. Test\n\n## Relevant Files\n- (none)\n\n## Important Context\n- test"
        .to_owned()
}

#[test]
fn settings_defaults_validate_and_persist_compaction_fields() {
    let dir = std::env::temp_dir().join(format!(
        "fnscope-compaction-settings-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).expect("dir");
    let path = dir.join("ai.json");
    let mut update = crate::ai_settings::AiSettingsUpdate {
        base_url: "http://127.0.0.1:4320/v1".to_owned(),
        model: "m".to_owned(),
        thinking: None,
        model_source: None,
        api_key: None,
        clear_api_key: false,
        enrich_scans: false,
        token_ceiling: Some(200_000),
        compaction_mode: Some("deterministic".to_owned()),
        auto_compaction: None,
        compaction_buffer: None,
        compaction_keep_tokens: None,
        agent_runtime: None,
        tool_mode: None,
    };
    let saved = crate::ai_settings::save(&path, update.clone()).expect("defaults");
    assert!(saved.auto_compaction);
    assert_eq!(saved.compaction_buffer, "15%");
    assert_eq!(saved.compaction_keep_tokens, 15_000);

    update.auto_compaction = Some(false);
    update.compaction_buffer = Some("20%".to_owned());
    update.compaction_keep_tokens = Some(24_000);
    let saved = crate::ai_settings::save(&path, update.clone()).expect("custom");
    assert!(!saved.auto_compaction);
    assert_eq!(saved.compaction_buffer, "20%");
    assert_eq!(saved.compaction_keep_tokens, 24_000);
    let view = saved.view(None);
    assert!(!view.auto_compaction);
    assert_eq!(view.compaction_buffer, "20%");
    assert_eq!(view.compaction_keep_tokens, 24_000);

    let mut omitted = update.clone();
    omitted.auto_compaction = None;
    omitted.compaction_buffer = None;
    omitted.compaction_keep_tokens = None;
    let preserved = crate::ai_settings::save(&path, omitted).expect("preserve");
    assert!(!preserved.auto_compaction);
    assert_eq!(preserved.compaction_buffer, "20%");
    assert_eq!(preserved.compaction_keep_tokens, 24_000);

    update.compaction_buffer = Some("100%".to_owned());
    assert!(crate::ai_settings::validate_update(&update).is_err());
    update.compaction_buffer = Some("15%".to_owned());
    update.compaction_keep_tokens = Some(-1);
    assert!(crate::ai_settings::validate_update(&update).is_err());

    fs::write(&path, r#"{"baseUrl":"http://127.0.0.1:1/v1","model":"m"}"#).expect("old file");
    let loaded = crate::ai_settings::load_saved(&path)
        .expect("load")
        .expect("saved");
    assert!(loaded.auto_compaction);
    assert_eq!(loaded.compaction_buffer, "15%");
    assert_eq!(loaded.compaction_keep_tokens, 15_000);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn manual_compaction_retries_empty_summary_and_emits_events() {
    let (store, dir) = temp_store("manual");
    let session = store
        .get_or_create_assistant_session("/projects/demo")
        .expect("session");
    seed_turns(&store, &session.id, 4, 200);
    let user = store
        .append_assistant_message(
            &session.id,
            "user",
            "current question",
            "complete",
            None,
            None,
        )
        .expect("user");
    let placeholder = store
        .append_assistant_message(&session.id, "assistant", "", "streaming", None, None)
        .expect("placeholder");
    let archived = archived_for(&store, session.clone(), user.seq, placeholder.seq);
    let backend = FakeBackend::new(vec![Ok(String::new()), Ok(summary_reply())]);
    let backend_dyn: Arc<dyn AssistantBackend> = backend.clone();
    let settings = CompactionSettings {
        auto: false,
        buffer: "15%".to_owned(),
        keep_tokens: 0,
        context_window: Some(16_000),
        model: "test/model".to_owned(),
        mode: "build".to_owned(),
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let outcome = runtime.block_on(run_manual_compaction(
        &store,
        Some(&backend_dyn),
        &archived,
        &settings,
        &format!("s{}", placeholder.seq),
        "",
        "current question",
    ));
    assert!(outcome.completed, "{outcome:?}");
    assert_eq!(backend.calls(), 2, "empty summary must be retried once");
    let row = store
        .latest_completed_assistant_compaction(&session.id)
        .expect("latest")
        .expect("row");
    assert_eq!(row.reason, "manual");
    assert_eq!(row.through_seq, 4);
    assert!(row.summary.contains("## Objective"));
    assert!(row.tokens_after < row.tokens_before);
    let events = store
        .list_agent_events(&session.id, &format!("s{}", placeholder.seq), 0)
        .expect("events");
    let kinds: Vec<&str> = events.iter().map(|event| event.kind.as_str()).collect();
    assert_eq!(kinds, vec!["CompactionStarted", "CompactionCompleted"]);
    let completed: serde_json::Value =
        serde_json::from_str(&events[1].payload_json).expect("payload");
    assert_eq!(completed["reason"], "manual");
    assert_eq!(completed["throughSeq"], 4);
    assert!(outcome
        .response_text()
        .contains("Compacted conversation through #m4"));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn model_failure_falls_back_to_a_deterministic_checkpoint() {
    let (store, dir) = temp_store("fallback");
    let session = store
        .get_or_create_assistant_session("/projects/demo")
        .expect("session");
    seed_turns(&store, &session.id, 3, 120);
    let user = store
        .append_assistant_message(&session.id, "user", "current", "complete", None, None)
        .expect("user");
    let placeholder = store
        .append_assistant_message(&session.id, "assistant", "", "streaming", None, None)
        .expect("placeholder");
    let messages = store
        .list_assistant_messages(&session.id, 100)
        .expect("messages");
    let backend = FakeBackend::new(vec![Err("provider down".to_owned())]);
    let outcome = run_compaction(CompactionRunRequest {
        store: &store,
        backend: Some(backend.as_ref()),
        session: &session,
        messages: &messages,
        current_user_seq: user.seq,
        assistant_seq: placeholder.seq,
        scope_id: &format!("s{}", placeholder.seq),
        mode: "build",
        reason: "manual",
        keep_tokens: 0,
        ceiling: 16_000,
        base_tokens: 100,
        model: Some("test/model"),
    });
    assert!(outcome.completed);
    let summary = outcome.summary.expect("summary");
    assert!(summary.contains("## Objective"));
    assert!(summary.contains("### Completed"));
    assert!(summary.contains("## Important Context"));
    let row = store
        .latest_completed_assistant_compaction(&session.id)
        .expect("latest")
        .expect("row");
    assert_eq!(row.status, "completed");
    assert!(row.summary.contains("Deterministic checkpoint"));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn auto_compaction_triggers_once_and_skips_without_new_messages() {
    let (store, dir) = temp_store("auto");
    let session = store
        .get_or_create_assistant_session("/projects/demo")
        .expect("session");
    seed_turns(&store, &session.id, 6, 10_000);
    let user = store
        .append_assistant_message(
            &session.id,
            "user",
            "current question",
            "complete",
            None,
            None,
        )
        .expect("user");
    let placeholder = store
        .append_assistant_message(&session.id, "assistant", "", "streaming", None, None)
        .expect("placeholder");
    let archived = archived_for(&store, session.clone(), user.seq, placeholder.seq);
    let backend = FakeBackend::new(vec![Ok(summary_reply()), Ok(summary_reply())]);
    let backend_dyn: Arc<dyn AssistantBackend> = backend.clone();
    let settings = CompactionSettings {
        auto: true,
        buffer: "15%".to_owned(),
        keep_tokens: 0,
        context_window: Some(16_000),
        model: "test/model".to_owned(),
        mode: "build".to_owned(),
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let scope = format!("s{}", placeholder.seq);
    let first = runtime.block_on(prepare_checkpoint(
        &store,
        Some(&backend_dyn),
        &archived,
        &settings,
        &scope,
        "",
        "current question",
    ));
    let checkpoint = first.expect("checkpoint");
    assert_eq!(checkpoint.through_seq, 6);
    let rows = store.list_assistant_compactions(&session.id).expect("rows");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].reason, "auto");
    assert_eq!(rows[0].status, "completed");
    let calls_after_first = backend.calls();
    let second = runtime.block_on(prepare_checkpoint(
        &store,
        Some(&backend_dyn),
        &archived,
        &settings,
        &scope,
        "",
        "current question",
    ));
    assert_eq!(second.expect("previous").through_seq, 6);
    assert_eq!(
        backend.calls(),
        calls_after_first,
        "no new messages => skip"
    );
    assert_eq!(
        store
            .list_assistant_compactions(&session.id)
            .expect("rows")
            .len(),
        1
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn manual_settings_work_when_auto_is_disabled() {
    let (store, dir) = temp_store("manual-off");
    let session = store
        .get_or_create_assistant_session("/projects/demo")
        .expect("session");
    seed_turns(&store, &session.id, 4, 400);
    let user = store
        .append_assistant_message(&session.id, "user", "current", "complete", None, None)
        .expect("user");
    let placeholder = store
        .append_assistant_message(&session.id, "assistant", "", "streaming", None, None)
        .expect("placeholder");
    let messages = store
        .list_assistant_messages(&session.id, 100)
        .expect("messages");
    let outcome = run_compaction(CompactionRunRequest {
        store: &store,
        backend: None,
        session: &session,
        messages: &messages,
        current_user_seq: user.seq,
        assistant_seq: placeholder.seq,
        scope_id: &format!("s{}", placeholder.seq),
        mode: "build",
        reason: "manual",
        keep_tokens: 0,
        ceiling: 16_000,
        base_tokens: 50,
        model: None,
    });
    assert!(outcome.completed);
    assert!(outcome.summary.expect("summary").contains("## Objective"));
    let _ = fs::remove_dir_all(dir);
}

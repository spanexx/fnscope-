use super::*;

#[test]
fn open_findings_upsert_by_key_and_resolve() {
    let dir = TestDir::new("open-findings");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let first = sample_open_finding("/projects/one", "wat_a", "cycle");
    let second = sample_open_finding("/projects/one", "wat_a", "orphan");
    assert_eq!(
        store
            .upsert_open_findings("/projects/one", "wat_a", &[first.clone(), second])
            .expect("upsert"),
        2
    );

    let mut updated = first.clone();
    updated.severity = "error".to_owned();
    updated.title = "Changed title".to_owned();
    updated.detail = "Changed detail".to_owned();
    updated.created_at = "2030-01-01T00:00:00Z".to_owned();
    store
        .upsert_open_findings("/projects/one", "wat_a", &[updated])
        .expect("upsert again");
    let findings = store
        .list_open_findings("/projects/one", Some("wat_a"))
        .expect("list");
    assert_eq!(findings.len(), 2, "the same key must update, not duplicate");
    let cycle = findings
        .iter()
        .find(|finding| finding.finding_key == "cycle")
        .expect("cycle");
    assert_eq!(cycle.severity, "error");
    assert_eq!(cycle.title, "Changed title");
    assert_eq!(cycle.detail, "Changed detail");
    assert_eq!(
        cycle.created_at, first.created_at,
        "an upsert must keep the original creation instant"
    );
    assert!(cycle.resolved_at.is_none());

    assert!(store
        .resolve_open_finding("/projects/one", "wat_a", "cycle")
        .expect("resolve"));
    assert!(
        !store
            .resolve_open_finding("/projects/one", "wat_a", "cycle")
            .expect("resolve again"),
        "an already resolved finding reports no change"
    );
    assert!(
        !store
            .resolve_open_finding("/projects/one", "wat_a", "missing")
            .expect("resolve missing"),
        "an unknown finding reports no change"
    );
    let open = store
        .list_open_findings("/projects/one", None)
        .expect("open list");
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].finding_key, "orphan");
}

#[test]
fn open_findings_list_is_open_only_and_newest_first() {
    let dir = TestDir::new("open-findings-order");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let mut older = sample_open_finding("/projects/one", "wat_a", "older");
    older.created_at = "2026-12-19T08:00:00Z".to_owned();
    let mut newer = sample_open_finding("/projects/one", "wat_a", "newer");
    newer.created_at = "2026-12-19T09:00:00Z".to_owned();
    let mut other = sample_open_finding("/projects/one", "wat_b", "other");
    other.created_at = "2026-12-19T10:00:00Z".to_owned();
    store
        .upsert_open_findings("/projects/one", "wat_a", &[older, newer])
        .expect("upsert a");
    store
        .upsert_open_findings("/projects/one", "wat_b", &[other])
        .expect("upsert b");
    store
        .resolve_open_finding("/projects/one", "wat_b", "other")
        .expect("resolve");
    let keys: Vec<String> = store
        .list_open_findings("/projects/one", None)
        .expect("list")
        .into_iter()
        .map(|finding| finding.finding_key)
        .collect();
    assert_eq!(keys, vec!["newer", "older"]);
    assert!(store
        .list_open_findings("/projects/one", Some("wat_b"))
        .expect("resolved watcher")
        .is_empty());
}

#[test]
fn forget_removes_watcher_scope_state_and_findings_but_keeps_profiles() {
    let (_dir, store, root) = project_with_store("watcher-forget");
    let key = canonical_root(&root).expect("canonical root");
    let scope_id = scope_id_for_root(&key);
    let profile = store
        .create_watcher_profile(&sample_watcher_profile("Keep me"))
        .expect("create profile");
    store
        .set_watcher_scope_enabled(&scope_id, &profile.id, true)
        .expect("enable project");
    store
        .set_watcher_scope_enabled("/projects/elsewhere", &profile.id, true)
        .expect("enable elsewhere");
    let finding = sample_open_finding(&scope_id, &profile.id, "cycle");
    store
        .upsert_open_findings(&scope_id, &profile.id, &[finding.clone()])
        .expect("upsert project");
    store
        .upsert_open_findings("/projects/elsewhere", &profile.id, &[finding])
        .expect("upsert elsewhere");

    assert!(store.forget(&root).expect("forget"));
    assert!(store
        .list_watcher_scope_states(&scope_id)
        .expect("project states")
        .is_empty());
    assert!(store
        .list_open_findings(&scope_id, None)
        .expect("project findings")
        .is_empty());
    assert_eq!(
        store
            .list_watcher_scope_states("/projects/elsewhere")
            .expect("other states")
            .len(),
        1,
        "forget must not touch another project"
    );
    assert_eq!(
        store
            .list_open_findings("/projects/elsewhere", None)
            .expect("other findings")
            .len(),
        1
    );
    assert_eq!(
        store.get_watcher_profile(&profile.id).expect("profile"),
        Some(profile),
        "watcher profiles are global and survive forget"
    );
}

#[test]
fn assistant_origin_is_optional_and_stamped_per_message() {
    let dir = TestDir::new("assistant-origin");
    let store = Store::open(dir.path().join("fnscope.db")).expect("open store");
    let session = store
        .get_or_create_assistant_session("/projects/origin")
        .expect("session");
    let user = store
        .append_assistant_message(&session.id, "user", "Keep going", "complete", None, None)
        .expect("user");
    let assistant = store
        .append_assistant_message(
            &session.id,
            "assistant",
            "Auto continued",
            "complete",
            None,
            Some(&user.id),
        )
        .expect("assistant");
    assert_eq!(user.origin, None, "human turns carry no origin stamp");
    assert_eq!(assistant.origin, None);

    store
        .set_assistant_origin(&session.id, user.seq, Some("watcher:wat_auto"))
        .expect("stamp user");
    store
        .set_assistant_origin(&session.id, assistant.seq, Some("watcher:wat_auto"))
        .expect("stamp assistant");
    let listed = store
        .list_assistant_messages(&session.id, 10)
        .expect("archive");
    assert_eq!(
        listed
            .iter()
            .map(|message| message.origin.as_deref())
            .collect::<Vec<_>>(),
        vec![Some("watcher:wat_auto"), Some("watcher:wat_auto")]
    );
    let got = store
        .get_assistant_message(&session.id, assistant.seq)
        .expect("get")
        .expect("row");
    assert_eq!(got.origin.as_deref(), Some("watcher:wat_auto"));

    store
        .set_assistant_origin(&session.id, user.seq, None)
        .expect("clear origin");
    let cleared = store
        .get_assistant_message(&session.id, user.seq)
        .expect("get")
        .expect("row");
    assert_eq!(cleared.origin, None);
    assert!(
        store
            .set_assistant_origin(&session.id, 99, Some("watcher:missing"))
            .is_err(),
        "an unknown message seq must not be silently accepted"
    );
}

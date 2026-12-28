//! Unit tests for deterministic checks, verdicts, tools, wake rules and presence.

use super::types::{
    finding, DEFAULT_WATCHER_TOOLS, MALFORMED_VERDICT_KEY, NO_PROGRESS_KEY, NO_TOOLS_SENTINEL,
    REPEATED_PROMPT_KEY,
};
use super::util::clip_excerpt;
use super::verdict::{
    auto_verdict_history, previous_auto_next_prompt, stop_repeated_prompt, stop_unchanged_findings,
};
use super::*;
use fnscope_store::{AssistantMessage as StoredMessage, WatcherProfile, WatcherScopeState};
use std::collections::BTreeSet;

fn profile(mode: &str) -> WatcherProfile {
    WatcherProfile {
        id: "wat_1".to_owned(),
        name: "Goal Conductor".to_owned(),
        enabled: true,
        engine_id: String::new(),
        model: None,
        thinking: None,
        instructions: String::new(),
        allowed_tools_json: "[]".to_owned(),
        mode: mode.to_owned(),
        countdown_seconds: 20,
        presence_aware: true,
        max_consecutive_turns: 5,
        session_policy: "persistent".to_owned(),
        created_at: String::new(),
        updated_at: String::new(),
    }
}

fn stored(seq: i64, role: &str, content: &str, origin: Option<&str>) -> StoredMessage {
    StoredMessage {
        id: format!("am_{seq}"),
        session_id: "as_test".to_owned(),
        seq,
        role: role.to_owned(),
        content: content.to_owned(),
        status: "complete".to_owned(),
        actions_json: None,
        source_msg_id: None,
        created_at: "2026-12-26T00:00:00Z".to_owned(),
        reply_to_seq: None,
        reply_snippet: None,
        model: None,
        usage_json: None,
        duration_ms: None,
        origin: origin.map(str::to_owned),
    }
}

#[test]
fn watcher_session_owner_is_namespaced_and_trimmed() {
    assert_eq!(session_owner("wat_a"), "watcher:wat_a");
    assert_eq!(session_owner(" wat_a "), "watcher:wat_a");
}

#[test]
fn verdicts_rank_errors_and_audit_mode_never_stages() {
    let warning = vec![finding(
        "warn",
        "k1".to_owned(),
        "A warning".to_owned(),
        "d".to_owned(),
    )];
    let nudge = verdict_for(&profile("nudge"), &warning);
    assert_eq!(nudge.verdict, "nudge");
    let staged = nudge.next_prompt.expect("nudge stages a prompt");
    assert!(staged.contains("A warning"), "staged: {staged}");

    let blocking = vec![finding(
        "error",
        "k2".to_owned(),
        "Broken".to_owned(),
        "d".to_owned(),
    )];
    assert_eq!(verdict_for(&profile("nudge"), &blocking).verdict, "halt");

    let audit = verdict_for(&profile("audit_only"), &warning);
    assert_eq!(audit.verdict, "nudge");
    assert_eq!(audit.next_prompt, None, "audit-only never stages");

    let clean = verdict_for(&profile("nudge"), &[]);
    assert_eq!(clean.verdict, "complete");
    assert_eq!(clean.next_prompt, None);

    let info_only = vec![finding(
        "info",
        "annotations-active".to_owned(),
        "Active annotations".to_owned(),
        "Resolve the user annotations.".to_owned(),
    )];
    let informational = verdict_for(&profile("nudge"), &info_only);
    assert_eq!(
        informational.verdict, "complete",
        "info-only notes must never escalate into a nudge"
    );
    assert_eq!(informational.next_prompt, None);
    assert!(informational.rationale.contains("No actionable findings"));
}

#[test]
fn auto_verdict_history_drops_own_auto_turns_but_keeps_human_chat() {
    let owner = session_owner("wat_1");
    let messages = vec![
        stored(1, "user", "human question", None),
        stored(2, "assistant", "human answer", None),
        stored(3, "user", "auto question", Some(&owner)),
        stored(4, "assistant", "{\"verdict\":\"nudge\"}", Some(&owner)),
    ];
    let filtered = auto_verdict_history(&messages, &owner);
    assert_eq!(filtered.len(), 2);
    assert_eq!(filtered[0].content, "human question");
    assert_eq!(filtered[1].content, "human answer");
}

#[test]
fn previous_auto_prompt_reads_latest_auto_verdict_only() {
    let owner = session_owner("wat_1");
    let messages = vec![
        stored(
            1,
            "assistant",
            "{\"verdict\":\"nudge\",\"nextPrompt\":\"First prompt\"}",
            Some(&owner),
        ),
        stored(2, "user", "human", None),
        stored(
            3,
            "assistant",
            "{\"verdict\":\"nudge\",\"nextPrompt\":\"Latest prompt\"}",
            Some(&owner),
        ),
        {
            let mut placeholder = stored(4, "assistant", "", Some(&owner));
            placeholder.status = "streaming".to_owned();
            placeholder
        },
    ];
    assert_eq!(
        previous_auto_next_prompt(&messages, &owner).as_deref(),
        Some("Latest prompt")
    );
}

#[test]
fn stop_repeated_prompt_halts_identical_auto_continuation() {
    let combined = WatcherVerdict {
        verdict: "nudge".to_owned(),
        next_prompt: Some("Continue with graph change review".to_owned()),
        rationale: "open gaps".to_owned(),
        findings: Vec::new(),
    };
    let stopped = stop_repeated_prompt(combined.clone(), Some("Continue with graph change review"));
    assert_eq!(stopped.verdict, "halt");
    assert_eq!(stopped.next_prompt, None);
    assert!(stopped.rationale.contains("repeated the same next prompt"));
    assert!(stopped
        .findings
        .iter()
        .any(|item| item.key == REPEATED_PROMPT_KEY && item.severity == "error"));

    let changed = stop_repeated_prompt(combined, Some("A different prompt"));
    assert_eq!(changed.verdict, "nudge");
    assert_eq!(
        changed.next_prompt.as_deref(),
        Some("Continue with graph change review")
    );
}

#[test]
fn stop_unchanged_findings_halts_repeated_automatic_finding_sets() {
    let warning = finding(
        "warn",
        "schema-empty:x".to_owned(),
        "Empty schema".to_owned(),
        "Add fields".to_owned(),
    );
    let combined = WatcherVerdict {
        verdict: "nudge".to_owned(),
        next_prompt: Some("Fix the empty schema".to_owned()),
        rationale: "still open".to_owned(),
        findings: vec![warning.clone()],
    };
    let stopped = stop_unchanged_findings(combined.clone(), &[warning.clone()], true);
    assert_eq!(stopped.verdict, "halt");
    assert_eq!(stopped.next_prompt, None);
    assert!(stopped.rationale.contains("same findings"));
    assert!(stopped
        .findings
        .iter()
        .any(|item| item.key == NO_PROGRESS_KEY && item.severity == "error"));

    let manual = stop_unchanged_findings(combined.clone(), &[warning], false);
    assert_eq!(manual.verdict, "nudge", "manual runs never self-brake");
    let changed = stop_unchanged_findings(
        combined.clone(),
        &[finding(
            "warn",
            "schema-empty:y".to_owned(),
            "Other schema".to_owned(),
            "Add fields".to_owned(),
        )],
        true,
    );
    assert_eq!(changed.verdict, "nudge");
    let clean = WatcherVerdict {
        verdict: "nudge".to_owned(),
        next_prompt: Some("Keep going".to_owned()),
        rationale: "goal still open".to_owned(),
        findings: Vec::new(),
    };
    assert_eq!(
        stop_unchanged_findings(clean, &combined.findings, true).verdict,
        "nudge",
        "no findings means no fingerprint to compare"
    );
}

#[test]
fn combine_verdict_does_not_stage_info_only_deterministic_findings() {
    let deterministic = verdict_for(
        &profile("nudge"),
        &[finding(
            "info",
            "graph-unreviewed".to_owned(),
            "Unreviewed graph changes".to_owned(),
            "Review the change ledger.".to_owned(),
        )],
    );
    let parsed = parse_verdict(
        "{\"verdict\":\"complete\",\"rationale\":\"done\",\"findings\":[]}",
        &profile("nudge"),
    );
    let combined = combine_verdict(&profile("nudge"), &deterministic, &parsed);
    assert_eq!(combined.verdict, "complete");
    assert_eq!(combined.next_prompt, None);
    assert_eq!(combined.findings.len(), 1);
    assert_eq!(combined.findings[0].severity, "info");
}

#[test]
fn clip_excerpt_keeps_both_the_opening_and_the_conclusion() {
    let text = format!("OPENING {} CONCLUSION", "x".repeat(200));
    let clipped = clip_excerpt(&text, 80);
    assert!(clipped.chars().count() <= 81);
    assert!(clipped.starts_with("OPENING"));
    assert!(clipped.ends_with("CONCLUSION"));
}

#[test]
fn parse_verdict_reads_json_inside_prose_and_fences() {
    let answered = parse_verdict(
        "Done reviewing.\n```json\n{\"verdict\":\"continue\",\"rationale\":\"Goal still open\",\
             \"nextPrompt\":\"Finish the ledger\",\"findings\":[{\"title\":\"Missing edge\",\
             \"severity\":\"warning\",\"detail\":\"Draft has no edge\"}]}\n```",
        &profile("nudge"),
    );
    assert_eq!(answered.verdict, "continue");
    assert_eq!(answered.rationale, "Goal still open");
    assert_eq!(answered.next_prompt.as_deref(), Some("Finish the ledger"));
    assert_eq!(answered.findings.len(), 1);
    assert_eq!(answered.findings[0].severity, "warn");
    assert_eq!(answered.findings[0].title, "Missing edge");
    assert!(answered.findings[0].key.starts_with("llm-"));
}

#[test]
fn parse_verdict_malformed_answer_fails_closed_as_halt() {
    let prose = "I think things look fine, keep going!";
    let verdict = parse_verdict(prose, &profile("nudge"));
    assert_eq!(verdict.verdict, "halt");
    assert_eq!(verdict.rationale, prose);
    assert_eq!(verdict.next_prompt, None);
    assert_eq!(verdict.findings.len(), 1);
    assert_eq!(verdict.findings[0].key, MALFORMED_VERDICT_KEY);
    assert_eq!(verdict.findings[0].severity, "error");

    let bad_verdict = parse_verdict("{\"verdict\":\"shipit\"}", &profile("nudge"));
    assert_eq!(bad_verdict.verdict, "halt");
    assert_eq!(bad_verdict.rationale, "{\"verdict\":\"shipit\"}");
    assert_eq!(bad_verdict.findings[0].key, MALFORMED_VERDICT_KEY);
}

#[test]
fn parse_verdict_suppresses_prompts_for_audit_and_complete() {
    let raw = "{\"verdict\":\"nudge\",\"rationale\":\"fix\",\"nextPrompt\":\"Do it\"}";
    let audit = parse_verdict(raw, &profile("audit_only"));
    assert_eq!(audit.verdict, "nudge");
    assert_eq!(audit.next_prompt, None);

    let complete = parse_verdict(
        "{\"verdict\":\"complete\",\"rationale\":\"done\",\"nextPrompt\":\"No more\"}",
        &profile("nudge"),
    );
    assert_eq!(complete.verdict, "complete");
    assert_eq!(complete.next_prompt, None);
}

#[test]
fn parse_verdict_keys_unkeyed_findings_stably_and_drops_untitled() {
    let raw = "{\"verdict\":\"nudge\",\"findings\":[{\"title\":\"Broken schema\",\
                   \"severity\":\"high\"},{\"title\":\"Broken schema\"},{\"title\":\"\"},\
                   {\"key\":\"custom\",\"title\":\"Dangling edge\",\"severity\":\"info\"}]}";
    let first = parse_verdict(raw, &profile("nudge"));
    let second = parse_verdict(raw, &profile("nudge"));
    assert_eq!(first.findings.len(), 2);
    assert_eq!(first.findings[0].key, second.findings[0].key);
    assert_eq!(first.findings[0].severity, "error");
    assert_eq!(first.findings[1].key, "custom");
    assert_eq!(first.findings[1].severity, "info");
}

#[test]
fn combine_verdict_lets_deterministic_blockers_win() {
    let deterministic = verdict_for(
        &profile("nudge"),
        &[finding(
            "error",
            "schema-empty:x".to_owned(),
            "Empty".to_owned(),
            "Add fields".to_owned(),
        )],
    );
    let parsed = parse_verdict(
        "{\"verdict\":\"continue\",\"rationale\":\"all good\",\"nextPrompt\":\"Go\"}",
        &profile("nudge"),
    );
    let combined = combine_verdict(&profile("nudge"), &deterministic, &parsed);
    assert_eq!(combined.verdict, "halt");
    assert!(combined.rationale.contains("Empty schema") || combined.rationale.contains("fix"));
    assert_eq!(combined.findings.len(), 1);
    assert!(combined.next_prompt.is_some(), "halt still stages a digest");
}

#[test]
fn combine_verdict_keeps_model_nudge_with_staged_fallback_prompt() {
    let deterministic = verdict_for(&profile("nudge"), &[]);
    let parsed = parse_verdict(
        "{\"verdict\":\"nudge\",\"rationale\":\"the goal has one open question\"}",
        &profile("nudge"),
    );
    let combined = combine_verdict(&profile("nudge"), &deterministic, &parsed);
    assert_eq!(combined.verdict, "nudge");
    assert!(combined
        .next_prompt
        .as_deref()
        .unwrap_or("")
        .contains("Goal Conductor"));
}

#[test]
fn allowed_tools_fail_closed_on_empty_and_bad_json() {
    let mut watcher = profile("nudge");
    watcher.allowed_tools_json = "[]".to_owned();
    assert_eq!(
        resolve_allowed_tools(&watcher),
        vec![NO_TOOLS_SENTINEL.to_owned()],
        "explicitly empty must not admit the whole catalog"
    );
    watcher.allowed_tools_json = "not json".to_owned();
    assert_eq!(
        resolve_allowed_tools(&watcher).len(),
        DEFAULT_WATCHER_TOOLS.len()
    );
    watcher.allowed_tools_json = "[\" goal.get \",\"goal.get\",\"annotation.list\"]".to_owned();
    assert_eq!(
        resolve_allowed_tools(&watcher),
        vec!["goal.get".to_owned(), "annotation.list".to_owned()]
    );
}

#[test]
fn auto_wake_requires_enabled_state_and_remaining_turns() {
    let mut watcher = profile("nudge");
    watcher.max_consecutive_turns = 2;
    let mut state = WatcherScopeState {
        project_scope_id: "p".to_owned(),
        watcher_id: watcher.id.clone(),
        enabled: true,
        last_session_id: None,
        consecutive_turns: 1,
        last_finding: None,
        updated_at: String::new(),
    };
    assert!(!auto_wake_allowed(&watcher, None));
    assert!(auto_wake_allowed(&watcher, Some(&state)));
    state.consecutive_turns = 2;
    assert!(!auto_wake_allowed(&watcher, Some(&state)));
    state.consecutive_turns = 0;
    state.enabled = false;
    assert!(!auto_wake_allowed(&watcher, Some(&state)));
    state.enabled = true;
    watcher.enabled = false;
    assert!(!auto_wake_allowed(&watcher, Some(&state)));
}

#[test]
fn standing_instructions_carry_role_profile_rules_and_contract() {
    let mut watcher = profile("nudge");
    watcher.instructions = "Watch the goal until it is verified.".to_owned();
    let text = standing_instructions(&watcher);
    assert!(text.contains("Goal Conductor"));
    assert!(text.contains("Watch the goal until it is verified."));
    assert!(text.contains("\"verdict\""));
    assert!(text.contains("malformed answer halts automatically"));
}

#[test]
fn default_watcher_tools_match_the_canonical_read_only_catalog() {
    assert_eq!(DEFAULT_WATCHER_TOOLS.len(), 18);
    assert!(DEFAULT_WATCHER_TOOLS.contains(&"annotation.list"));
    assert!(DEFAULT_WATCHER_TOOLS.contains(&"workspace.list_dir"));
    assert!(!DEFAULT_WATCHER_TOOLS.contains(&"workspace.listDir"));
    assert!(!DEFAULT_WATCHER_TOOLS.contains(&"change.list"));
    assert!(!DEFAULT_WATCHER_TOOLS.contains(&"type.list"));
    let unique: BTreeSet<&str> = DEFAULT_WATCHER_TOOLS.iter().copied().collect();
    assert_eq!(unique.len(), DEFAULT_WATCHER_TOOLS.len());
}

#[test]
fn halt_drains_every_project_countdown_and_labels_the_actor() {
    let presence = WatcherPresence::new();
    let mut earlier = profile("auto_continue");
    earlier.id = "wat_earlier".to_owned();
    let mut later = profile("auto_continue");
    later.id = "wat_later".to_owned();
    presence.schedule("project", &earlier, "earlier prompt", 30);
    presence.schedule("project", &later, "later prompt", 30);

    presence.halt("project", "wat_later", "Later Watcher");

    let (countdowns, stops) = presence.snapshot("project");
    assert!(countdowns.is_empty(), "halt drains every pending countdown");
    assert_eq!(stops["wat_later"].reason, "halt");
    assert!(stops["wat_later"]
        .message
        .contains("Halt: `Later Watcher` stopped automatic continuation."));
    assert_eq!(stops["wat_earlier"].reason, "halt");
    assert!(stops["wat_earlier"]
        .message
        .contains("Auto-continue vetoed: `Later Watcher` halted."));
}

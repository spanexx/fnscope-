//! Pure policy tests for the step-limit guard contract.

use super::step_guard::*;
use crate::events::TaskItem;

use super::*;

fn report() -> StepLimitReport {
    StepLimitReport {
        step: 24,
        soft_limit: 24,
        auto_continues_used: 0,
        auto_continue_cap: 3,
        hard_step_cap: 192,
        tool_calls: 10,
        recent_tools: vec!["workspace.read_file|{}|ok".to_owned()],
        duplicate_calls: 0,
        alternating_calls: false,
        consecutive_failures: 0,
        open_tasks: vec!["Finish tests".to_owned()],
        last_text_excerpt: "Checking the next file".to_owned(),
        elapsed_ms: Some(1200),
        cancelled: false,
    }
}

#[test]
fn parser_accepts_strict_yes_no_and_json_booleans() {
    assert_eq!(
        parse_classifier_reply("YES"),
        StepLimitDecision::Continue {
            reason: "Progress check approved continuing.".to_owned()
        }
    );
    let yes = parse_classifier_reply("YES\nREASON: still making progress");
    assert!(
        matches!(yes, StepLimitDecision::Continue { reason } if reason == "still making progress")
    );
    let no = parse_classifier_reply("NO: repeated failures");
    assert!(matches!(no, StepLimitDecision::AskUser { reason } if reason == "repeated failures"));
    assert!(matches!(
        parse_classifier_reply("true"),
        StepLimitDecision::Continue { .. }
    ));
    assert!(matches!(
        parse_classifier_reply("false"),
        StepLimitDecision::AskUser { .. }
    ));
}

#[test]
fn parser_fails_closed_for_empty_and_malformed_replies() {
    for bad in [
        "",
        "   ",
        "maybe",
        "YES please",
        "{\"continue\": true}",
        "null",
    ] {
        assert!(
            matches!(
                parse_classifier_reply(bad),
                StepLimitDecision::AskUser { .. }
            ),
            "expected AskUser for {bad:?}"
        );
    }
}

#[test]
fn guardrails_veto_cancel_hard_cap_loops_and_auto_budget() {
    let mut cancelled = report();
    cancelled.cancelled = true;
    assert!(matches!(
        deterministic_veto(&cancelled),
        Some(StepLimitDecision::Stop { .. })
    ));

    let mut hard = report();
    hard.step = 192;
    assert!(matches!(
        deterministic_veto(&hard),
        Some(StepLimitDecision::Stop { .. })
    ));

    let mut repeated = report();
    repeated.duplicate_calls = 2;
    let decision = enforce_decision(
        &repeated,
        StepLimitDecision::Continue {
            reason: "YES".to_owned(),
        },
    );
    assert!(matches!(decision, StepLimitDecision::AskUser { .. }));

    let mut alternating = report();
    alternating.alternating_calls = true;
    assert!(matches!(
        enforce_decision(
            &alternating,
            StepLimitDecision::Continue {
                reason: "YES".to_owned()
            }
        ),
        StepLimitDecision::AskUser { .. }
    ));

    let mut capped = report();
    capped.auto_continues_used = 3;
    assert!(matches!(
        enforce_decision(
            &capped,
            StepLimitDecision::Continue {
                reason: "YES".to_owned()
            }
        ),
        StepLimitDecision::AskUser { .. }
    ));
}

#[test]
fn report_derives_duplicate_failure_and_task_summaries() {
    let signatures = vec![
        "a|{}|ok".to_owned(),
        "b|{}|error".to_owned(),
        "b|{}|error".to_owned(),
        "b|{}|error".to_owned(),
        "b|{}|error".to_owned(),
    ];
    let tasks = vec![
        TaskItem::new("1", "Done", "completed"),
        TaskItem::new("2", "Open", "pending"),
    ];
    let report = build_report(
        24,
        24,
        1,
        &signatures,
        &tasks,
        "line\nbreak",
        Some(99),
        false,
        4,
    );
    assert_eq!(report.tool_calls, 5);
    assert_eq!(report.duplicate_calls, 4);
    assert_eq!(report.consecutive_failures, 4);
    assert_eq!(report.open_tasks, vec!["Open".to_owned()]);
    assert_eq!(report.last_text_excerpt, "line break");
    assert!(has_loop_or_stall_signal(&report));
    assert!(matches!(
        deterministic_veto(&report),
        Some(StepLimitDecision::AskUser { .. })
    ));
}

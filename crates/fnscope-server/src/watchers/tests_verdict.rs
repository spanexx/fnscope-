use super::super::types::{finding, WatcherVerdict, NO_PROGRESS_KEY};
use super::super::verdict::stop_unchanged_findings;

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
    let previous_with_brake = vec![
        combined.findings[0].clone(),
        finding(
            "error",
            NO_PROGRESS_KEY.to_owned(),
            "Watcher found no progress".to_owned(),
            "Earlier halt".to_owned(),
        ),
    ];
    assert_eq!(
        stop_unchanged_findings(combined, &previous_with_brake, true).verdict,
        "halt",
        "brake sentinels must not defeat a later progress comparison"
    );
}

use std::collections::HashSet;

use fnscope_store::{AssistantMessage as StoredMessage, AssistantSession};
use serde::{Deserialize, Serialize};

use crate::assistant::{self, AssistantBackend, AssistantMessage};

use super::core::*;
use super::helpers::*;
use super::runtime::*;

/// Optionally asks the configured model for a short culture summary.
///
/// The deterministic index is returned unchanged on any failure, so compaction
/// can never make an answer unavailable.
pub fn compact_culture(backend: &dyn AssistantBackend, mode: &str, deterministic: &str) -> String {
    if mode != "llm" || estimate_tokens(deterministic) <= CULTURE_TOKEN_CAP {
        return deterministic.to_owned();
    }
    let prompt = format!(
        "Summarize these session notes in at most 80 words. Keep names, decisions and errors \
         exact. Return prose only.\n\n{deterministic}"
    );
    match backend.answer(
        "You compress a local coding session's notes without inventing facts.",
        &[],
        &prompt,
        None,
    ) {
        Ok(summary) if !summary.trim().is_empty() => {
            let mut notes: CultureNotes = serde_json::from_str(deterministic).unwrap_or_default();
            notes.summary = Some(clip_chars(summary.trim(), 600));
            serialize_capped(notes)
        }
        _ => deterministic.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;

    fn stored(seq: i64, role: &str, content: &str) -> StoredMessage {
        StoredMessage {
            id: format!("am_{seq}"),
            session_id: "as_test".to_owned(),
            seq,
            role: role.to_owned(),
            content: content.to_owned(),
            status: "complete".to_owned(),
            actions_json: None,
            source_msg_id: None,
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            reply_to_seq: None,
            reply_snippet: None,
            model: None,
            usage_json: None,
            duration_ms: None,
            origin: None,
        }
    }

    fn session(focus_seq: i64, token_ceiling: i64) -> AssistantSession {
        AssistantSession {
            id: "as_test".to_owned(),
            scope_id: "/projects/demo".to_owned(),
            owner_key: fnscope_store::MAIN_SESSION_OWNER.to_owned(),
            culture_notes: String::new(),
            compaction_mode: "deterministic".to_owned(),
            token_ceiling,
            focus_seq,
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            updated_at: "2026-12-10T00:00:00Z".to_owned(),
        }
    }

    #[test]
    fn token_estimate_is_ceiling_of_quarter_chars() {
        assert_eq!(estimate_tokens(""), 0);
        assert_eq!(estimate_tokens("abcd"), 1);
        assert_eq!(estimate_tokens("abcde"), 2);
        assert_eq!(estimate_tokens("ééé"), 1);
        assert_eq!(estimate_tokens("ééééé"), 2);
    }

    #[test]
    fn layers_are_in_cache_order_and_actions_json_never_reaches_the_prompt() {
        let session = session(0, 50_000);
        let mut old = stored(1, "user", "earlier discussion about DictationSession");
        old.actions_json = Some(r#"{"secret":"ACTIONS_SENTINEL"}"#.to_owned());
        let mut recent = stored(2, "assistant", "`FnGraph` keeps the graph.");
        recent.actions_json = Some(r#"{"secret":"ACTIONS_SENTINEL"}"#.to_owned());
        let layers = build_layers(
            &session,
            &[old, recent, stored(3, "user", "current question")],
            r#"{"entities":["DictationSession"],"directives":["always test"]}"#,
            &[],
            "Scope: Demo\nSelected function: `target()`",
            &["[Memory Hint \u{b7} m1 (user): earlier discussion".to_owned()],
            Some("error: build failed"),
            "What changed in DictationSession?",
            3,
            50_000,
        );
        assert!(!layers.system.contains("fnscope-actions"));
        assert!(!layers.system.contains("session.recall"));
        let context = layers.prompt.find("Scope: Demo").expect("context");
        let hints = layers.prompt.find("Memory Hints:").expect("hints");
        let digest = layers.prompt.find("Terminal tail:").expect("digest");
        let question = layers.prompt.find("Question:").expect("question");
        assert!(context < hints && hints < digest && digest < question);
        assert_eq!(layers.history.len(), 2);
        assert_eq!(
            layers.history[0].content,
            "earlier discussion about DictationSession"
        );
        assert_eq!(layers.history[1].content, "`FnGraph` keeps the graph.");
        let all = format!(
            "{}\n{}\n{}",
            layers.system,
            layers
                .history
                .iter()
                .map(|message| message.content.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            layers.prompt
        );
        assert!(!all.contains("ACTIONS_SENTINEL"));
        assert!(!all.contains("actions_json"));
    }

    #[test]
    fn recall_slot_appends_tagged_turns_after_the_hot_window() {
        let session = session(1, 50_000);
        let messages = [
            stored(1, "user", "ancient"),
            stored(2, "assistant", "recent"),
        ];
        let again = [
            stored(1, "user", "ancient"),
            stored(2, "assistant", "recent"),
        ];
        let layers = build_layers(
            &session,
            &messages,
            "",
            &again,
            "anchor",
            &[],
            None,
            "question",
            3,
            50_000,
        );
        assert_eq!(layers.history.len(), 3);
        assert_eq!(layers.history[0].content, "recent", "hot window first");
        assert_eq!(layers.history[1].content, "[m1] user: ancient");
        assert_eq!(
            layers.history[2].content, "[m2] [inHotWindow] assistant: recent",
            "an explicitly recalled hot turn is kept and tagged"
        );
        assert_eq!(layers.stats.recall_messages, 2);
        assert_eq!(layers.stats.hot_window_messages, 1);
    }

    #[test]
    fn hot_window_stops_at_twenty_thousand_tokens_newest_first() {
        let session = session(0, 50_000);
        let mut messages = Vec::new();
        for seq in 1..=60 {
            messages.push(stored(seq, "user", &format!("{seq}:{}", "x".repeat(3_996))));
        }
        let layers = build_layers(
            &session,
            &messages,
            "",
            &[],
            "",
            &[],
            None,
            "question",
            61,
            50_000,
        );
        assert!(layers.stats.history_tokens <= HOT_WINDOW_TOKEN_CAP);
        assert!(layers.stats.hot_window_messages <= 20);
        assert!(layers
            .history
            .last()
            .is_some_and(|message| message.content.starts_with("60:")));
        assert!(layers
            .history
            .first()
            .is_some_and(|message| message.content.starts_with("41:")));
    }

    #[test]
    fn every_ceiling_is_enforced_and_the_question_is_clipped_last() {
        let session = session(0, 50_000);
        let mut messages = Vec::new();
        for seq in 1..=200 {
            messages.push(stored(seq, "user", &"y".repeat(20_000)));
        }
        let hints: Vec<String> = (1..=8)
            .map(|index| format!("[Memory Hint \u{b7} m{index} (user): {}", "h".repeat(400)))
            .collect();
        for ceiling in [16_000, 50_000, 200_000] {
            let layers = build_layers(
                &session,
                &messages,
                "",
                &[],
                &"c".repeat(40_000),
                &hints,
                Some(&"d".repeat(40_000)),
                &"q".repeat(5_000),
                201,
                ceiling,
            );
            assert!(
                layers.stats.total_tokens <= ceiling,
                "ceiling {ceiling} got {}",
                layers.stats.total_tokens
            );
            assert!(layers.prompt.contains("Question:") || layers.stats.question_clipped);
        }
    }

    #[test]
    fn focus_boundary_is_the_first_newest_turn_not_the_current_question() {
        let session = session(2, 50_000);
        let messages = [
            stored(1, "user", "old one"),
            stored(2, "assistant", "old two"),
            stored(3, "user", "new three"),
            stored(4, "user", "current four"),
        ];
        let layers = build_layers(
            &session,
            &messages,
            "",
            &[],
            "anchor",
            &[],
            None,
            "current four",
            4,
            50_000,
        );
        assert_eq!(layers.history.len(), 1);
        assert_eq!(layers.history[0].content, "new three");
        assert_eq!(layers.stats.hot_window_start, 2);
    }

    #[test]
    fn empty_sessions_build_a_valid_tail() {
        let session = session(0, 50_000);
        let layers = build_layers(
            &session,
            &[],
            "",
            &[],
            "Scope: empty",
            &[],
            None,
            "What now?",
            0,
            50_000,
        );
        assert!(layers.history.is_empty());
        assert!(layers.prompt.contains("Question: What now?"));
        assert!(layers.stats.total_tokens > 0);
    }

    #[test]
    fn raw_instrument_tool_trace_is_never_replayed_in_history() {
        let session = session(0, 50_000);
        let messages = [
            stored(1, "user", "earlier"),
            stored(
                2,
                "assistant",
                "instrument: todo_write\n{\"tasks\":[]}\nsystem: All tasks complete.",
            ),
            stored(3, "assistant", "Clean final answer."),
            stored(4, "user", "current"),
        ];
        let layers = build_layers(
            &session,
            &messages,
            "",
            &[],
            "",
            &[],
            None,
            "current",
            4,
            50_000,
        );
        assert_eq!(layers.history.len(), 2);
        assert!(layers
            .history
            .iter()
            .any(|message| message.content == "Clean final answer."));
        assert!(!layers
            .history
            .iter()
            .any(|message| message.content.contains("instrument:")));
    }

    #[test]
    fn culture_extraction_is_deterministic_and_bounded() {
        let messages: Vec<StoredMessage> = (1..=120)
            .map(|seq| {
                stored(
                    seq,
                    if seq % 2 == 0 { "assistant" } else { "user" },
                    &format!(
                        "`DictationSession` FnGraph schema User function target panic 409 \
                         never stub the API. error {seq}"
                    ),
                )
            })
            .collect();
        let json = update_culture("", &messages);
        assert!(json.chars().count() <= MAX_CULTURE_CHARS);
        let notes: CultureNotes = serde_json::from_str(&json).expect("culture JSON");
        assert!(notes
            .entities
            .iter()
            .any(|entity| entity == "DictationSession"));
        assert!(notes.entities.iter().any(|entity| entity == "FnGraph"));
        assert!(notes.entities.iter().any(|entity| entity == "User"));
        assert!(notes.entities.iter().any(|entity| entity == "target"));
        assert!(notes.errors.iter().any(|error| error == "panic"));
        assert!(notes.errors.iter().any(|error| error == "409"));
        assert!(notes
            .directives
            .iter()
            .any(|directive| directive.contains("never")));
        assert!(notes.turn_map.len() <= MAX_CULTURE_ENTRIES);
        assert_eq!(
            json,
            update_culture("", &messages),
            "same turns must produce the same index"
        );
    }

    #[test]
    fn rendered_culture_stays_inside_the_system_budget() {
        let notes = CultureNotes {
            entities: (0..80).map(|index| format!("Entity{index}")).collect(),
            errors: (0..80).map(|index| format!("error{index}")).collect(),
            directives: (0..80)
                .map(|index| format!("never do thing {index}"))
                .collect(),
            turn_map: (1..=80)
                .map(|seq| TurnNote {
                    seq,
                    summary: "a long summary ".repeat(20),
                })
                .collect(),
            summary: Some("summary ".repeat(200)),
        };
        let raw = serde_json::to_string(&notes).expect("culture JSON");
        let (rendered, trimmed) = render_culture_notes(&raw, 500);
        assert!(trimmed);
        assert!(estimate_tokens(&rendered) <= 500);
    }

    #[test]
    fn hints_are_newest_first_deduped_limited_and_never_from_the_hot_window() {
        let messages = [
            stored(1, "user", "DictationSession old decision."),
            stored(2, "assistant", "DictationSession second."),
            stored(3, "user", "DictationSession third."),
            stored(4, "user", "DictationSession fourth."),
            stored(5, "user", "DictationSession fifth."),
            stored(6, "user", "DictationSession sixth."),
            stored(7, "user", "DictationSession seventh."),
            stored(8, "user", "DictationSession in the hot window."),
        ];
        let hints = scan_memory_hints(&messages, 7, "Explain DictationSession", &[], &[], 5);
        assert_eq!(hints.len(), 5);
        assert!(hints[0].contains("m7"));
        assert!(hints[4].contains("m3"));
        assert!(hints.iter().all(|hint| !hint.contains("m8")));
        assert!(hints
            .iter()
            .all(|hint| hint.starts_with("[Memory Hint \u{b7} m")));
        assert!(hints[0].contains("m7 (user)"));
        assert!(!hints[0].contains("session.recall"));

        let limited = scan_memory_hints(&messages, 7, "DictationSession", &[], &[], 0);
        assert!(limited.is_empty());
    }

    #[test]
    fn hints_match_active_ids_and_file_paths_without_duplicate_ids() {
        let mut duplicate = stored(2, "assistant", "target is called here");
        duplicate.id = "am_duplicate".to_owned();
        let messages = [
            stored(1, "user", "DictationSession first"),
            duplicate,
            stored(2, "assistant", "target again"),
            stored(3, "user", "unrelated chatter"),
        ];
        let hints = scan_memory_hints(
            &messages,
            3,
            "anything",
            &["target".to_owned()],
            &["src/dictation.ts".to_owned()],
            5,
        );
        assert_eq!(
            hints.iter().filter(|hint| hint.contains("m2")).count(),
            1,
            "a duplicated seq must produce one hint"
        );
        assert!(hints.iter().any(|hint| hint.contains("m2")));
        assert!(!hints.iter().any(|hint| hint.contains("unrelated")));
    }
}

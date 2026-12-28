use std::collections::HashSet;

use fnscope_store::{AssistantMessage as StoredMessage, AssistantSession};
use serde::{Deserialize, Serialize};

use crate::assistant::{self, AssistantBackend, AssistantMessage};

use super::core::*;
use super::details::*;
use super::helpers::*;

/// Scans old turns for the current question, active ids and file paths.
///
/// `hot_window_start` is the highest seq that is *outside* the hot window, so
/// only `seq <= hot_window_start` can produce a hint. Newest matches win.
pub fn scan_memory_hints(
    messages: &[StoredMessage],
    hot_window_start: i64,
    question: &str,
    active_ids: &[String],
    file_paths: &[String],
    max: usize,
) -> Vec<String> {
    if max == 0 {
        return Vec::new();
    }
    let mut tokens: HashSet<String> = HashSet::new();
    for word in question.split(|character: char| !character.is_alphanumeric()) {
        if word.chars().count() >= 4 {
            tokens.insert(word.to_ascii_lowercase());
        }
    }
    let mut active: Vec<String> = Vec::new();
    for id in active_ids {
        let id = id.trim();
        if id.chars().count() >= 2 {
            tokens.insert(id.to_ascii_lowercase());
            active.push(id.to_ascii_lowercase());
        }
    }
    for path in file_paths {
        let lower = path.trim().to_ascii_lowercase();
        if lower.chars().count() >= 4 {
            tokens.insert(lower.clone());
        }
        for component in lower.split(['/', '\\', '.']) {
            if component.chars().count() >= 4 {
                tokens.insert(component.to_owned());
            }
        }
    }
    if tokens.is_empty() && active.is_empty() {
        return Vec::new();
    }

    let mut ordered: Vec<&StoredMessage> = messages
        .iter()
        .filter(|message| message.seq <= hot_window_start && !message.content.trim().is_empty())
        .collect();
    ordered.sort_by_key(|message| std::cmp::Reverse(message.seq));

    let mut seen = HashSet::new();
    let mut hints = Vec::new();
    for message in ordered {
        if !seen.insert(message.seq) {
            continue;
        }
        let lower = message.content.to_ascii_lowercase();
        let matched = tokens.iter().any(|token| lower.contains(token))
            || active.iter().any(|id| lower.contains(id));
        if !matched {
            continue;
        }
        let label = if message.role == "assistant" {
            "assistant"
        } else {
            "user"
        };
        let preview = first_sentence(&message.content, MAX_HINT_CHARS);
        let preview = preview.trim_end_matches('.').trim();
        hints.push(format!(
            "[Memory Hint \u{b7} m{} ({label}): {preview}.]",
            message.seq
        ));
        if hints.len() >= max {
            break;
        }
    }
    hints
}

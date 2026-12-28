use std::collections::HashSet;

use fnscope_store::{AssistantMessage as StoredMessage, AssistantSession};
use serde::{Deserialize, Serialize};

use crate::assistant::{self, AssistantBackend, AssistantMessage};

use super::core::*;
use super::details::*;
use super::runtime::*;

/// Renders one prompt tail in the documented order.
pub(super) fn compose_prompt(
    context: &str,
    hints: &[String],
    terminal_digest: Option<&str>,
    question: &str,
) -> String {
    let mut out = String::with_capacity(context.len() + 1_024);
    if !context.is_empty() {
        out.push_str(context);
        if !out.ends_with('\n') {
            out.push('\n');
        }
    }
    if !hints.is_empty() {
        out.push_str("Memory Hints:\n");
        for hint in hints {
            out.push_str(hint);
            out.push('\n');
        }
    }
    if let Some(digest) = terminal_digest.filter(|digest| !digest.is_empty()) {
        out.push_str("Terminal tail:\n");
        out.push_str(digest);
        if !digest.ends_with('\n') {
            out.push('\n');
        }
    }
    out.push_str("Question: ");
    out.push_str(question);
    out.push('\n');
    out
}

/// Sums the history layer without counting role labels or JSON boundaries.
pub(super) fn history_tokens(history: &[AssistantMessage]) -> usize {
    history
        .iter()
        .map(|message| estimate_tokens(&message.content))
        .sum()
}

/// Clips a string to a character budget with a visible marker.
pub(super) fn clip_chars(value: &str, limit: usize) -> String {
    let mut out: String = value.chars().take(limit).collect();
    if value.chars().count() > limit {
        out.push('\u{2026}');
    }
    out
}

/// Renders culture JSON into the system prompt, keeping the newest entries.
pub fn render_culture_notes(raw: &str, max_tokens: usize) -> (String, bool) {
    let mut notes: CultureNotes = serde_json::from_str(raw).unwrap_or_default();
    if notes.summary.is_none()
        && notes.entities.is_empty()
        && notes.errors.is_empty()
        && notes.directives.is_empty()
        && notes.turn_map.is_empty()
    {
        return (String::new(), false);
    }
    let mut trimmed = false;
    let mut omitted = 0usize;
    loop {
        let mut text = render_culture(&notes);
        if omitted > 0 {
            text.push_str(&format!(
                "\n- …{omitted} older culture entry/entries omitted"
            ));
        }
        if estimate_tokens(&text) <= max_tokens {
            return (text, trimmed);
        }
        if !notes.turn_map.is_empty() {
            notes.turn_map.remove(0);
        } else if !notes.entities.is_empty() {
            notes.entities.remove(0);
        } else if !notes.errors.is_empty() {
            notes.errors.remove(0);
        } else if !notes.directives.is_empty() {
            notes.directives.remove(0);
        } else if let Some(summary) = notes.summary.take() {
            notes.summary = Some(clip_chars(&summary, max_tokens.saturating_mul(2).max(1)));
        } else {
            return (clip_chars(&text, max_tokens.saturating_mul(4)), true);
        }
        omitted += 1;
        trimmed = true;
    }
}

/// Formats parsed culture notes as compact readable lines.
pub(super) fn render_culture(notes: &CultureNotes) -> String {
    let mut out = String::from("Session memory:");
    if let Some(summary) = notes
        .summary
        .as_deref()
        .filter(|summary| !summary.is_empty())
    {
        out.push_str("\nSummary: ");
        out.push_str(summary);
    }
    if !notes.entities.is_empty() {
        out.push_str("\nEntities: ");
        out.push_str(&notes.entities.join(", "));
    }
    if !notes.errors.is_empty() {
        out.push_str("\nErrors: ");
        out.push_str(&notes.errors.join(", "));
    }
    if !notes.directives.is_empty() {
        out.push_str("\nDirectives:");
        for directive in &notes.directives {
            out.push_str("\n- ");
            out.push_str(directive);
        }
    }
    if !notes.turn_map.is_empty() {
        out.push_str("\nTurns:");
        for note in notes.turn_map.iter().rev().take(MAX_RENDERED_TURNS) {
            out.push_str(&format!("\n- m{}: {}", note.seq, note.summary));
        }
        let omitted = notes.turn_map.len().saturating_sub(MAX_RENDERED_TURNS);
        if omitted > 0 {
            out.push_str(&format!("\n- …{omitted} older turn(s) omitted"));
        }
    }
    out
}

/// Extracts deterministic culture entries from the supplied turns and merges them.
pub fn update_culture(previous: &str, messages: &[StoredMessage]) -> String {
    let mut notes: CultureNotes = serde_json::from_str(previous).unwrap_or_default();
    let summary = notes.summary.take();
    for message in messages {
        let content = message.content.trim();
        if content.is_empty() {
            continue;
        }
        for entity in extract_identifiers(content) {
            push_unique(&mut notes.entities, entity);
        }
        for error in extract_errors(content) {
            push_unique(&mut notes.errors, error);
        }
        if let Some(directive) = extract_directive(content) {
            push_unique(&mut notes.directives, directive);
        }
        let note = TurnNote {
            seq: message.seq,
            summary: first_sentence(content, MAX_TURN_SUMMARY_CHARS),
        };
        notes
            .turn_map
            .retain(|existing| existing.seq != message.seq);
        notes.turn_map.push(note);
    }
    notes.summary = summary;
    cap_culture(&mut notes);
    serialize_capped(notes)
}

/// Adds one entry unless the same case-insensitive value is already present.
pub(super) fn push_unique(list: &mut Vec<String>, value: String) {
    if value.trim().is_empty() {
        return;
    }
    if list
        .iter()
        .any(|existing| existing.eq_ignore_ascii_case(&value))
    {
        return;
    }
    list.push(value);
}

/// Keeps the newest entries in every culture list.
pub(super) fn cap_culture(notes: &mut CultureNotes) {
    for list in [
        &mut notes.entities,
        &mut notes.errors,
        &mut notes.directives,
    ] {
        if list.len() > MAX_CULTURE_ENTRIES {
            list.drain(0..list.len() - MAX_CULTURE_ENTRIES);
        }
    }
    if notes.turn_map.len() > MAX_CULTURE_ENTRIES {
        notes
            .turn_map
            .drain(0..notes.turn_map.len() - MAX_CULTURE_ENTRIES);
    }
}

/// Serializes culture notes without ever exceeding the documented character cap.
pub(super) fn serialize_capped(mut notes: CultureNotes) -> String {
    loop {
        let Ok(json) = serde_json::to_string(&notes) else {
            return "{}".to_owned();
        };
        if json.chars().count() <= MAX_CULTURE_CHARS {
            return json;
        }
        if !notes.turn_map.is_empty() {
            notes.turn_map.remove(0);
        } else if !notes.entities.is_empty() {
            notes.entities.remove(0);
        } else if !notes.errors.is_empty() {
            notes.errors.remove(0);
        } else if !notes.directives.is_empty() {
            notes.directives.remove(0);
        } else if let Some(summary) = notes.summary.take() {
            notes.summary = Some(clip_chars(&summary, MAX_CULTURE_CHARS.saturating_sub(128)));
        } else {
            return "{}".to_owned();
        }
    }
}

/// Extracts backtick, CamelCase and schema/draft/function/file/path identifiers.
pub(super) fn extract_identifiers(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = text.char_indices();
    while let Some((_, character)) = chars.next() {
        if character != '`' {
            continue;
        }
        let start = chars.clone().next().map(|(index, _)| index);
        let Some(start) = start else {
            break;
        };
        let mut end = None;
        for (index, next) in chars.by_ref() {
            if next == '`' {
                end = Some(index);
                break;
            }
        }
        let Some(end) = end else {
            break;
        };
        let token = text[start..end].trim();
        if !token.is_empty()
            && token.chars().count() <= 80
            && !token.contains('\n')
            && token.chars().any(|character| character.is_alphanumeric())
        {
            push_unique(&mut out, token.to_owned());
        }
    }

    let words: Vec<&str> = text
        .split_whitespace()
        .map(|word| word.trim_matches(|character: char| "`'\"()[]{}.,;:!?".contains(character)))
        .filter(|word| !word.is_empty())
        .collect();
    for word in &words {
        if looks_like_identifier(word) {
            push_unique(&mut out, (*word).to_owned());
        }
    }
    for (index, word) in words.iter().enumerate() {
        let marker = word
            .trim_matches(|character: char| !character.is_alphanumeric())
            .to_ascii_lowercase();
        if !matches!(
            marker.as_str(),
            "schema" | "draft" | "function" | "file" | "path"
        ) {
            continue;
        }
        if let Some(next) = words.get(index + 1) {
            let token = next.trim_matches(|character: char| {
                !character.is_alphanumeric()
                    && character != '_'
                    && character != '/'
                    && character != '.'
            });
            if token.chars().count() >= 2
                && token.chars().any(|character| character.is_alphanumeric())
            {
                push_unique(&mut out, token.to_owned());
            }
        }
    }
    out
}

/// True for identifiers with CamelCase shape rather than ordinary prose words.
pub(super) fn looks_like_identifier(word: &str) -> bool {
    let length = word.chars().count();
    if !(3..=80).contains(&length) {
        return false;
    }
    if !word.chars().all(|character| {
        character.is_alphanumeric() || matches!(character, '_' | '.' | '/' | '-' | ':')
    }) {
        return false;
    }
    if !word.chars().any(|character| character.is_ascii_lowercase()) {
        return false;
    }
    let uppercase = word
        .chars()
        .filter(|character| character.is_ascii_uppercase())
        .count();
    uppercase >= 2
        || (word
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_lowercase())
            && uppercase == 1)
}

/// Extracts error codes and status phrases from one turn.
pub(super) fn extract_errors(text: &str) -> Vec<String> {
    let lower = text.to_ascii_lowercase();
    ["panic", "error", "failed", "409", "nil"]
        .into_iter()
        .filter(|marker| lower.contains(marker))
        .map(str::to_owned)
        .collect()
}

/// Extracts one directive sentence when the turn states a convention.
pub(super) fn extract_directive(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let directive = ["always", "never", "don't", "dont", "must", "instead"]
        .into_iter()
        .any(|marker| lower.contains(marker));
    directive.then(|| first_sentence(text, MAX_DIRECTIVE_CHARS))
}

/// Returns the first sentence (or a bounded prefix) flattened onto one line.
pub(super) fn first_sentence(text: &str, limit: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<char> = flat.chars().collect();
    let mut cut = chars.len().min(limit);
    for (index, character) in chars.iter().enumerate() {
        if matches!(character, '.' | '!' | '?')
            && chars.get(index + 1).is_none_or(|next| next.is_whitespace())
        {
            cut = cut.min(index + 1);
            break;
        }
    }
    chars[..cut].iter().collect::<String>().trim().to_owned()
}

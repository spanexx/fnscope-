//! Question normalization and legacy prompt-tail composition for assistant requests.

use crate::assistant_helpers::clip_text;

use super::MAX_QUESTION_CHARS;

/// Trims a question and returns a readable error when it is empty.
pub fn normalize_question(question: &str) -> Result<String, String> {
    let trimmed = question.trim();
    if trimmed.is_empty() {
        return Err("question must not be empty".to_owned());
    }
    let length = trimmed.chars().count();
    if length > MAX_QUESTION_CHARS {
        return Err(format!(
            "question is too long ({length} characters; limit {MAX_QUESTION_CHARS})"
        ));
    }
    Ok(trimmed.to_owned())
}

/// Legacy helper joining hidden focus/context blocks with the typed question.
/// The unified assembler owns prompt order now; only the typed question is archived.
pub fn compose_tail_question(
    question: &str,
    focus: Option<&str>,
    active_context: Option<&str>,
) -> String {
    let mut parts: Vec<String> = Vec::with_capacity(3);
    for block in [focus, active_context] {
        if let Some(text) = block.map(str::trim).filter(|text| !text.is_empty()) {
            parts.push(clip_text(text, MAX_QUESTION_CHARS + 1));
        }
    }
    let typed = question.trim();
    if !typed.is_empty() {
        parts.push(typed.to_owned());
    }
    parts.join("\n\n")
}

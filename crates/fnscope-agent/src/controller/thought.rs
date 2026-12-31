//! Thought-completion helper kept beside the loop as its own tiny module.

/// Picks the complete reasoning for one step without collapsing whitespace.
///
/// Provider reasoning wins when present; otherwise the streamed fragments are
/// kept verbatim so a non-streaming or prose-only reply still persists its full text.
pub(super) fn complete_thought(
    reasoning: Option<&str>,
    streamed: &str,
    text: &str,
    fallback: &str,
) -> String {
    reasoning
        .filter(|value| !value.trim().is_empty())
        .map(str::to_owned)
        .or_else(|| (!streamed.trim().is_empty()).then(|| streamed.to_owned()))
        .or_else(|| (!text.trim().is_empty()).then(|| text.to_owned()))
        .unwrap_or_else(|| fallback.to_owned())
}

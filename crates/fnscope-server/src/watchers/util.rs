//! Small text-bounding helpers shared by watcher verdicts and prompts.

/// Bounds text without splitting a UTF-8 scalar.
pub(super) fn clip_chars(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(limit).collect();
    out.push('…');
    out
}

/// Bounds text while keeping both the opening and the conclusion.
pub(super) fn clip_excerpt(text: &str, limit: usize) -> String {
    let count = text.chars().count();
    if count <= limit {
        return text.to_owned();
    }
    const MARKER: &str = "\n...\n";
    let budget = limit.saturating_sub(MARKER.chars().count());
    let head = budget / 2;
    let tail = budget - head;
    let start: String = text.chars().take(head).collect();
    let end: String = text.chars().skip(count - tail).collect();
    format!("{start}{MARKER}{end}")
}

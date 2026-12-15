//! ANSI-aware text capture for terminal digests and tails.
//!
//! Raw PTY bytes are streamed to xterm.js unchanged. The model only ever sees
//! this stripped, line-oriented view, so escape sequences cannot waste tokens.

/// Most bytes retained per session for digests, tails and spill capture.
const MAX_BYTES: usize = 1024 * 1024;
/// Most lines returned by `lines`.
const MAX_LINES: usize = 5_000;
/// Digest hard cap, in characters.
pub const MAX_DIGEST_CHARS: usize = 1_200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Normal,
    Esc,
    Csi,
    Osc,
    OscEsc,
    Str,
    StrEsc,
    SkipOne,
}

/// Removes CSI/OSC/other ANSI escapes from a byte stream.
pub fn strip_ansi(bytes: &[u8]) -> String {
    let mut out = Vec::with_capacity(bytes.len());
    let mut state = State::Normal;
    for &byte in bytes {
        match state {
            State::Normal => {
                if byte == 0x1b {
                    state = State::Esc;
                } else {
                    out.push(byte);
                }
            }
            State::Esc => match byte {
                b'[' => state = State::Csi,
                b']' => state = State::Osc,
                b'P' | b'^' | b'_' => state = State::Str,
                b'(' | b')' | b'#' => state = State::SkipOne,
                _ => state = State::Normal,
            },
            State::Csi => {
                if (0x40..=0x7e).contains(&byte) {
                    state = State::Normal;
                }
            }
            State::Osc => match byte {
                0x07 => state = State::Normal,
                0x1b => state = State::OscEsc,
                _ => {}
            },
            State::OscEsc => {
                state = if byte == b'\\' {
                    State::Normal
                } else {
                    State::Osc
                };
            }
            State::Str => match byte {
                0x07 => state = State::Normal,
                0x1b => state = State::StrEsc,
                _ => {}
            },
            State::StrEsc => {
                state = if byte == b'\\' {
                    State::Normal
                } else {
                    State::Str
                };
            }
            State::SkipOne => state = State::Normal,
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Splits cleaned text into lines, applying carriage-return redraws and
/// backspaces so spinner frames do not stack up in the digest.
pub fn clean_lines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for raw in text.split('\n') {
        // The final CR of a CRLF is a line ending, not a redraw; pick the last
        // non-empty segment so `prompt\r\n` keeps its text while `a\rb\rc`
        // still keeps only the spinner's newest frame.
        let segment = raw
            .rsplit('\r')
            .find(|segment| !segment.is_empty())
            .unwrap_or("");
        let mut line = String::new();
        for character in segment.chars() {
            match character {
                '\u{8}' => {
                    line.pop();
                }
                character if character.is_control() && character != '\t' => {}
                character => line.push(character),
            }
        }
        lines.push(line.trim_end().to_owned());
    }
    while lines.last().is_some_and(|line| line.is_empty()) {
        lines.pop();
    }
    lines
}

/// Rolling ANSI-stripped capture for one session.
#[derive(Default)]
pub struct AnsiBuffer {
    raw: Vec<u8>,
}

impl AnsiBuffer {
    /// Appends raw bytes and drops the oldest data past the cap.
    pub fn push(&mut self, bytes: &[u8]) {
        self.raw.extend_from_slice(bytes);
        if self.raw.len() > MAX_BYTES {
            let excess = self.raw.len() - MAX_BYTES;
            self.raw.drain(0..excess);
        }
    }

    /// Complete cleaned text currently retained.
    pub fn text(&self) -> String {
        strip_ansi(&self.raw)
    }

    /// Cleaned lines, capped to the newest 5,000.
    pub fn lines(&self) -> Vec<String> {
        let mut lines = clean_lines(&self.text());
        if lines.len() > MAX_LINES {
            lines.drain(0..lines.len() - MAX_LINES);
        }
        lines
    }

    /// Full cleaned retained output for `terminal.run`, without the digest character cap.
    pub fn output(&self) -> String {
        self.lines().join("\n")
    }

    /// Newest `count` lines, hard-capped at 1,200 characters for prompt digests.
    pub fn tail(&self, count: usize) -> String {
        let lines = self.lines();
        let start = lines.len().saturating_sub(count);
        cap_chars(lines[start..].join("\n"), MAX_DIGEST_CHARS)
    }

    /// Digest rules: five lines on success, twenty-five on failure.
    pub fn digest(&self, command: &str, code: i32, duration_ms: u64) -> String {
        let lines = self.lines();
        let take = if code == 0 { 5 } else { 25 };
        let start = lines.len().saturating_sub(take);
        let body = lines[start..].join("\n");
        let header = format!("{command} \u{b7} exit {code} \u{b7} {duration_ms} ms");
        let header_len = header.chars().count();
        if body.trim().is_empty() || header_len + 1 >= MAX_DIGEST_CHARS {
            return cap_chars(header, MAX_DIGEST_CHARS);
        }
        // Keep the newest body text: the failing line, not the oldest preamble,
        // must survive the character cap.
        let budget = MAX_DIGEST_CHARS - header_len - 1;
        format!("{header}\n{}", cap_newest_chars(&body, budget))
    }
}

/// Truncates a string to a character cap with a trailing ellipsis.
fn cap_chars(text: String, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text;
    }
    let mut out: String = text.chars().take(limit.saturating_sub(1)).collect();
    out.push('\u{2026}');
    out
}

/// Keeps the newest `limit` characters, marking the earlier cut with an ellipsis.
fn cap_newest_chars(text: &str, limit: usize) -> String {
    let count = text.chars().count();
    if count <= limit {
        return text.to_owned();
    }
    if limit == 0 {
        return String::new();
    }
    let skip = count - (limit - 1);
    let mut out = String::with_capacity(limit);
    out.push('\u{2026}');
    out.extend(text.chars().skip(skip));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_csi_osc_and_charset_escapes() {
        let raw = b"\x1b[31mred\x1b[0m \x1b]0;title\x07ok \x1b(Bplain";
        assert_eq!(strip_ansi(raw), "red ok plain");
    }

    #[test]
    fn carriage_return_keeps_only_the_last_spinner_frame() {
        let raw = "working 1\rworking 2\rworking 3\n";
        let lines = clean_lines(&strip_ansi(raw.as_bytes()));
        assert_eq!(lines, vec!["working 3"]);
    }

    #[test]
    fn crlf_line_endings_keep_their_text() {
        let raw = "prompt\r\nworking 1\rworking 2\rworking 3\r\n";
        let lines = clean_lines(&strip_ansi(raw.as_bytes()));
        assert_eq!(lines, vec!["prompt", "working 3"]);
    }

    #[test]
    fn backspaces_remove_the_previous_character() {
        let lines = clean_lines("abc\u{8}\u{8}def");
        assert_eq!(lines, vec!["adef"]);
    }

    #[test]
    fn digest_takes_five_lines_on_success() {
        let mut buffer = AnsiBuffer::default();
        for index in 0..10 {
            buffer.push(format!("line {index}\n").as_bytes());
        }
        let digest = buffer.digest("cargo test", 0, 42);
        assert!(digest.starts_with("cargo test \u{b7} exit 0 \u{b7} 42 ms\n"));
        assert!(digest.contains("line 9"));
        assert!(!digest.contains("line 4"));
    }

    #[test]
    fn digest_takes_twenty_five_lines_on_failure_and_caps_chars() {
        let mut buffer = AnsiBuffer::default();
        for index in 0..80 {
            buffer.push(format!("line {index} {}\n", "x".repeat(60)).as_bytes());
        }
        let digest = buffer.digest("test", 101, 5);
        assert!(digest.chars().count() <= MAX_DIGEST_CHARS);
        assert!(digest.starts_with("test \u{b7} exit 101 \u{b7} 5 ms\n"));
        assert!(digest.contains("line 79"), "newest line missing: {digest}");
        assert!(
            !digest.contains("line 55"),
            "the cap kept the oldest body line: {digest}"
        );
        assert!(digest.ends_with(&"x".repeat(60)));
    }

    #[test]
    fn the_rolling_buffer_drops_old_bytes() {
        let mut buffer = AnsiBuffer::default();
        buffer.push(&vec![b'a'; MAX_BYTES + 100]);
        assert!(buffer.raw.len() <= MAX_BYTES);
    }

    #[test]
    fn full_output_exceeds_the_compact_digest_cap_while_digest_stays_compact() {
        let mut buffer = AnsiBuffer::default();
        for index in 0..300 {
            buffer.push(format!("line {index:03} {}\n", "z".repeat(80)).as_bytes());
        }
        let output = buffer.output();
        assert!(output.chars().count() > MAX_DIGEST_CHARS * 10);
        assert!(output.contains("line 299"));
        assert!(output.contains("line 000"));
        assert!(buffer.tail(400).chars().count() <= MAX_DIGEST_CHARS);
        let digest = buffer.digest("noisy", 0, 12);
        assert!(digest.chars().count() <= MAX_DIGEST_CHARS);
    }
}

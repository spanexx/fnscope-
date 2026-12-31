//! Lexical scanner and declaration hoister for persistent REPL cells.

/// Nesting tracked inside one JavaScript code frame (top level or `${...}`).
#[derive(Default, Clone, Copy)]
struct Frame {
    brace: i32,
    paren: i32,
    bracket: i32,
    template_expr: bool,
}

/// Lexical mode carried across lines so literals and comments are opaque.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Code,
    Single,
    Double,
    Template,
    LineComment,
    BlockComment,
    Regex { class: bool },
}

/// Lightweight JavaScript scanner: tracks strings, templates, comments, regexes.
struct Scanner {
    frames: Vec<Frame>,
    mode: Mode,
    regex_allowed: bool,
}

impl Scanner {
    fn new() -> Self {
        Self {
            frames: vec![Frame::default()],
            mode: Mode::Code,
            regex_allowed: true,
        }
    }

    /// True when the next line starts at real top-level code, not inside a literal.
    fn is_top_level(&self) -> bool {
        if !matches!(self.mode, Mode::Code) || self.frames.len() != 1 {
            return false;
        }
        let frame = self.frames[0];
        frame.brace == 0 && frame.paren == 0 && frame.bracket == 0
    }

    fn frame(&mut self) -> &mut Frame {
        self.frames
            .last_mut()
            .expect("the top-level code frame always exists")
    }

    fn enter_template_expr(&mut self) {
        self.frames.push(Frame {
            template_expr: true,
            ..Frame::default()
        });
        self.mode = Mode::Code;
        self.regex_allowed = true;
    }

    fn scan(&mut self, text: &str) {
        let bytes = text.as_bytes();
        let mut index = 0usize;
        while index < bytes.len() {
            let byte = bytes[index];
            match self.mode {
                Mode::LineComment => {
                    if byte == b'\n' {
                        self.mode = Mode::Code;
                    }
                    index += 1;
                }
                Mode::BlockComment => {
                    if byte == b'*' && bytes.get(index + 1) == Some(&b'/') {
                        self.mode = Mode::Code;
                        index += 2;
                    } else {
                        index += 1;
                    }
                }
                Mode::Single | Mode::Double => {
                    let quote = if matches!(self.mode, Mode::Single) {
                        b'\''
                    } else {
                        b'"'
                    };
                    if byte == b'\\' {
                        index += 2;
                        continue;
                    }
                    if byte == quote {
                        self.mode = Mode::Code;
                        self.regex_allowed = false;
                    } else if byte == b'\n' || byte == b'\r' {
                        // Unterminated strings cannot span raw newlines; resync.
                        self.mode = Mode::Code;
                        self.regex_allowed = false;
                    }
                    index += 1;
                }
                Mode::Template => {
                    if byte == b'\\' {
                        index += 2;
                        continue;
                    }
                    if byte == b'`' {
                        self.mode = Mode::Code;
                        self.regex_allowed = false;
                    } else if byte == b'$' && bytes.get(index + 1) == Some(&b'{') {
                        self.enter_template_expr();
                        index += 2;
                        continue;
                    }
                    index += 1;
                }
                Mode::Regex { class } => {
                    if byte == b'\\' {
                        index += 2;
                        continue;
                    }
                    if byte == b'\n' || byte == b'\r' {
                        self.mode = Mode::Code;
                        self.regex_allowed = true;
                    } else if byte == b'[' && !class {
                        self.mode = Mode::Regex { class: true };
                    } else if byte == b']' && class {
                        self.mode = Mode::Regex { class: false };
                    } else if byte == b'/' && !class {
                        self.mode = Mode::Code;
                        self.regex_allowed = false;
                    }
                    index += 1;
                }
                Mode::Code => {
                    if byte.is_ascii_whitespace() {
                        index += 1;
                    } else if byte == b'/' {
                        match bytes.get(index + 1) {
                            Some(b'/') => {
                                self.mode = Mode::LineComment;
                                index += 2;
                            }
                            Some(b'*') => {
                                self.mode = Mode::BlockComment;
                                index += 2;
                            }
                            _ if self.regex_allowed => {
                                self.mode = Mode::Regex { class: false };
                                index += 1;
                            }
                            _ => {
                                self.regex_allowed = true;
                                index += 1;
                            }
                        }
                    } else if byte == b'\'' {
                        self.mode = Mode::Single;
                        index += 1;
                    } else if byte == b'"' {
                        self.mode = Mode::Double;
                        index += 1;
                    } else if byte == b'`' {
                        self.mode = Mode::Template;
                        index += 1;
                    } else if byte == b'{' {
                        self.frame().brace += 1;
                        self.regex_allowed = true;
                        index += 1;
                    } else if byte == b'}' {
                        let frame_count = self.frames.len();
                        let close_template = {
                            let frame = self.frame();
                            if frame.brace > 0 {
                                frame.brace -= 1;
                                false
                            } else {
                                frame_count > 1 && frame.template_expr
                            }
                        };
                        if close_template {
                            self.frames.pop();
                            self.mode = Mode::Template;
                        }
                        self.regex_allowed = false;
                        index += 1;
                    } else if byte == b'(' {
                        self.frame().paren += 1;
                        self.regex_allowed = true;
                        index += 1;
                    } else if byte == b')' {
                        let frame = self.frame();
                        frame.paren = (frame.paren - 1).max(0);
                        self.regex_allowed = false;
                        index += 1;
                    } else if byte == b'[' {
                        self.frame().bracket += 1;
                        self.regex_allowed = true;
                        index += 1;
                    } else if byte == b']' {
                        let frame = self.frame();
                        frame.bracket = (frame.bracket - 1).max(0);
                        self.regex_allowed = false;
                        index += 1;
                    } else if matches!(byte, b'+' | b'-') && bytes.get(index + 1) == Some(&byte) {
                        // Postfix/prefix `++`/`--` ends an expression operand.
                        self.regex_allowed = false;
                        index += 2;
                    } else if byte.is_ascii_digit() {
                        self.regex_allowed = false;
                        index += 1;
                    } else if is_ident_start(byte) {
                        let start = index;
                        index += 1;
                        while index < bytes.len() && is_ident_part(bytes[index]) {
                            index += 1;
                        }
                        let word = &text[start..index];
                        self.regex_allowed = matches!(
                            word,
                            "return"
                                | "throw"
                                | "case"
                                | "delete"
                                | "void"
                                | "typeof"
                                | "instanceof"
                                | "in"
                                | "of"
                                | "new"
                                | "else"
                                | "do"
                                | "yield"
                                | "await"
                        );
                    } else {
                        self.regex_allowed = !matches!(byte, b'.');
                        index += 1;
                    }
                }
            }
        }
    }
}

fn is_ident_start(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte == b'_' || byte == b'$' || byte >= 0x80
}

fn is_ident_part(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$' || byte >= 0x80
}

/// Hoists top-level `const`/`let`/`var`/function/class declarations onto globalThis
/// so later cells see the same helper names; literals and comments are untouched.
pub(crate) fn rewrite_declarations(code: &str) -> String {
    let mut scanner = Scanner::new();
    let mut out = String::with_capacity(code.len() + 64);
    for line in code.split_inclusive('\n') {
        let trimmed = line.trim_start();
        let indent_len = line.len() - trimmed.len();
        let indent = &line[..indent_len];
        let body = trimmed.trim_end_matches(['\r', '\n']);
        let newline = &trimmed[body.len()..];
        let rewritten = if scanner.is_top_level() {
            rewrite_top_level(body)
        } else {
            body.to_owned()
        };
        out.push_str(indent);
        out.push_str(&rewritten);
        out.push_str(newline);
        scanner.scan(line);
    }
    out
}

fn rewrite_top_level(body: &str) -> String {
    for keyword in ["const ", "let ", "var "] {
        if let Some(rest) = body.strip_prefix(keyword) {
            if let Some((name, tail)) = split_identifier(rest) {
                let after = tail.trim_start();
                if after.starts_with('=') || after.starts_with(':') {
                    return format!(
                        "globalThis.{name} = {}",
                        after.trim_start_matches('=').trim_start()
                    );
                }
            }
        }
    }
    for prefix in ["async function ", "function ", "class "] {
        if let Some(rest) = body.strip_prefix(prefix) {
            if let Some((name, tail)) = split_identifier(rest) {
                return match prefix {
                    "async function " => format!("globalThis.{name} = async function {name}{tail}"),
                    "function " => format!("globalThis.{name} = function {name}{tail}"),
                    _ => format!("globalThis.{name} = class {name}{tail}"),
                };
            }
        }
    }
    body.to_owned()
}

fn split_identifier(rest: &str) -> Option<(&str, &str)> {
    let mut end = 0;
    for (index, ch) in rest.char_indices() {
        if ch.is_alphanumeric() || ch == '_' || ch == '$' {
            end = index + ch.len_utf8();
        } else {
            break;
        }
    }
    if end == 0 {
        return None;
    }
    Some((&rest[..end], &rest[end..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_level_declarations_are_hoisted_but_block_locals_are_not() {
        let source =
            "const token = 41;\nfunction double(x) {\n  const inner = x * 2;\n  return inner;\n}\n";
        let rewritten = rewrite_declarations(source);
        assert!(rewritten.starts_with("globalThis.token = 41;"));
        assert!(rewritten.contains("globalThis.double = function double(x) {"));
        assert!(rewritten.contains("  const inner = x * 2;"));
    }

    #[test]
    fn template_contents_are_byte_identical_after_rewrite() {
        let inner = "line one\nconst inner = 1;\nfunction fake() {\n  let y = 2;\n  return y;\n}\n";
        let source = format!("const content = `{inner}`;\nfunction real() {{ return content; }}\n");
        let rewritten = rewrite_declarations(&source);
        assert!(rewritten.starts_with("globalThis.content = `"));
        assert!(
            rewritten.contains(&format!("`{inner}`")),
            "template bytes changed:\n{rewritten}"
        );
        assert!(rewritten.contains("globalThis.real = function real()"));
        assert!(!rewritten.contains("globalThis.inner"));
        assert!(!rewritten.contains("globalThis.fake"));
    }

    #[test]
    fn nested_template_comments_and_regex_do_not_corrupt_depth() {
        let source = concat!(
            "const nested = `a ${JSON.stringify({ b: `const inTemplate = 1;` })} const tail = 2`;\n",
            "/* const hidden = 1;\nfunction alsoHidden() {} */\n",
            "const pattern = /const x = {/;\n",
            "// const commentOnly = 1;\n",
            "const after = 3;\n",
        );
        let rewritten = rewrite_declarations(source);
        assert!(rewritten.contains("`const inTemplate = 1;`"));
        assert!(rewritten.contains("/* const hidden = 1;\nfunction alsoHidden() {} */"));
        assert!(rewritten.contains("const pattern = /const x = {/;"));
        assert!(!rewritten.contains("globalThis.hidden"));
        assert!(!rewritten.contains("globalThis.alsoHidden"));
        assert!(!rewritten.contains("globalThis.commentOnly"));
        assert!(rewritten.contains("globalThis.pattern = /const x = {/;"));
        assert!(rewritten.contains("globalThis.after = 3;"));
    }
}

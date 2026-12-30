//! Makes text safe to show in a terminal.
//!
//! Text from the model (or from files and commands it read) could contain
//! control characters or invisible Unicode that hide or fake what the user
//! sees, for example a fake approval question. These helpers write such
//! characters as visible escapes like `\u{1b}`.

/// Text for one line, e.g. a command shown for approval:
/// every hidden character is escaped, new lines too.
pub fn one_line(text: &str) -> String {
    escape(text, false)
}

/// Text that may span several lines, e.g. the model's answer:
/// new lines and tabs are kept, every other hidden character is escaped.
pub fn printable(text: &str) -> String {
    escape(text, true)
}

fn escape(text: &str, keep_lines: bool) -> String {
    let mut out = String::new();
    for c in text.chars() {
        let keep = keep_lines && (c == '\n' || c == '\t');
        if is_hidden(c) && !keep {
            out.extend(c.escape_unicode());
        } else {
            out.push(c);
        }
    }
    out
}

/// Control characters, plus Unicode that is invisible or reorders text:
/// zero-width characters and bidi controls.
fn is_hidden(c: char) -> bool {
    c.is_control()
        || ('\u{200B}'..='\u{200F}').contains(&c)
        || ('\u{202A}'..='\u{202E}').contains(&c)
        || ('\u{2066}'..='\u{2069}').contains(&c)
        || c == '\u{FEFF}'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_line_escapes_everything_hidden() {
        assert_eq!(one_line("ls\rrm\n"), "ls\\u{d}rm\\u{a}");
        assert_eq!(one_line("a\u{202E}b"), "a\\u{202e}b");
    }

    #[test]
    fn printable_keeps_new_lines_but_not_escape_codes() {
        let text = printable("Hi\nthere\t!\x1b[8m\r");

        assert_eq!(text, "Hi\nthere\t!\\u{1b}[8m\\u{d}");
    }

    #[test]
    fn normal_text_is_unchanged() {
        assert_eq!(printable("Hello, wörld! 42"), "Hello, wörld! 42");
    }
}

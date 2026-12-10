//! What one line hands the next: [`LineState`], and the scanners the tokenizers use to carry a
//! construct across a line break.
//!
//! A tokenizer starts each line with [`resume`], which finishes a comment or string left open
//! by the line above (colouring up to its close, or the whole line while it stays open), and
//! opens new ones with [`open_comment`] and [`open_string`], which say whether the construct
//! closed on this line or is still open at its end. The state is self-describing (it holds
//! the delimiters it waits for), so `resume` needs no language table. Markdown's fenced code
//! is the one state a tokenizer handles itself (`markup.rs`).

use super::{char_end, Spans, TokenKind};

/// The state a line ends in, which the next line starts in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LineState {
    /// Ordinary text.
    #[default]
    Code,
    /// Inside a block comment that `close` ends. `nested` comments (Rust) count each `open`
    /// inside, and `depth` is how many are open; otherwise `depth` is 1.
    Comment {
        open: &'static str,
        close: &'static str,
        nested: bool,
        depth: u32,
    },
    /// Inside a string (or CDATA section) that `close` ends; `escapes` makes a backslash skip
    /// the next char.
    String { close: &'static str, escapes: bool },
    /// Inside a Markdown fenced code block opened by `len` of `fence` (`` ` `` or `~`).
    Fence { fence: u8, len: usize },
}

/// The closing delimiter of a Rust raw string with 0, 1, … hashes. Raw strings with more
/// hashes than this close at the longest delimiter here (no real code has that many).
pub(crate) const RAW_CLOSES: [&str; 8] = [
    "\"",
    "\"#",
    "\"##",
    "\"###",
    "\"####",
    "\"#####",
    "\"######",
    "\"#######",
];

/// Just past the first `close` at or after `from`, or `None` when the line ends first.
/// `escapes` makes a backslash skip the char after it.
pub(crate) fn find_close(line: &str, from: usize, close: &str, escapes: bool) -> Option<usize> {
    let bytes = line.as_bytes();
    let mut j = from;
    while j < bytes.len() {
        if escapes && bytes[j] == b'\\' {
            // The backslash is ASCII, so `j + 1` is a char boundary (or the line end).
            j = char_end(line, j + 1);
            continue;
        }
        if line[j..].starts_with(close) {
            return Some(j + close.len());
        }
        j = char_end(line, j);
    }
    None
}

/// Scan a block comment from `from` with `depth` levels open: `Ok(end)` just past the close
/// that ends the outermost one, or `Err(depth)` still open at the line end.
fn comment_close(
    line: &str,
    from: usize,
    open: &str,
    close: &str,
    nested: bool,
    mut depth: u32,
) -> Result<usize, u32> {
    let mut j = from;
    while j < line.len() {
        let rest = &line[j..];
        if rest.starts_with(close) {
            depth -= 1;
            j += close.len();
            if depth == 0 {
                return Ok(j);
            }
        } else if nested && rest.starts_with(open) {
            depth += 1;
            j += open.len();
        } else {
            j = char_end(line, j);
        }
    }
    Err(depth)
}

/// Finish what the line above left open: colour it up to its close (or the whole line) and
/// return where ordinary tokenizing resumes, with the state still open (`Code` once closed).
pub(crate) fn resume(line: &str, state: LineState, out: &mut Spans) -> (usize, LineState) {
    match state {
        LineState::Code | LineState::Fence { .. } => (0, LineState::Code),
        LineState::Comment {
            open,
            close,
            nested,
            depth,
        } => match comment_close(line, 0, open, close, nested, depth) {
            Ok(end) => {
                out.push(0, end, TokenKind::Comment);
                (end, LineState::Code)
            }
            Err(depth) => {
                out.push(0, line.len(), TokenKind::Comment);
                let state = LineState::Comment {
                    open,
                    close,
                    nested,
                    depth,
                };
                (line.len(), state)
            }
        },
        LineState::String { close, escapes } => match find_close(line, 0, close, escapes) {
            Some(end) => {
                out.push(0, end, TokenKind::String);
                (end, LineState::Code)
            }
            None => {
                out.push(0, line.len(), TokenKind::String);
                (line.len(), state)
            }
        },
    }
}

/// A block comment whose `open` starts at `i`: colour it and return where it ends, with the
/// state it leaves (`Code` when it closes on this line).
pub(crate) fn open_comment(
    line: &str,
    i: usize,
    open: &'static str,
    close: &'static str,
    nested: bool,
    out: &mut Spans,
) -> (usize, LineState) {
    match comment_close(line, i + open.len(), open, close, nested, 1) {
        Ok(end) => {
            out.push(i, end, TokenKind::Comment);
            (end, LineState::Code)
        }
        Err(depth) => {
            out.push(i, line.len(), TokenKind::Comment);
            let state = LineState::Comment {
                open,
                close,
                nested,
                depth,
            };
            (line.len(), state)
        }
    }
}

/// A string starting at `i` whose body starts at `body` and which `close` ends: colour it and
/// return where it ends. Unclosed, it runs to the line end, and continues on the next line
/// when it is `multiline` (otherwise the next line starts as code, as a compiler would
/// complain).
pub(crate) fn open_string(
    line: &str,
    i: usize,
    body: usize,
    close: &'static str,
    escapes: bool,
    multiline: bool,
    out: &mut Spans,
) -> (usize, LineState) {
    match find_close(line, body, close, escapes) {
        Some(end) => {
            out.push(i, end, TokenKind::String);
            (end, LineState::Code)
        }
        None => {
            out.push(i, line.len(), TokenKind::String);
            let state = if multiline {
                LineState::String { close, escapes }
            } else {
                LineState::Code
            };
            (line.len(), state)
        }
    }
}

/// The closing delimiter of a one-char quote.
pub(crate) fn quote_str(quote: u8) -> &'static str {
    match quote {
        b'\'' => "'",
        b'`' => "`",
        _ => "\"",
    }
}

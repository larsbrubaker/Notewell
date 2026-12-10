//! What one line hands the next: [`LineState`], and the scanners the tokenizers use to carry a
//! construct across a line break.
//!
//! A tokenizer starts each line with [`resume`], which finishes a comment or string left open
//! by the line above (colouring up to its close, or the whole line while it stays open), and
//! opens new ones with [`open_comment`] and [`open_string`], which say whether the construct
//! closed on this line or is still open at its end. The state is self-describing (it holds
//! the delimiters it waits for), so `resume` needs no language table. Markdown's fenced code
//! is the one state a tokenizer handles itself (`markup.rs`).
//!
//! Delimiters chosen by the source text (a C++ raw string's `)delim"`, a shell heredoc's
//! terminator) are held in a [`Delim`], a small inline buffer, so the state stays `Copy`.

use super::{char_end, indent_end, Spans, TokenKind};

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
    /// Inside a string (or CDATA section) that `close` ends. `escape` is the byte that makes
    /// the next char literal: `\` in most languages, `` ` `` in PowerShell, or the quote itself
    /// when a doubled quote stands for one (C# `@"say ""hi"""`).
    String {
        close: &'static str,
        escape: Option<u8>,
    },
    /// Inside a string whose closing delimiter the source chose (a C++ raw string
    /// `R"x( … )x"` waits for `)x"`); no escapes.
    Raw { close: Delim },
    /// Inside a shell heredoc body, which ends at a line that is exactly `tag` (after leading
    /// tabs, with `<<-`).
    Heredoc { tag: Delim, strip_tabs: bool },
    /// Inside a PowerShell here-string, which ends at a line starting with `close` (`"@` or
    /// `'@`); the rest of that line is code.
    HereString { close: &'static str },
    /// Inside an HTML `<script>` or `<style>` element, whose text runs uncoloured up to
    /// `close` (`</script` or `</style`, any case).
    RawText { close: &'static str },
    /// Inside a Markdown fenced code block opened by `len` of `fence` (`` ` `` or `~`).
    Fence { fence: u8, len: usize },
}

/// A delimiter taken from the source text, held inline so [`LineState`] stays `Copy`.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Delim {
    bytes: [u8; Delim::CAPACITY],
    len: u8,
}

impl Delim {
    /// The longest delimiter held. A C++ raw-string close is at most 18 bytes; a heredoc
    /// terminator longer than this is not tracked (its body is tokenized as code).
    pub const CAPACITY: usize = 32;

    /// `text` as a delimiter, or `None` when it is longer than [`Delim::CAPACITY`].
    pub fn new(text: &str) -> Option<Delim> {
        if text.len() > Delim::CAPACITY {
            return None;
        }
        let mut bytes = [0; Delim::CAPACITY];
        bytes[..text.len()].copy_from_slice(text.as_bytes());
        Some(Delim {
            bytes,
            len: text.len() as u8,
        })
    }

    /// The delimiter's text.
    pub fn as_str(&self) -> &str {
        // Built from a `&str`, so always UTF-8.
        std::str::from_utf8(&self.bytes[..usize::from(self.len)]).unwrap_or("")
    }
}

impl std::fmt::Debug for Delim {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self.as_str())
    }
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
/// `escape` makes the char after it literal; when it is the first byte of `close` (a doubled
/// quote, C# `""`), only a doubled one escapes and a single one closes.
pub(crate) fn find_close(
    line: &str,
    from: usize,
    close: &str,
    escape: Option<u8>,
) -> Option<usize> {
    let bytes = line.as_bytes();
    let mut j = from;
    while j < bytes.len() {
        if escape == Some(bytes[j]) {
            if close.as_bytes().first() != Some(&bytes[j]) {
                // The escape is ASCII, so `j + 1` is a char boundary (or the line end).
                j = char_end(line, j + 1);
                continue;
            }
            if bytes.get(j + 1) == Some(&bytes[j]) {
                j += 2;
                continue;
            }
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
        LineState::String { close, escape } => match find_close(line, 0, close, escape) {
            Some(end) => {
                out.push(0, end, TokenKind::String);
                (end, LineState::Code)
            }
            None => {
                out.push(0, line.len(), TokenKind::String);
                (line.len(), state)
            }
        },
        LineState::Raw { close } => match line.find(close.as_str()) {
            Some(p) => {
                let end = p + close.as_str().len();
                out.push(0, end, TokenKind::String);
                (end, LineState::Code)
            }
            None => {
                out.push(0, line.len(), TokenKind::String);
                (line.len(), state)
            }
        },
        LineState::Heredoc { tag, strip_tabs } => {
            out.push(0, line.len(), TokenKind::String);
            let body = line.strip_suffix('\r').unwrap_or(line);
            let body = if strip_tabs {
                body.trim_start_matches('\t')
            } else {
                body
            };
            if body == tag.as_str() {
                (line.len(), LineState::Code)
            } else {
                (line.len(), state)
            }
        }
        LineState::HereString { close } => {
            let start = indent_end(line);
            if line[start..].starts_with(close) {
                let end = start + close.len();
                out.push(0, end, TokenKind::String);
                (end, LineState::Code)
            } else {
                out.push(0, line.len(), TokenKind::String);
                (line.len(), state)
            }
        }
        LineState::RawText { close } => match find_ignore_case(line, 0, close) {
            Some(p) => (p, LineState::Code),
            None => (line.len(), state),
        },
    }
}

/// The offset of the first `needle` (ASCII) at or after `from`, ignoring ASCII case.
pub(crate) fn find_ignore_case(line: &str, from: usize, needle: &str) -> Option<usize> {
    let hay = line.as_bytes();
    let needle = needle.as_bytes();
    (from..hay.len().saturating_sub(needle.len()) + 1).find(|&j| {
        hay.get(j..j + needle.len())
            .is_some_and(|w| w.eq_ignore_ascii_case(needle))
    })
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
    escape: Option<u8>,
    multiline: bool,
    out: &mut Spans,
) -> (usize, LineState) {
    match find_close(line, body, close, escape) {
        Some(end) => {
            out.push(i, end, TokenKind::String);
            (end, LineState::Code)
        }
        None => {
            out.push(i, line.len(), TokenKind::String);
            let state = if multiline {
                LineState::String { close, escape }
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

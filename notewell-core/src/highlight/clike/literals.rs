//! String-like literals of the code tokenizer (`clike.rs`) that need more than a quote and a
//! close: Rust raw/byte strings, lifetimes and `#[attributes]`; Python prefixed and triple
//! strings; C++ raw strings `R"delim( … )delim"`; C#'s `@"…"`, `$"…"` and `"""` raw strings;
//! and JavaScript/TypeScript regex literals. Each colours its literal and returns where it
//! ends with the [`LineState`] it leaves, so the ones that run on carry over the line break.

use super::super::state::{find_close, open_string, Delim, LineState, RAW_CLOSES};
use super::super::{char_at, char_end, ident_end, is_ident_char, is_ident_start, string_end};
use super::super::{Spans, TokenKind};
use super::Spec;

/// The closing run of a C# raw string opened by 3, 4, … quotes. Longer runs close at the
/// longest run here (no real code has more).
const QUOTE_RUNS: [&str; 6] = [
    "\"\"\"",
    "\"\"\"\"",
    "\"\"\"\"\"",
    "\"\"\"\"\"\"",
    "\"\"\"\"\"\"\"",
    "\"\"\"\"\"\"\"\"",
];

/// Words after which a `/` starts a regex rather than dividing.
const REGEX_AFTER_WORDS: &[&str] = &[
    "return",
    "typeof",
    "instanceof",
    "in",
    "of",
    "new",
    "delete",
    "void",
    "throw",
    "case",
    "do",
    "else",
    "yield",
    "await",
];

/// A string that starts with an identifier prefix at `start`: Python `f"…"`/`rb'…'`, Rust
/// `b"…"`, `b'x'`, `r"…"`, `r#"…"#`, `br"…"`, `c"…"`, C++ `R"(…)"`, `u8R"x(…)x"`. Colours it
/// and returns its end and the state it leaves.
pub(super) fn prefixed_string(
    spec: &Spec,
    line: &str,
    word: &str,
    start: usize,
    word_end: usize,
    out: &mut Spans,
) -> Option<(usize, LineState)> {
    let bytes = line.as_bytes();
    let next = *bytes.get(word_end)?;
    if spec.rust {
        return rust_prefixed(line, word, start, word_end, out);
    }
    if spec.cpp_raw && next == b'"' && matches!(word, "R" | "u8R" | "LR" | "uR" | "UR") {
        return cpp_raw(line, start, word_end + 1, out);
    }
    if !spec.string_prefixes.contains(&word) {
        return None;
    }
    let rest = &line[word_end..];
    let escape = (!word.contains(['r', 'R'])).then_some(b'\\');
    if let Some(close) = spec.triple_quotes.iter().find(|t| rest.starts_with(**t)) {
        let body = word_end + close.len();
        return Some(open_string(line, start, body, close, escape, true, out));
    }
    if spec.quotes.contains(&next) {
        let end = string_end(line, word_end, next, escape.is_some());
        out.push(start, end, TokenKind::String);
        return Some((end, LineState::Code));
    }
    None
}

/// Rust's prefixed strings (see [`prefixed_string`]).
fn rust_prefixed(
    line: &str,
    word: &str,
    start: usize,
    word_end: usize,
    out: &mut Spans,
) -> Option<(usize, LineState)> {
    let bytes = line.as_bytes();
    let next = *bytes.get(word_end)?;
    match word {
        "r" | "br" | "cr" if next == b'"' || next == b'#' => {
            let hashes = line[word_end..].bytes().take_while(|b| *b == b'#').count();
            if bytes.get(word_end + hashes) != Some(&b'"') {
                return None;
            }
            let close = RAW_CLOSES[hashes.min(RAW_CLOSES.len() - 1)];
            let body = word_end + hashes + 1;
            Some(open_string(line, start, body, close, None, true, out))
        }
        "b" | "c" if next == b'"' => Some(open_string(
            line,
            start,
            word_end + 1,
            "\"",
            Some(b'\\'),
            true,
            out,
        )),
        "b" if next == b'\'' => {
            let end = string_end(line, word_end, b'\'', true);
            out.push(start, end, TokenKind::String);
            Some((end, LineState::Code))
        }
        _ => None,
    }
}

/// A C++ raw string whose prefix starts at `start` and whose delimiter starts at `open` (just
/// past the `"`): `R"delim(` … `)delim"`, no escapes, running on over lines. `None` when the
/// `(` is missing or the delimiter is not a valid one (up to 16 chars, no spaces, `\` or
/// parentheses), so the quote is tokenized as an ordinary string.
fn cpp_raw(line: &str, start: usize, open: usize, out: &mut Spans) -> Option<(usize, LineState)> {
    let paren = line[open..].find('(')?;
    let delim = &line[open..open + paren];
    if delim.len() > 16 || delim.contains([' ', '\t', ')', '\\', '"']) {
        return None;
    }
    let close = Delim::new(&format!("){delim}\""))?;
    let body = open + paren + 1;
    match line[body..].find(close.as_str()) {
        Some(p) => {
            let end = body + p + close.as_str().len();
            out.push(start, end, TokenKind::String);
            Some((end, LineState::Code))
        }
        None => {
            out.push(start, line.len(), TokenKind::String);
            Some((line.len(), LineState::Raw { close }))
        }
    }
}

/// C# strings opened by sigils at `i`: `@"…"` (verbatim: `""` is a quote, runs on over
/// lines), `$"…"` (interpolated, backslash escapes), `$@"…"`, and the raw strings `$"""…"""`
/// and `$$"""…"""`. `None` when no quote follows the sigils.
pub(super) fn sigil_string(
    spec: &Spec,
    line: &str,
    i: usize,
    out: &mut Spans,
) -> Option<(usize, LineState)> {
    let sigils = line[i..]
        .bytes()
        .take_while(|b| spec.string_sigils.contains(b))
        .count();
    let quote = i + sigils;
    if spec.csharp_raw && line[quote..].starts_with("\"\"\"") {
        return csharp_raw(line, i, quote, out);
    }
    if line.as_bytes().get(quote) != Some(&b'"') {
        return None;
    }
    let verbatim = line[i..quote].contains('@');
    let escape = if verbatim { b'"' } else { b'\\' };
    Some(open_string(
        line,
        i,
        quote + 1,
        "\"",
        Some(escape),
        verbatim,
        out,
    ))
}

/// A C# raw string starting at `start` whose quote run starts at `quote`: three or more `"`,
/// closed by a run as long, no escapes, running on over lines. `None` for fewer than three.
pub(super) fn csharp_raw(
    line: &str,
    start: usize,
    quote: usize,
    out: &mut Spans,
) -> Option<(usize, LineState)> {
    let run = line[quote..].bytes().take_while(|b| *b == b'"').count();
    if run < 3 {
        return None;
    }
    let close = QUOTE_RUNS[(run - 3).min(QUOTE_RUNS.len() - 1)];
    Some(open_string(
        line,
        start,
        quote + run,
        close,
        None,
        true,
        out,
    ))
}

/// Rust `'`: a char literal (`'a'`, `'\n'`, `'\u{1F600}'`) is a string; `'a` without a closing
/// quote is a lifetime or label, coloured as a type. Returns where to continue.
pub(super) fn rust_quote(line: &str, i: usize, out: &mut Spans) -> usize {
    let bytes = line.as_bytes();
    if bytes.get(i + 1) == Some(&b'\\') {
        let end = string_end(line, i, b'\'', true);
        out.push(i, end, TokenKind::String);
        return end;
    }
    let Some(c) = char_at(line, i + 1) else {
        return line.len();
    };
    let after = i + 1 + c.len_utf8();
    if bytes.get(after) == Some(&b'\'') {
        out.push(i, after + 1, TokenKind::String);
        return after + 1;
    }
    if is_ident_start(c) {
        let end = ident_end(line, i + 1);
        out.push(i, end, TokenKind::Type);
        return end;
    }
    i + 1
}

/// A Rust attribute `#[ … ]` from `i`, coloured up to the bracket that balances the first `[`
/// (or the line end). A string inside that does not close on this line runs on: the attribute
/// is coloured up to it, the string to the line end, and the next line continues the string.
pub(super) fn rust_attribute(line: &str, i: usize, out: &mut Spans) -> (usize, LineState) {
    let mut depth = 0usize;
    let bytes = line.as_bytes();
    let mut j = i;
    while j < bytes.len() {
        match bytes[j] {
            b'[' => depth += 1,
            b']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    out.push(i, j + 1, TokenKind::Attribute);
                    return (j + 1, LineState::Code);
                }
            }
            b'"' => match find_close(line, j + 1, "\"", Some(b'\\')) {
                Some(end) => {
                    j = end;
                    continue;
                }
                None => {
                    out.push(i, j, TokenKind::Attribute);
                    out.push(j, line.len(), TokenKind::String);
                    let state = LineState::String {
                        close: "\"",
                        escape: Some(b'\\'),
                    };
                    return (line.len(), state);
                }
            },
            _ => {}
        }
        j = char_end(line, j);
    }
    out.push(i, line.len(), TokenKind::Attribute);
    (line.len(), LineState::Code)
}

/// True when a `/` at `i` (not `//` or `/*`) is where an operand is expected, so it starts a
/// regex literal: at the line start, after an operator or opening punctuation, or after a
/// keyword like `return`. After an identifier, a number, a closing bracket or a string it
/// divides.
pub(super) fn regex_allowed(line: &str, i: usize) -> bool {
    let before = line[..i].trim_end();
    let Some(c) = before.chars().next_back() else {
        return true;
    };
    if is_ident_char(c) {
        let word_start = before.trim_end_matches(is_ident_char).len();
        return REGEX_AFTER_WORDS.contains(&&before[word_start..]);
    }
    !matches!(c, ')' | ']' | '"' | '\'' | '`' | '.' | '$')
}

/// The end of a regex literal whose `/` is at `i`: past the closing unescaped `/` (outside a
/// `[…]` class) and its flags, or `None` when the line ends first (then the `/` is an
/// operator; a regex never runs on to the next line).
pub(super) fn regex_end(line: &str, i: usize) -> Option<usize> {
    let bytes = line.as_bytes();
    let mut class = false;
    let mut j = i + 1;
    while j < bytes.len() {
        match bytes[j] {
            b'\\' => {
                // The backslash is ASCII, so `j + 1` is a char boundary (or the line end).
                j = char_end(line, j + 1);
                continue;
            }
            b'[' => class = true,
            b']' => class = false,
            b'/' if !class => {
                let flags = line[j + 1..]
                    .bytes()
                    .take_while(u8::is_ascii_alphabetic)
                    .count();
                return Some(j + 1 + flags);
            }
            _ => {}
        }
        j = char_end(line, j);
    }
    None
}

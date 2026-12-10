//! Data and style tokenizers: JSON, YAML, TOML (also used for INI-style files) and CSS.
//!
//! The point of these is telling keys from values: a JSON string followed by `:` is a key, a
//! YAML `name:` or a TOML `name =` (bare, dotted or quoted) is a key, a TOML `[table]` header is
//! a type, and a CSS `property:` on a line without a `{` is an attribute. Values get strings,
//! numbers (TOML dates and times count as numbers) and `true`/`false`/`null`-style keywords.
//!
//! Lines carry state (`state.rs`): JSONC and CSS block comments and TOML's `"""`/`'''`
//! strings run on over later lines. Without that context (`guess`), a CSS line whose trimmed
//! start is `*` or `*/` is taken for a block-comment continuation instead. YAML has no
//! multi-line state here (block scalars are not tracked).

use super::state::{open_comment, open_string, resume, LineState};
use super::{
    at_word_start, char_at, char_end, ident_end, indent_end, is_ident_char, is_ident_start,
    number_end, string_end, Spans, TokenKind,
};

/// The first non-space byte at or after `i`, if any.
fn next_non_space(line: &str, i: usize) -> Option<u8> {
    line.as_bytes()[i.min(line.len())..]
        .iter()
        .copied()
        .find(|b| *b != b' ' && *b != b'\t')
}

/// Tokenize one line of JSON (comments as in JSONC are accepted), starting in `state`;
/// returns the state the line ends in.
pub(super) fn json(line: &str, state: LineState, out: &mut Spans) -> LineState {
    let bytes = line.as_bytes();
    let (mut i, state) = resume(line, state, out);
    if state != LineState::Code {
        return state;
    }
    while i < bytes.len() {
        let rest = &line[i..];
        let b = bytes[i];
        if rest.starts_with("//") {
            out.push(i, line.len(), TokenKind::Comment);
            return LineState::Code;
        }
        if rest.starts_with("/*") {
            let (end, after) = open_comment(line, i, "/*", "*/", false, out);
            if after != LineState::Code {
                return after;
            }
            i = end;
        } else if b == b'"' || b == b'\'' {
            let end = string_end(line, i, b, true);
            let kind = if next_non_space(line, end) == Some(b':') {
                TokenKind::Key
            } else {
                TokenKind::String
            };
            out.push(i, end, kind);
            i = end;
        } else if b.is_ascii_digit()
            || (b == b'-' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit))
        {
            let end = number_end(line, i + usize::from(b == b'-'));
            out.push(i, end, TokenKind::Number);
            i = end;
        } else if char_at(line, i).is_some_and(is_ident_start) {
            let end = ident_end(line, i);
            if matches!(&line[i..end], "true" | "false" | "null") {
                out.push(i, end, TokenKind::Keyword);
            } else if next_non_space(line, end) == Some(b':') {
                out.push(i, end, TokenKind::Key);
            }
            i = end;
        } else {
            i = char_end(line, i);
        }
    }
    LineState::Code
}

/// Tokenize one line of YAML.
pub(super) fn yaml(line: &str, out: &mut Spans) {
    let bytes = line.as_bytes();
    let start = indent_end(line);
    let rest = &line[start..];
    let mut i = start;
    if rest == "---" || rest == "..." || rest.starts_with("--- ") {
        out.push(start, start + 3, TokenKind::Marker);
        i = start + 3;
    }
    // Sequence dashes, possibly nested (`- - item`).
    while bytes.get(i) == Some(&b'-') && matches!(bytes.get(i + 1), None | Some(b' ' | b'\t')) {
        out.push(i, i + 1, TokenKind::Marker);
        i += 1;
        i += indent_end(&line[i..]);
    }
    if let Some(key_end) = yaml_key_end(line, i) {
        out.push(i, key_end, TokenKind::Key);
        i = key_end;
    }
    yaml_value(line, i, out);
}

/// The end of a `key:` at `i` (plain or quoted), or `None` when the line has no key there.
fn yaml_key_end(line: &str, i: usize) -> Option<usize> {
    let bytes = line.as_bytes();
    let first = *bytes.get(i)?;
    let end = if first == b'"' || first == b'\'' {
        string_end(line, i, first, first == b'"')
    } else {
        if b"#{[|>&*!%@`".contains(&first) {
            return None;
        }
        let mut j = i;
        loop {
            let p = line[j..].find(':')? + j;
            if matches!(bytes.get(p + 1), None | Some(b' ' | b'\t')) {
                break p;
            }
            j = p + 1;
        }
    };
    if line[i..end].contains(" #") {
        return None;
    }
    (bytes.get(end) == Some(&b':')).then_some(end)
}

/// YAML values from `i`: strings, numbers, keywords, anchors, tags, comments.
fn yaml_value(line: &str, mut i: usize, out: &mut Spans) {
    let bytes = line.as_bytes();
    while i < bytes.len() {
        let b = bytes[i];
        let word_start = i == 0 || matches!(bytes[i - 1], b' ' | b'\t' | b',' | b'[' | b'{');
        if b == b'#' && (i == 0 || matches!(bytes[i - 1], b' ' | b'\t')) {
            out.push(i, line.len(), TokenKind::Comment);
            return;
        }
        if (b == b'"' || b == b'\'') && word_start {
            let end = string_end(line, i, b, b == b'"');
            out.push(i, end, TokenKind::String);
            i = end;
            continue;
        }
        if (b == b'&' || b == b'*') && word_start && char_at(line, i + 1).is_some_and(is_ident_char)
        {
            let end = token_end(line, i + 1);
            out.push(i, end, TokenKind::Variable);
            i = end;
            continue;
        }
        if b == b'!' && word_start {
            let end = token_end(line, i + 1);
            out.push(i, end, TokenKind::Type);
            i = end;
            continue;
        }
        if (b == b'|' || b == b'>') && word_start {
            out.push(i, i + 1, TokenKind::Marker);
            i += 1;
            continue;
        }
        if word_start && b != b' ' && b != b'\t' {
            let end = token_end(line, i);
            let token = &line[i..end];
            let numeric_start = b.is_ascii_digit()
                || ((b == b'-' || b == b'+' || b == b'.')
                    && bytes.get(i + 1).is_some_and(u8::is_ascii_digit));
            let sign = usize::from(b == b'-' || b == b'+');
            if numeric_start && number_end(line, i + sign) == end {
                out.push(i, end, TokenKind::Number);
            } else if ["true", "false", "null", "yes", "no", "on", "off", "~"]
                .iter()
                .any(|k| k.eq_ignore_ascii_case(token))
            {
                out.push(i, end, TokenKind::Keyword);
            }
            i = end.max(char_end(line, i));
            continue;
        }
        i = char_end(line, i);
    }
}

/// The end of a YAML plain token: up to whitespace or a flow separator.
fn token_end(line: &str, i: usize) -> usize {
    line[i..]
        .find([' ', '\t', ',', ']', '}'])
        .map_or(line.len(), |p| i + p)
}

/// Tokenize one line of TOML (or an INI file: `;` comments at the line start also work),
/// starting in `state`; returns the state the line ends in.
pub(super) fn toml(line: &str, state: LineState, out: &mut Spans) -> LineState {
    let bytes = line.as_bytes();
    let (resumed, state) = resume(line, state, out);
    if state != LineState::Code {
        return state;
    }
    let start = indent_end(line);
    let mut i = resumed.max(start);
    match bytes.get(start).filter(|_| resumed == 0) {
        Some(b';') => {
            out.push(start, line.len(), TokenKind::Comment);
            return LineState::Code;
        }
        Some(b'[') => {
            let end = line[start..]
                .find(']')
                .map_or(line.len(), |p| start + p + 1);
            let end = if bytes.get(end) == Some(&b']') {
                end + 1
            } else {
                end
            };
            out.push(start, end, TokenKind::Type);
            i = end;
        }
        _ => {}
    }
    while i < bytes.len() {
        let rest = &line[i..];
        let b = bytes[i];
        if b == b'#' {
            out.push(i, line.len(), TokenKind::Comment);
            return LineState::Code;
        }
        if rest.starts_with("\"\"\"") || rest.starts_with("'''") {
            // Basic `"""` strings take escapes; literal `'''` strings do not.
            let basic = b == b'"';
            let close = if basic { "\"\"\"" } else { "'''" };
            let (end, after) =
                open_string(line, i, i + 3, close, basic.then_some(b'\\'), true, out);
            if after != LineState::Code {
                return after;
            }
            i = end;
        } else if b == b'"' || b == b'\'' {
            let end = string_end(line, i, b, b == b'"');
            let kind = if next_non_space(line, end) == Some(b'=') {
                TokenKind::Key
            } else {
                TokenKind::String
            };
            out.push(i, end, kind);
            i = end;
        } else if is_key_char(char_at(line, i).unwrap_or(' ')) || b == b'+' {
            let end = toml_token_end(line, i + usize::from(b == b'+'));
            let token = &line[i..end];
            if next_non_space(line, end) == Some(b'=') && b != b'+' {
                out.push(i, end, TokenKind::Key);
            } else if matches!(token, "true" | "false") {
                out.push(i, end, TokenKind::Keyword);
            } else if b.is_ascii_digit()
                || ((b == b'-' || b == b'+') && bytes.get(i + 1).is_some_and(u8::is_ascii_digit))
                || matches!(token.trim_start_matches(['+', '-']), "inf" | "nan")
            {
                out.push(i, end, TokenKind::Number);
            }
            i = end.max(char_end(line, i));
        } else {
            i = char_end(line, i);
        }
    }
    LineState::Code
}

/// Characters of a TOML bare key, number, date or keyword.
fn is_key_char(c: char) -> bool {
    is_ident_char(c) || c == '-'
}

/// The end of a TOML bare token: key chars, dots (dotted keys, floats), and the `:`, `+`
/// of times and offsets.
fn toml_token_end(line: &str, i: usize) -> usize {
    let mut end = i;
    for (off, c) in line[i..].char_indices() {
        if !(is_key_char(c) || matches!(c, '.' | ':' | '+')) {
            return i + off;
        }
        end = i + off + c.len_utf8();
    }
    end
}

/// Tokenize one line of CSS (also SCSS and Less, roughly), starting in `state`; returns the
/// state the line ends in. `guess` (no line state known) turns on the comment-continuation
/// guess.
pub(super) fn css(line: &str, state: LineState, guess: bool, out: &mut Spans) -> LineState {
    let bytes = line.as_bytes();
    let start = indent_end(line);
    let (mut i, state) = resume(line, state, out);
    if state != LineState::Code {
        return state;
    }
    let lead = &line[start..];
    if guess && (lead == "*" || lead.starts_with("* ") || lead.starts_with("*/")) {
        match lead.find("*/") {
            Some(p) => {
                out.push(start, start + p + 2, TokenKind::Comment);
                i = start + p + 2;
            }
            None => {
                out.push(start, line.len(), TokenKind::Comment);
                return LineState::Code;
            }
        }
    }
    let has_brace = line.contains('{');
    while i < bytes.len() {
        let rest = &line[i..];
        let b = bytes[i];
        if rest.starts_with("/*") {
            let (end, after) = open_comment(line, i, "/*", "*/", false, out);
            if after != LineState::Code {
                return after;
            }
            i = end;
        } else if rest.starts_with("//") {
            out.push(i, line.len(), TokenKind::Comment);
            return LineState::Code;
        } else if b == b'"' || b == b'\'' {
            let end = string_end(line, i, b, true);
            out.push(i, end, TokenKind::String);
            i = end;
        } else if b == b'@' && char_at(line, i + 1).is_some_and(is_ident_start) {
            let end = css_word_end(line, i + 1);
            out.push(i, end, TokenKind::Keyword);
            i = end;
        } else if rest.starts_with("!important") {
            out.push(i, i + 10, TokenKind::Keyword);
            i += 10;
        } else if b == b'#' && char_at(line, i + 1).is_some_and(is_ident_char) {
            let end = css_word_end(line, i + 1);
            let hex = &line[i + 1..end];
            let is_colour =
                matches!(hex.len(), 3 | 4 | 6 | 8) && hex.bytes().all(|h| h.is_ascii_hexdigit());
            let kind = if is_colour && line[..i].contains(':') {
                TokenKind::Number
            } else {
                TokenKind::Tag
            };
            out.push(i, end, kind);
            i = end;
        } else if b == b'.'
            && char_at(line, i + 1).is_some_and(is_ident_start)
            && !line[..i].ends_with(|c: char| c.is_ascii_digit())
        {
            let end = css_word_end(line, i + 1);
            out.push(i, end, TokenKind::Tag);
            i = end;
        } else if (b.is_ascii_digit()
            || ((b == b'-' || b == b'.') && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)))
            && at_word_start(line, i)
        {
            let mut end = number_end(line, i + usize::from(b == b'-'));
            if bytes.get(end) == Some(&b'%') {
                end += 1;
            }
            out.push(i, end, TokenKind::Number);
            i = end;
        } else if char_at(line, i).is_some_and(|c| is_ident_start(c) || c == '-') {
            let end = css_word_end(line, i);
            let before = line[..i].trim_end_matches([' ', '\t']);
            let declaration_start =
                before.ends_with(['{', ';']) || (before.is_empty() && !has_brace);
            if declaration_start && next_non_space(line, end) == Some(b':') {
                out.push(i, end, TokenKind::Attribute);
            }
            i = end.max(char_end(line, i));
        } else {
            i = char_end(line, i);
        }
    }
    LineState::Code
}

/// The end of a CSS identifier (letters, digits, `_`, `-`).
fn css_word_end(line: &str, i: usize) -> usize {
    let mut end = i;
    for (off, c) in line[i..].char_indices() {
        if !(is_ident_char(c) || c == '-') {
            return i + off;
        }
        end = i + off + c.len_utf8();
    }
    end
}

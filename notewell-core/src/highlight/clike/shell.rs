//! Shell and PowerShell pieces of the code tokenizer (`clike.rs`): where a `#` comment may
//! start, `$variables`, POSIX heredocs (`<<EOF`, `<<-EOF`, `<<'EOF'`) and `$'…'` strings, and
//! PowerShell here-strings (`@"` … `"@`). Heredocs and here-strings hand the next lines a
//! [`LineState`] that colours them as a string down to their terminator.

use super::super::state::{open_string, Delim, LineState};
use super::super::{char_at, ident_end, is_ident_start, Spans, TokenKind};

/// True when a shell `#` at `i` starts a comment: at the start of a word, which is the line
/// start or after whitespace or an operator (`foo;# x`, `a|# x`), not inside one (`a#b`).
pub(super) fn comment_may_start(line: &str, i: usize) -> bool {
    i == 0 || {
        let prev = line.as_bytes()[i - 1];
        prev.is_ascii_whitespace() || b";|&()".contains(&prev)
    }
}

/// The end of a `$` variable starting at `i`: `${…}`, `$(…)` (just `$(` is coloured, its
/// contents are tokenized normally), `$name`, `$1`, `$@`, `$?`, `$$`, `$#`.
pub(super) fn variable_end(line: &str, i: usize) -> usize {
    let bytes = line.as_bytes();
    match bytes.get(i + 1) {
        Some(b'{') => line[i..].find('}').map_or(line.len(), |p| i + p + 1),
        Some(b'(') => i + 2,
        Some(b) if b.is_ascii_digit() || b"@?$#*!-".contains(b) => i + 2,
        Some(_) => {
            let end = ident_end(line, i + 1);
            // PowerShell scopes: `$env:PATH`, `$script:x`.
            if bytes.get(end) == Some(&b':') && char_at(line, end + 1).is_some_and(is_ident_start) {
                ident_end(line, end + 1)
            } else {
                end
            }
        }
        None => i + 1,
    }
}

/// A bash `$'…'` string at `i` (backslash escapes, may run on over lines).
pub(super) fn ansi_c_string(line: &str, i: usize, out: &mut Spans) -> (usize, LineState) {
    open_string(line, i, i + 2, "'", Some(b'\\'), true, out)
}

/// The end of an unquoted heredoc word starting at `j`: up to whitespace, a quote or a shell
/// operator.
fn word_end(line: &str, j: usize) -> usize {
    line[j..]
        .find(|c: char| c.is_whitespace() || ";|&<>()'\"".contains(c))
        .map_or(line.len(), |p| j + p)
}

/// A heredoc redirection whose `<<` is at `i` (not `<<<`): its end on this line and the
/// [`LineState::Heredoc`] the following lines start in. `None` for a shift in arithmetic
/// (`$(( 1 << 2 ))`, a numeric word) and for a terminator too long to track.
pub(super) fn heredoc(line: &str, i: usize) -> Option<(usize, LineState)> {
    if line[..i].contains("((") {
        return None;
    }
    let bytes = line.as_bytes();
    let mut j = i + 2;
    let strip_tabs = bytes.get(j) == Some(&b'-');
    if strip_tabs {
        j += 1;
    }
    while matches!(bytes.get(j), Some(b' ' | b'\t')) {
        j += 1;
    }
    let (tag, end) = match *bytes.get(j)? {
        q @ (b'\'' | b'"') => {
            let close = line[j + 1..].find(char::from(q))?;
            (&line[j + 1..j + 1 + close], j + close + 2)
        }
        b'\\' => {
            let end = word_end(line, j + 1);
            (&line[j + 1..end], end)
        }
        b => {
            if b.is_ascii_digit() {
                return None;
            }
            let end = word_end(line, j);
            (&line[j..end], end)
        }
    };
    if tag.is_empty() {
        return None;
    }
    let tag = Delim::new(tag)?;
    Some((end, LineState::Heredoc { tag, strip_tabs }))
}

/// A PowerShell here-string opener `@"` or `@'` at `i`, which must end its line: colours it
/// and returns the [`LineState::HereString`] the next lines start in, or `None` when other
/// text follows (then it is not a here-string).
pub(super) fn here_string(line: &str, i: usize, out: &mut Spans) -> Option<LineState> {
    let close = match line.get(i..i + 2)? {
        "@\"" => "\"@",
        "@'" => "'@",
        _ => return None,
    };
    if !line[i + 2..].trim().is_empty() {
        return None;
    }
    out.push(i, line.len(), TokenKind::String);
    Some(LineState::HereString { close })
}

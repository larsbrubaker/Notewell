//! Markup tokenizers: Markdown source and HTML/XML, one line at a time.
//!
//! Markdown: code-fence lines, ATX headings and setext underlines, thematic breaks, blockquote
//! `>` markers, list bullets and numbers (with task boxes), link reference definitions, and
//! inline code, `*emphasis*`, `**strong**`, links, images, autolinks, bare URLs and inline HTML
//! tags. With line state (`state.rs`), the lines inside a fenced block are code down to the
//! closing fence; without it they get ordinary inline highlighting. A fence opens and closes
//! only with up to three spaces of indent (CommonMark; more is an indented code line).
//!
//! HTML/XML: tags, attribute names, quoted values, entities, comments and CDATA; comments and
//! CDATA run on over later lines. In HTML, the text of a `<script>` or `<style>` element is
//! raw text down to its closing tag (a `<!--` in a script string opens no comment); it is
//! left uncoloured. Without line state (`guess`), a line that closes a comment (`-->` with no
//! `<!--` before it) is coloured as comment up to the close.

use super::state::{find_ignore_case, open_comment, open_string, resume, LineState};
use super::{
    at_word_start, char_at, char_end, indent_end, is_ident_char, is_ident_start, string_end, Spans,
    TokenKind,
};

/// Tokenize one line of Markdown source, starting in `state`; returns the state the line ends
/// in: [`LineState::Fence`] from an opening code fence down to its closing one.
pub(super) fn markdown(line: &str, state: LineState, out: &mut Spans) -> LineState {
    let start = indent_end(line);
    let rest = &line[start..];
    let fence_indent = indent_width(&line[..start]) <= 3;
    if let LineState::Fence { fence, len } = state {
        let run = rest.bytes().take_while(|b| *b == fence).count();
        if fence_indent && run >= len && rest[run..].trim().is_empty() {
            out.push(start, line.len(), TokenKind::Code);
            return LineState::Code;
        }
        out.push(0, line.len(), TokenKind::Code);
        return state;
    }
    // Headings, lists, links and emphasis only colour the line; a state-only scan skips them.
    if out.records() {
        markdown_line(line, out);
    }
    match rest.bytes().next() {
        Some(fence @ (b'`' | b'~')) if fence_indent => {
            let run = rest.bytes().take_while(|b| *b == fence).count();
            // A backtick fence's info string has no backticks (else it is inline code).
            let opens = run >= 3 && !(fence == b'`' && rest[run..].contains('`'));
            if opens {
                LineState::Fence { fence, len: run }
            } else {
                LineState::Code
            }
        }
        _ => LineState::Code,
    }
}

/// The width in columns of an indent of spaces and tabs (a tab reaches the next multiple of 4).
fn indent_width(indent: &str) -> usize {
    indent.bytes().fold(0, |col, b| match b {
        b'\t' => col + 4 - col % 4,
        _ => col + 1,
    })
}

/// One line of Markdown source outside a fenced block.
fn markdown_line(line: &str, out: &mut Spans) {
    let bytes = line.as_bytes();
    let start = indent_end(line);
    let rest = &line[start..];

    if rest.starts_with("```") || rest.starts_with("~~~") {
        out.push(start, line.len(), TokenKind::Code);
        return;
    }
    let hashes = rest.bytes().take_while(|b| *b == b'#').count();
    if (1..=6).contains(&hashes) && matches!(rest.as_bytes().get(hashes), None | Some(b' ' | b'\t'))
    {
        out.push(start, line.len(), TokenKind::Heading);
        return;
    }
    let compact: Vec<u8> = rest.bytes().filter(|b| *b != b' ' && *b != b'\t').collect();
    if compact.len() >= 3 && compact.iter().all(|b| *b == compact[0]) {
        match compact[0] {
            b'-' | b'*' | b'_' => {
                out.push(start, line.len(), TokenKind::Marker);
                return;
            }
            b'=' => {
                out.push(start, line.len(), TokenKind::Heading);
                return;
            }
            _ => {}
        }
    }

    // Blockquote markers, possibly nested (`> > text`).
    let mut i = start;
    while bytes.get(i) == Some(&b'>') {
        out.push(i, i + 1, TokenKind::Marker);
        i += 1;
        i += indent_end(&line[i..]);
    }

    // A list bullet or number, then an optional task box.
    if let Some(end) = list_marker_end(line, i) {
        out.push(i, end, TokenKind::Marker);
        i = end + indent_end(&line[end..]);
        let tail = &line[i..];
        if ["[ ]", "[x]", "[X]"].iter().any(|b| tail.starts_with(b)) {
            out.push(i, i + 3, TokenKind::Marker);
            i += 3;
        }
    }

    // Link reference definition: `[label]: https://…`.
    if bytes.get(i) == Some(&b'[') {
        if let Some(close) = line[i..].find(']') {
            if bytes.get(i + close + 1) == Some(&b':') {
                out.push(i, line.len(), TokenKind::Link);
                return;
            }
        }
    }

    markdown_inline(line, i, out);
}

/// The end of a list marker at `i` (`-`, `*`, `+`, `1.`, `1)`), which must be followed by a
/// space or the line end.
fn list_marker_end(line: &str, i: usize) -> Option<usize> {
    let bytes = line.as_bytes();
    let end = match bytes.get(i)? {
        b'-' | b'*' | b'+' => i + 1,
        b if b.is_ascii_digit() => {
            let digits = line[i..].bytes().take_while(u8::is_ascii_digit).count();
            if digits > 9 || !matches!(bytes.get(i + digits), Some(b'.' | b')')) {
                return None;
            }
            i + digits + 1
        }
        _ => return None,
    };
    matches!(bytes.get(end), None | Some(b' ' | b'\t')).then_some(end)
}

/// Inline Markdown from `i` to the end of the line.
fn markdown_inline(line: &str, mut i: usize, out: &mut Spans) {
    let bytes = line.as_bytes();
    while i < bytes.len() {
        let rest = &line[i..];
        match bytes[i] {
            b'\\' => {
                i = char_end(line, i + 1);
            }
            b'`' => {
                let run = rest.bytes().take_while(|b| *b == b'`').count();
                let fence = &rest[..run];
                match line[i + run..].find(fence) {
                    Some(p) => {
                        let end = i + run + p + run;
                        out.push(i, end, TokenKind::Code);
                        i = end;
                    }
                    None => i += run,
                }
            }
            b'!' if bytes.get(i + 1) == Some(&b'[') => match link_end(line, i + 1) {
                Some(end) => {
                    out.push(i, end, TokenKind::Link);
                    i = end;
                }
                None => i += 1,
            },
            b'[' => match link_end(line, i) {
                Some(end) => {
                    out.push(i, end, TokenKind::Link);
                    i = end;
                }
                None => i += 1,
            },
            b'<' => i = angle(line, i, out),
            b'*' | b'_' => i = emphasis(line, i, out),
            b'h' if at_word_start(line, i)
                && (rest.starts_with("http://") || rest.starts_with("https://")) =>
            {
                let len = rest.find(char::is_whitespace).unwrap_or(rest.len());
                let trimmed = rest[..len].trim_end_matches(['.', ',', ')', ';', ':']);
                out.push(i, i + trimmed.len(), TokenKind::Link);
                i += trimmed.len().max(1);
            }
            _ => i = char_end(line, i),
        }
    }
}

/// `[text](url)` or `[text][ref]` starting at the `[` at `i`: the end, or `None` when the
/// brackets are not a link on this line.
fn link_end(line: &str, i: usize) -> Option<usize> {
    let bytes = line.as_bytes();
    let mut depth = 0usize;
    let mut j = i;
    let close = loop {
        match bytes.get(j)? {
            b'\\' => {
                j += 1;
            }
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    break j;
                }
            }
            _ => {}
        }
        j = char_end(line, j);
    };
    let shut = match bytes.get(close + 1)? {
        b'(' => ')',
        b'[' => ']',
        _ => return None,
    };
    line[close + 2..].find(shut).map(|p| close + 2 + p + 1)
}

/// `<https://…>` / `<a@b.c>` autolinks and inline HTML tags; returns where to continue.
fn angle(line: &str, i: usize, out: &mut Spans) -> usize {
    let Some(close) = line[i..].find('>') else {
        return i + 1;
    };
    let inner = &line[i + 1..i + close];
    let end = i + close + 1;
    if !inner.is_empty() && !inner.contains(char::is_whitespace) && inner.contains([':', '@']) {
        out.push(i, end, TokenKind::Link);
        return end;
    }
    let first = inner.trim_start_matches(['/', '!']).chars().next();
    if first.is_some_and(|c| c.is_ascii_alphabetic()) {
        out.push(i, end, TokenKind::Tag);
        return end;
    }
    i + 1
}

/// `*em*`, `_em_`, `**strong**`, `__strong__`, `***both***` at `i`; returns where to continue.
fn emphasis(line: &str, i: usize, out: &mut Spans) -> usize {
    let bytes = line.as_bytes();
    let delim = bytes[i];
    let run = line[i..].bytes().take_while(|b| *b == delim).count();
    let n = run.min(3);
    // `_` inside a word (snake_case) is not emphasis; the opener must hug its text.
    if (delim == b'_' && !at_word_start(line, i))
        || char_at(line, i + run).is_none_or(char::is_whitespace)
    {
        return i + run;
    }
    let closer = &line[i..i + n];
    let mut from = i + run;
    while let Some(p) = line[from..].find(closer) {
        let at = from + p;
        let hugs = line[..at]
            .chars()
            .next_back()
            .is_some_and(|c| !c.is_whitespace());
        let word_after = delim == b'_' && char_at(line, at + n).is_some_and(is_ident_char);
        if hugs && !word_after {
            let kind = if n >= 2 {
                TokenKind::Strong
            } else {
                TokenKind::Emphasis
            };
            out.push(i, at + n, kind);
            return at + n;
        }
        from = at + n;
    }
    i + run
}

/// Tokenize one line of HTML or XML, starting in `state`; returns the state the line ends
/// in. `guess` (no line state known) turns on the comment-close guess; `raw_text` (HTML)
/// makes the text of `<script>` and `<style>` raw down to the closing tag.
pub(super) fn html(
    line: &str,
    state: LineState,
    guess: bool,
    raw_text: bool,
    out: &mut Spans,
) -> LineState {
    let bytes = line.as_bytes();
    let (mut i, state) = resume(line, state, out);
    if state != LineState::Code {
        return state;
    }
    if let Some(p) = line.find("-->").filter(|_| guess) {
        if !line[..p].contains("<!--") {
            let start = indent_end(line);
            out.push(start, p + 3, TokenKind::Comment);
            i = p + 3;
        }
    }
    while i < bytes.len() {
        let rest = &line[i..];
        if rest.starts_with("<!--") {
            let (end, after) = open_comment(line, i, "<!--", "-->", false, out);
            if after != LineState::Code {
                return after;
            }
            i = end;
        } else if rest.starts_with("<![CDATA[") {
            let (end, after) = open_string(line, i, i + 9, "]]>", None, true, out);
            if after != LineState::Code {
                return after;
            }
            i = end;
        } else if bytes[i] == b'<' && tag_opens(line, i) {
            let end = tag(line, i, out);
            match raw_text_close(line, i, end).filter(|_| raw_text) {
                Some(close) => match find_ignore_case(line, end, close) {
                    Some(p) => i = p,
                    None => return LineState::RawText { close },
                },
                None => i = end,
            }
        } else if bytes[i] == b'&' {
            i = entity(line, i, out);
        } else {
            i = char_end(line, i);
        }
    }
    LineState::Code
}

/// The closing tag that ends the raw text after the tag `line[i..end]`, when it is a whole
/// `<script …>` or `<style …>` opening tag (any case; not self-closing).
fn raw_text_close(line: &str, i: usize, end: usize) -> Option<&'static str> {
    let tag = &line[i..end];
    if !tag.ends_with('>') || tag.ends_with("/>") {
        return None;
    }
    let name = &line[i + 1..name_end(line, i + 1)];
    if name.eq_ignore_ascii_case("script") {
        Some("</script")
    } else if name.eq_ignore_ascii_case("style") {
        Some("</style")
    } else {
        None
    }
}

/// True when the `<` at `i` starts a tag (`<a`, `</a`, `<!DOCTYPE`, `<?xml`).
fn tag_opens(line: &str, i: usize) -> bool {
    let after = line[i + 1..].trim_start_matches(['/', '!', '?']);
    after.chars().next().is_some_and(is_ident_start)
}

/// The end of an XML name at `i`: identifier chars plus `-`, `:` and `.`.
fn name_end(line: &str, i: usize) -> usize {
    let mut end = i;
    for (off, c) in line[i..].char_indices() {
        if !(is_ident_char(c) || matches!(c, '-' | ':' | '.')) {
            return i + off;
        }
        end = i + off + c.len_utf8();
    }
    end
}

/// A tag from its `<` at `i`: the bracket and name, attributes, values, and the closing `>`
/// (when it is on this line). Returns where to continue.
fn tag(line: &str, i: usize, out: &mut Spans) -> usize {
    let bytes = line.as_bytes();
    let mut j = i + 1;
    while matches!(bytes.get(j), Some(b'/' | b'!' | b'?')) {
        j += 1;
    }
    j = name_end(line, j);
    out.push(i, j, TokenKind::Tag);
    while j < bytes.len() {
        let rest = &line[j..];
        if rest.starts_with("/>") || rest.starts_with("?>") {
            out.push(j, j + 2, TokenKind::Tag);
            return j + 2;
        }
        match bytes[j] {
            b'>' => {
                out.push(j, j + 1, TokenKind::Tag);
                return j + 1;
            }
            b'"' | b'\'' => {
                let end = string_end(line, j, bytes[j], false);
                out.push(j, end, TokenKind::String);
                j = end;
            }
            b'<' => return j,
            _ => {
                let c = char_at(line, j).unwrap_or(' ');
                if is_ident_start(c) {
                    let end = name_end(line, j);
                    out.push(j, end, TokenKind::Attribute);
                    j = end;
                } else {
                    j = char_end(line, j);
                }
            }
        }
    }
    j
}

/// `&amp;`, `&#169;`, `&#x1F600;` at `i`; returns where to continue.
fn entity(line: &str, i: usize, out: &mut Spans) -> usize {
    let body = line[i + 1..]
        .bytes()
        .take(12)
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'#')
        .count();
    if body > 0 && line.as_bytes().get(i + 1 + body) == Some(&b';') {
        let end = i + body + 2;
        out.push(i, end, TokenKind::Variable);
        end
    } else {
        i + 1
    }
}

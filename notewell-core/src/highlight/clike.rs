//! The table-driven code tokenizer: one [`Spec`] per language says which comment prefixes,
//! quotes and keywords it has, and [`tokenize`] walks a line with it.
//!
//! Covers Rust, C, C++, C#, Java (and Kotlin), JavaScript, TypeScript, Python, Go, Shell
//! (with Makefiles and Dockerfiles), PowerShell and SQL. Language quirks are flags on the
//! spec rather than separate tokenizers: Rust raw strings, byte strings, lifetimes vs char
//! literals and `#[attributes]`; Python string prefixes and one-line triple quotes; C#'s
//! `@"…"`/`$"…"`; `$variables` in shells; `@decorators`; C preprocessor lines. Lines whose
//! trimmed start is `*` or `*/` count as block-comment continuations (see `mod.rs`).

use super::keywords::*;
use super::{
    at_word_start, char_at, char_end, ident_end, indent_end, is_ident_start, number_end,
    string_end, Spans, TokenKind,
};
use crate::language::Language;

/// What the tokenizer needs to know about one language.
pub(super) struct Spec {
    /// Prefixes that comment out the rest of the line (`//`, `#`, `--`).
    line_comments: &'static [&'static str],
    /// Block comment delimiters (`/*`, `*/`), coloured on the line that opens them.
    block_comment: Option<(&'static str, &'static str)>,
    /// Quote bytes whose strings honour backslash escapes.
    quotes: &'static [u8],
    /// Quote bytes whose strings are raw (Go backticks, shell and SQL single quotes).
    raw_quotes: &'static [u8],
    /// `"""` and `'''` strings (Python).
    triple_quotes: bool,
    /// Identifiers that prefix a string when a quote follows directly (Python `f`, `rb`, …).
    string_prefixes: &'static [&'static str],
    /// Sigils that prefix a string when a quote follows directly (C# `@` and `$`).
    string_sigils: &'static [u8],
    keywords: &'static [&'static str],
    types: &'static [&'static str],
    /// Keywords and types match regardless of case (SQL, PowerShell).
    case_insensitive: bool,
    /// Identifiers starting upper case with a lower-case letter later are types.
    capitalized_types: bool,
    /// Lines whose trimmed start is `*` or `*/` are block-comment continuations.
    doc_continuation: bool,
    /// A line starting with `#` is a preprocessor directive (`#include <x>`).
    preprocessor: bool,
    /// `$name`, `${…}` and `$1` are variables.
    variables: bool,
    /// `@name` is a decorator or annotation.
    decorators: bool,
    /// `-eq`, `-and`, `-Path` after whitespace are operators/parameters (PowerShell).
    dash_words: bool,
    /// A line comment must start a word (shell `#`, so `$#` and `a#b` are not comments).
    comment_at_word_start: bool,
    /// Rust: raw and byte strings, lifetimes, `#[attributes]`.
    rust: bool,
}

const BASE: Spec = Spec {
    line_comments: &["//"],
    block_comment: Some(("/*", "*/")),
    quotes: b"\"'",
    raw_quotes: b"",
    triple_quotes: false,
    string_prefixes: &[],
    string_sigils: b"",
    keywords: &[],
    types: &[],
    case_insensitive: false,
    capitalized_types: true,
    doc_continuation: true,
    preprocessor: false,
    variables: false,
    decorators: false,
    dash_words: false,
    comment_at_word_start: false,
    rust: false,
};

const RUST: Spec = Spec {
    quotes: b"\"",
    keywords: RUST_KEYWORDS,
    types: RUST_TYPES,
    rust: true,
    ..BASE
};

const C: Spec = Spec {
    keywords: C_KEYWORDS,
    types: C_TYPES,
    preprocessor: true,
    ..BASE
};

const CPP: Spec = Spec {
    keywords: CPP_KEYWORDS,
    types: CPP_TYPES,
    preprocessor: true,
    ..BASE
};

const CSHARP: Spec = Spec {
    keywords: CSHARP_KEYWORDS,
    types: CSHARP_TYPES,
    preprocessor: true,
    string_sigils: b"@$",
    ..BASE
};

const JAVA: Spec = Spec {
    keywords: JAVA_KEYWORDS,
    types: JAVA_TYPES,
    decorators: true,
    ..BASE
};

const JAVASCRIPT: Spec = Spec {
    quotes: b"\"'`",
    keywords: JS_KEYWORDS,
    decorators: true,
    ..BASE
};

const TYPESCRIPT: Spec = Spec {
    quotes: b"\"'`",
    keywords: TS_KEYWORDS,
    types: TS_TYPES,
    decorators: true,
    ..BASE
};

const PYTHON: Spec = Spec {
    line_comments: &["#"],
    block_comment: None,
    triple_quotes: true,
    string_prefixes: &[
        "r", "u", "b", "f", "br", "rb", "fr", "rf", "R", "U", "B", "F", "Br", "bR", "BR", "Rb",
        "rB", "RB", "Fr", "fR", "FR", "Rf", "rF", "RF",
    ],
    keywords: PYTHON_KEYWORDS,
    types: PYTHON_TYPES,
    doc_continuation: false,
    decorators: true,
    ..BASE
};

const GO: Spec = Spec {
    raw_quotes: b"`",
    keywords: GO_KEYWORDS,
    types: GO_TYPES,
    capitalized_types: false,
    ..BASE
};

const SHELL: Spec = Spec {
    line_comments: &["#"],
    block_comment: None,
    quotes: b"\"`",
    raw_quotes: b"'",
    keywords: SHELL_KEYWORDS,
    capitalized_types: false,
    doc_continuation: false,
    variables: true,
    comment_at_word_start: true,
    ..BASE
};

const POWERSHELL: Spec = Spec {
    line_comments: &["#"],
    block_comment: Some(("<#", "#>")),
    quotes: b"\"",
    raw_quotes: b"'",
    keywords: POWERSHELL_KEYWORDS,
    case_insensitive: true,
    capitalized_types: false,
    doc_continuation: false,
    variables: true,
    dash_words: true,
    comment_at_word_start: true,
    ..BASE
};

const SQL: Spec = Spec {
    line_comments: &["--"],
    quotes: b"",
    raw_quotes: b"'\"`",
    keywords: SQL_KEYWORDS,
    types: SQL_TYPES,
    case_insensitive: true,
    capitalized_types: false,
    doc_continuation: false,
    ..BASE
};

/// The spec for a code language, or `None` for languages with their own tokenizer.
pub(super) fn spec_for(lang: Language) -> Option<&'static Spec> {
    Some(match lang {
        Language::Rust => &RUST,
        Language::C => &C,
        Language::Cpp => &CPP,
        Language::CSharp => &CSHARP,
        Language::Java => &JAVA,
        Language::JavaScript => &JAVASCRIPT,
        Language::TypeScript => &TYPESCRIPT,
        Language::Python => &PYTHON,
        Language::Go => &GO,
        Language::Shell => &SHELL,
        Language::PowerShell => &POWERSHELL,
        Language::Sql => &SQL,
        _ => return None,
    })
}

/// Tokenize one line of code with `spec`.
pub(super) fn tokenize(spec: &Spec, line: &str, out: &mut Spans) {
    let bytes = line.as_bytes();
    let mut i = 0;

    // Doc-comment continuation: ` * text` or ` */` is inside a block comment.
    if spec.doc_continuation {
        let start = indent_end(line);
        let rest = &line[start..];
        if rest == "*" || rest.starts_with("* ") || rest.starts_with("*/") {
            match rest.find("*/") {
                Some(close) => {
                    i = start + close + 2;
                    out.push(start, i, TokenKind::Comment);
                }
                None => {
                    out.push(start, line.len(), TokenKind::Comment);
                    return;
                }
            }
        }
    }

    // Preprocessor directive: `#include <stdio.h>` → keyword, then the rest as code.
    if spec.preprocessor && i == 0 {
        let start = indent_end(line);
        if bytes.get(start) == Some(&b'#') {
            let mut end = start + 1;
            while bytes.get(end).is_some_and(|b| *b == b' ' || *b == b'\t') {
                end += 1;
            }
            end = ident_end(line, end);
            out.push(start, end, TokenKind::Keyword);
            i = end;
            let after = indent_end(&line[i..]) + i;
            if bytes.get(after) == Some(&b'<') {
                if let Some(close) = line[after..].find('>') {
                    out.push(after, after + close + 1, TokenKind::String);
                    i = after + close + 1;
                }
            }
        }
    }

    while i < bytes.len() {
        let b = bytes[i];
        let rest = &line[i..];

        // Line comments.
        if spec.line_comments.iter().any(|p| rest.starts_with(p))
            && (!spec.comment_at_word_start || i == 0 || bytes[i - 1].is_ascii_whitespace())
        {
            out.push(i, line.len(), TokenKind::Comment);
            return;
        }

        // Block comments on one line (or running to the end of it).
        if let Some((open, close)) = spec.block_comment {
            if let Some(body) = rest.strip_prefix(open) {
                let end = body
                    .find(close)
                    .map_or(line.len(), |p| i + open.len() + p + close.len());
                out.push(i, end, TokenKind::Comment);
                i = end;
                continue;
            }
        }

        // Rust attributes: `#[derive(Debug)]`, `#![allow(...)]`.
        if spec.rust && b == b'#' && (rest.starts_with("#[") || rest.starts_with("#![")) {
            let end = bracket_end(line, i);
            out.push(i, end, TokenKind::Attribute);
            i = end;
            continue;
        }

        // Python triple-quoted strings.
        if spec.triple_quotes && (rest.starts_with("\"\"\"") || rest.starts_with("'''")) {
            let end = triple_end(line, i);
            out.push(i, end, TokenKind::String);
            i = end;
            continue;
        }

        // C# `@"…"` / `$"…"`.
        if spec.string_sigils.contains(&b) && bytes.get(i + 1) == Some(&b'"') {
            let end = string_end(line, i + 1, b'"', b == b'$');
            out.push(i, end, TokenKind::String);
            i = end;
            continue;
        }

        // Rust lifetimes and char literals.
        if spec.rust && b == b'\'' {
            let end = rust_quote(line, i, out);
            i = end;
            continue;
        }

        if spec.quotes.contains(&b) || spec.raw_quotes.contains(&b) {
            let end = string_end(line, i, b, !spec.raw_quotes.contains(&b));
            out.push(i, end, TokenKind::String);
            i = end;
            continue;
        }

        // Variables: `$name`, `${…}`, `$1`, `$(…)` (the `$` and the name only).
        if spec.variables && b == b'$' {
            let end = variable_end(line, i);
            out.push(i, end, TokenKind::Variable);
            i = end.max(i + 1);
            continue;
        }

        // Decorators and annotations.
        if spec.decorators && b == b'@' && char_at(line, i + 1).is_some_and(is_ident_start) {
            let mut end = ident_end(line, i + 1);
            while bytes.get(end) == Some(&b'.')
                && char_at(line, end + 1).is_some_and(is_ident_start)
            {
                end = ident_end(line, end + 1);
            }
            out.push(i, end, TokenKind::Attribute);
            i = end;
            continue;
        }

        // PowerShell `-eq`, `-and`, `-Path`.
        if spec.dash_words
            && b == b'-'
            && (i == 0 || bytes[i - 1].is_ascii_whitespace())
            && char_at(line, i + 1).is_some_and(|c| c.is_ascii_alphabetic())
        {
            let end = ident_end(line, i + 1);
            out.push(i, end, TokenKind::Keyword);
            i = end;
            continue;
        }

        // Numbers (not the digits inside an identifier, which the identifier branch eats).
        if b.is_ascii_digit()
            || (b == b'.'
                && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)
                && at_word_start(line, i))
        {
            let end = number_end(line, i);
            out.push(i, end, TokenKind::Number);
            i = end;
            continue;
        }

        let c = char_at(line, i).unwrap_or(' ');
        if is_ident_start(c) {
            let end = ident_end(line, i);
            let word = &line[i..end];
            if let Some(string_end) = prefixed_string(spec, line, word, end) {
                out.push(i, string_end, TokenKind::String);
                i = string_end;
                continue;
            }
            if let Some(kind) = classify_word(spec, word) {
                out.push(i, end, kind);
            }
            i = end;
            continue;
        }

        i = char_end(line, i);
    }
}

/// Keyword, type or plain for an identifier.
fn classify_word(spec: &Spec, word: &str) -> Option<TokenKind> {
    let matches = |list: &[&str]| {
        if spec.case_insensitive {
            list.iter().any(|k| k.eq_ignore_ascii_case(word))
        } else {
            list.contains(&word)
        }
    };
    let capitalized = spec.capitalized_types
        && word.starts_with(|c: char| c.is_uppercase())
        && word.chars().any(|c| c.is_lowercase());
    if matches(spec.keywords) {
        Some(TokenKind::Keyword)
    } else if matches(spec.types) || capitalized {
        Some(TokenKind::Type)
    } else {
        None
    }
}

/// A string that starts with an identifier prefix: Python `f"…"`/`rb'…'`, Rust `b"…"`,
/// `b'x'`, `r"…"`, `r#"…"#`, `br"…"`, `c"…"`. Returns the string's end.
fn prefixed_string(spec: &Spec, line: &str, word: &str, word_end: usize) -> Option<usize> {
    let bytes = line.as_bytes();
    let next = *bytes.get(word_end)?;
    if spec.rust {
        match word {
            "r" | "br" | "cr" if next == b'"' || next == b'#' => {
                let hashes = line[word_end..].bytes().take_while(|b| *b == b'#').count();
                if bytes.get(word_end + hashes) != Some(&b'"') {
                    return None;
                }
                let closing = format!("\"{}", "#".repeat(hashes));
                let body = word_end + hashes + 1;
                return Some(
                    line[body..]
                        .find(&closing)
                        .map_or(line.len(), |p| body + p + closing.len()),
                );
            }
            "b" | "c" if next == b'"' => return Some(string_end(line, word_end, b'"', true)),
            "b" if next == b'\'' => return Some(string_end(line, word_end, b'\'', true)),
            _ => return None,
        }
    }
    if !spec.string_prefixes.contains(&word) {
        return None;
    }
    let rest = &line[word_end..];
    if spec.triple_quotes && (rest.starts_with("\"\"\"") || rest.starts_with("'''")) {
        return Some(triple_end(line, word_end));
    }
    if spec.quotes.contains(&next) {
        let raw = word.contains(['r', 'R']);
        return Some(string_end(line, word_end, next, !raw));
    }
    None
}

/// The end of a `"""`/`'''` string opening at `i` (the line end when it continues).
fn triple_end(line: &str, i: usize) -> usize {
    let delim = &line[i..i + 3];
    line[i + 3..]
        .find(delim)
        .map_or(line.len(), |p| i + 3 + p + 3)
}

/// Rust `'`: a char literal (`'a'`, `'\n'`, `'\u{1F600}'`) is a string; `'a` without a closing
/// quote is a lifetime or label, coloured as a type. Returns where to continue.
fn rust_quote(line: &str, i: usize, out: &mut Spans) -> usize {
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

/// The end of `#[ … ]`: the bracket that balances the first `[`, or the line end.
fn bracket_end(line: &str, i: usize) -> usize {
    let mut depth = 0usize;
    let bytes = line.as_bytes();
    let mut j = i;
    while j < bytes.len() {
        match bytes[j] {
            b'[' => depth += 1,
            b']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return j + 1;
                }
            }
            b'"' => {
                j = string_end(line, j, b'"', true);
                continue;
            }
            _ => {}
        }
        j = char_end(line, j);
    }
    line.len()
}

/// The end of a `$` variable starting at `i`: `${…}`, `$(…)` (just `$(` is coloured, its
/// contents are tokenized normally), `$name`, `$1`, `$@`, `$?`, `$$`, `$#`.
fn variable_end(line: &str, i: usize) -> usize {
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

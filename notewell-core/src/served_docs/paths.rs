//! The path rules of the served docs (`served_docs.rs`): which text may name a folder or a page
//! on this site, with no I/O.
//!
//! The text comes from the page's url, a manifest or a link, so anyone could have written it.
//! Rather than list what is dangerous (`//host`, `..`, backslashes, a query, an escape that
//! hides one of them), a path is accepted only when every segment is made of the characters of
//! [`segment_ok`]. An escape is decoded once, before the check, and `%` is not an accepted
//! character, so a doubly escaped path is refused too. An accepted path needs no escaping in a
//! url.

/// The longest path accepted, in bytes.
const MAX_PATH_BYTES: usize = 512;

/// Whether `segment` may be one part of a path: ASCII letters, digits, `.`, `_`, `~` and `-`,
/// but not empty, `.` or `..`.
pub fn segment_ok(segment: &str) -> bool {
    !matches!(segment, "" | "." | "..")
        && segment
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'~' | b'-'))
}

/// Whether `path` (already decoded) is a folder on this site: `/` or `/a/b/`.
pub fn is_site_folder(path: &str) -> bool {
    if path == "/" {
        return true;
    }
    path.len() <= MAX_PATH_BYTES
        && path
            .strip_prefix('/')
            .and_then(|rest| rest.strip_suffix('/'))
            .is_some_and(|inner| inner.split('/').all(segment_ok))
}

/// Whether `path` (already decoded) is a file below a folder: `a.md` or `a/b.md`.
pub fn is_relative_file(path: &str) -> bool {
    path.len() <= MAX_PATH_BYTES && path.split('/').all(segment_ok)
}

/// `text` with its `%XX` escapes decoded once; `None` when an escape is malformed or the result
/// is not UTF-8.
pub fn percent_decode(text: &str) -> Option<String> {
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let high = char::from(bytes.next()?).to_digit(16)?;
            let low = char::from(bytes.next()?).to_digit(16)?;
            out.push(u8::try_from(high * 16 + low).ok()?);
        } else {
            out.push(byte);
        }
    }
    String::from_utf8(out).ok()
}

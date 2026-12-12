//! Whether a text is exactly the text a file's bytes open as, without making that text: the
//! check a save makes before writing a mixed-ending file's original bytes back (`document.rs`,
//! `document/saved.rs`), split out of `encoding.rs` (800-line cap).
//!
//! [`decodes_to`] walks the bytes the way [`load`](super::load) does (the BOM detected and
//! skipped, `"\r\n"` and a lone `'\r'` read as `'\n'`, bytes that do not decode read as U+FFFD)
//! and compares what they give with the text as it goes, so it needs no copy of either. A hash
//! of the two would be cheaper to keep but can collide; writing the old bytes over an edit that
//! happens to collide loses the edit (CLAUDE.md, "Never lose or rewrite a user's file"), so the
//! answer here is exact.
//!
//! UTF-8 bodies are compared a piece at a time, each piece the bytes between two `'\r'`s,
//! as one slice comparison. `'\r'` and `'\n'` are ASCII, which never belongs to a multi-byte
//! sequence or to an invalid one, so lossy decoding piece by piece gives what lossy decoding
//! the whole body gives; a piece is decoded lossily only when its bytes are not the text's
//! up to a `'\n'` or the text's end. That boundary is what makes the piece valid UTF-8: an
//! invalid piece can still be a byte prefix of the text (`EF` or `EF BF` before the U+FFFD
//! `EF BF BD` it decodes to), but never one that ends at a character boundary.
//! UTF-16 bodies are decoded a character at a time and compared with the text's characters.

use super::{detect_bom, TextEncoding};

/// True when [`load`](super::load) of `bytes` gives exactly `text` (see the module header).
pub fn decodes_to(bytes: &[u8], text: &str) -> bool {
    let (encoding, body) = detect_bom(bytes);
    match encoding {
        TextEncoding::Utf8 | TextEncoding::Utf8Bom => utf8_decodes_to(body, text),
        TextEncoding::Utf16Le | TextEncoding::Utf16Be => {
            utf16_decodes_to(body, encoding == TextEncoding::Utf16Le, text)
        }
    }
}

/// A UTF-8 body against `text`, a piece between `'\r'`s at a time.
fn utf8_decodes_to(body: &[u8], text: &str) -> bool {
    let text = text.as_bytes();
    let (mut read, mut at) = (0, 0);
    loop {
        let rest = &body[read..];
        let piece_len = rest.iter().position(|&b| b == b'\r').unwrap_or(rest.len());
        let piece = &rest[..piece_len];
        match piece_matches(piece, &text[at..]) {
            Some(used) => at += used,
            None => return false,
        }
        read += piece_len;
        if read == body.len() {
            return at == text.len();
        }
        // A '\r', alone or before a '\n', is a '\n' in the text.
        read += 1;
        if body.get(read) == Some(&b'\n') {
            read += 1;
        }
        if text.get(at) != Some(&b'\n') {
            return false;
        }
        at += 1;
    }
}

/// Whether `text` starts with what `piece` (bytes with no `'\r'`) decodes to, and if so how
/// many bytes of `text` that is.
fn piece_matches(piece: &[u8], text: &[u8]) -> Option<usize> {
    if text.starts_with(piece) && matches!(text.get(piece.len()), None | Some(b'\n')) {
        // The text is UTF-8 and the piece ends where the text has a break or ends, so the
        // piece is valid UTF-8 and decodes to itself. Without that boundary check an invalid
        // piece ending in `EF` or `EF BF` would pass as a prefix of a U+FFFD's `EF BF BD`;
        // such a piece, and a valid one followed by anything else, is left to the lossy
        // comparison below, which reads a valid piece as itself too.
        return Some(piece.len());
    }
    // Bytes that do not decode are read as U+FFFD, as `String::from_utf8_lossy` reads them.
    let mut at = 0;
    for chunk in piece.utf8_chunks() {
        let valid = chunk.valid().as_bytes();
        if !text[at..].starts_with(valid) {
            return None;
        }
        at += valid.len();
        if !chunk.invalid().is_empty() {
            let replacement = "\u{FFFD}".as_bytes();
            if !text[at..].starts_with(replacement) {
                return None;
            }
            at += replacement.len();
        }
    }
    Some(at)
}

/// A UTF-16 body against `text`, a character at a time, as `decode_utf16` and the line-break
/// pass of [`load`](super::load) read it (an unpaired surrogate and an odd last byte are each
/// a U+FFFD).
fn utf16_decodes_to(body: &[u8], little_endian: bool, text: &str) -> bool {
    let units = body.as_chunks::<2>().0.iter().map(|pair| {
        if little_endian {
            u16::from_le_bytes([pair[0], pair[1]])
        } else {
            u16::from_be_bytes([pair[0], pair[1]])
        }
    });
    let decoded = char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER));
    let odd = (!body.len().is_multiple_of(2)).then_some(char::REPLACEMENT_CHARACTER);
    let mut decoded = decoded.chain(odd).peekable();
    let mut text = text.chars();
    while let Some(c) = decoded.next() {
        let c = if c == '\r' {
            if decoded.peek() == Some(&'\n') {
                decoded.next();
            }
            '\n'
        } else {
            c
        };
        if text.next() != Some(c) {
            return false;
        }
    }
    text.next().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoding::{encode, load, LineEnding};

    /// Files of every kind `load` opens, valid and not.
    fn samples() -> Vec<Vec<u8>> {
        let mut out: Vec<Vec<u8>> = vec![
            b"".to_vec(),
            b"plain\nlf\n".to_vec(),
            b"crlf\r\nfile\r\n".to_vec(),
            b"cr\rfile\r".to_vec(),
            b"mixed\r\none\ntwo\rthree".to_vec(),
            b"\r".to_vec(),
            b"\r\n".to_vec(),
            b"\r\r\n\n\r".to_vec(),
            b"\xEF\xBB\xBFbom\r\nfile\n".to_vec(),
            b"\xEF\xBB\xBF".to_vec(),
            b"bad \xC3 utf8\r\nok\n".to_vec(),
            b"bad \xC3\r\nbefore a break\n".to_vec(),
            b"\xE2\x82\r\xFF\xFE\n\xC3".to_vec(),
            // Invalid bytes that are a prefix of U+FFFD's own encoding (`EF BF BD`).
            b"\xEF".to_vec(),
            b"x\xEF\r\n".to_vec(),
            b"\xEF\xBF\r".to_vec(),
            b"\xEF\xBF".to_vec(),
            "caf\u{e9} \u{1F642}\r\nx\n".as_bytes().to_vec(),
            vec![0xFF, 0xFE, 0x3D, 0xD8, b'\r', 0, b'a', 0],
            vec![0xFF, 0xFE, b'a', 0, b'\r', 0, b'\n', 0, b'b'],
            vec![0xFE, 0xFF, 0, b'\r', 0, b'x', 0, b'\n'],
        ];
        for encoding in [TextEncoding::Utf16Le, TextEncoding::Utf16Be] {
            for ending in [LineEnding::Lf, LineEnding::CrLf, LineEnding::Cr] {
                out.push(encode("x\ny \u{e9}\n\u{1F642}\n", encoding, ending));
            }
        }
        out
    }

    #[test]
    fn the_loaded_text_is_what_the_bytes_decode_to() {
        for bytes in samples() {
            let text = load(bytes.clone(), LineEnding::Lf).decoded.text;
            assert!(decodes_to(&bytes, &text), "{bytes:?} -> {text:?}");
        }
    }

    #[test]
    fn any_other_text_is_not() {
        for bytes in samples() {
            let text = load(bytes.clone(), LineEnding::Lf).decoded.text;
            let mut others = vec![format!("{text}x"), format!("x{text}"), format!("{text}\n")];
            let chars: Vec<char> = text.chars().collect();
            for i in 0..chars.len() {
                let mut shorter = chars.clone();
                shorter.remove(i);
                others.push(shorter.iter().collect());
                for c in ['a', '\n', '\r', '\u{FFFD}', '\u{e9}'] {
                    if chars[i] != c {
                        let mut changed = chars.clone();
                        changed[i] = c;
                        others.push(changed.iter().collect());
                    }
                }
            }
            for other in others {
                assert!(!decodes_to(&bytes, &other), "{bytes:?} is not {other:?}");
            }
        }
    }

    /// A xorshift64 generator: deterministic, no dependency.
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }

        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
    }

    #[test]
    fn random_bytes_decode_to_their_loaded_text() {
        // Weighted toward line breaks, the bytes of U+FFFD (`EF BF BD`) and other lead and
        // continuation bytes, where a piece's bytes can be a prefix of the text's without
        // decoding to it.
        const BYTES: &[u8] = &[
            b'\r', b'\r', b'\n', b'\n', 0xEF, 0xEF, 0xBF, 0xBF, 0xBD, 0xBD, 0xBB, 0xC3, 0xE2, 0x82,
            0xF0, 0x9F, 0x80, 0xFF, 0xFE, 0xC0, b'a', b'x', 0,
        ];
        let boms: [&[u8]; 4] = [b"", b"\xEF\xBB\xBF", b"\xFF\xFE", b"\xFE\xFF"];
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        for _ in 0..20_000 {
            let mut bytes = boms[rng.below(boms.len())].to_vec();
            for _ in 0..rng.below(12) {
                bytes.push(BYTES[rng.below(BYTES.len())]);
            }
            let text = load(bytes.clone(), LineEnding::Lf).decoded.text;
            assert!(decodes_to(&bytes, &text), "{bytes:?} -> {text:?}");
        }
    }

    #[test]
    fn a_same_length_text_that_shares_a_fingerprint_is_not() {
        // A real FNV-1a-64 collision (`fingerprint.rs`): the comparison is of the text itself.
        let bytes = b"VAGvImv8qwO\r\nx\ny\r\n";
        assert!(decodes_to(bytes, "VAGvImv8qwO\nx\ny\n"));
        assert!(!decodes_to(bytes, "1fITXphKU1B\nx\ny\n"));
    }
}

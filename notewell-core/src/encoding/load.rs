//! Opening a file's bytes as the editor's text with as few copies as the file allows: the half
//! of [`decode`](super::decode) a document opens with (`document.rs`), split out of
//! `encoding.rs` (800-line cap).
//!
//! [`load`] takes the bytes as read, ideally into a buffer already as large as the editor's
//! buffer will be (`Platform::read_file_with_capacity`, sized by `agg_gui::text_buffer_capacity`),
//! and makes the text in that same buffer:
//!
//! - UTF-8, with or without a BOM: the line breaks are counted first (counting loops the
//!   compiler vectorises), then one pass over the bytes fingerprints them, digests the text,
//!   moves the text over the BOM and turns `"\r\n"` and a lone `'\r'` into `'\n'`, in place
//!   (the text is never longer than the bytes). A file without a BOM or a `'\r'` is its own text,
//!   so that pass only fingerprints and digests it. The buffer is then checked as UTF-8 and
//!   becomes the text without a copy. Removing a `'\r'` before a `'\n'` or making a lone `'\r'` a `'\n'`
//!   changes no byte next to a multi-byte character into another, so the text is valid exactly
//!   when the file's bytes are.
//! - UTF-16: the text is a new buffer (it is not the bytes); the same pass normalises its breaks
//!   in place.
//!
//! A file with mixed endings keeps its bytes for an unedited save (`document.rs`): for UTF-8
//! that is the one copy of the file made here, taken before the text is made in the buffer.
//! Bytes that are not valid UTF-8 are shown lossily (a copy), as [`decode`](super::decode) does.
//!
//! The file's bytes get the stable FNV [`Fingerprint`] the session stores; the text gets the
//! keyed [`TextDigest`] the document's unsaved-changes mark compares (`text_digest.rs`). The
//! digest is taken a block of [`DIGEST_BLOCK`] bytes at a time, of text the pass has just made
//! and is still in the cache, as SipHash runs fastest on long pieces.

use super::{detect_bom, Decoded, LineEnding, TextEncoding, INVALID_UTF8_REASON};
use crate::fingerprint::{Fingerprint, FingerprintBuilder};
use crate::text_digest::{TextDigest, TextDigestBuilder};

/// The bytes of text digested at a time (see the module header).
const DIGEST_BLOCK: usize = 64 * 1024;

/// A file's bytes opened as text ([`load`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loaded {
    /// The text and everything needed to write it back.
    pub decoded: Decoded,
    /// The fingerprint of the file's bytes.
    pub fingerprint: Fingerprint,
    /// The digest of `decoded.text`.
    pub text_digest: TextDigest,
    /// The file's bytes, kept for a file with mixed line endings only.
    pub original: Option<Vec<u8>>,
}

/// Open `bytes` as text (see the module header). `default_ending` is as for
/// [`decode`](super::decode), whose results this gives.
pub fn load(mut bytes: Vec<u8>, default_ending: LineEnding) -> Loaded {
    let (encoding, body) = detect_bom(&bytes);
    let bom = bytes.len() - body.len();
    match encoding {
        TextEncoding::Utf8 | TextEncoding::Utf8Bom => {
            let stats = count_endings(&bytes[bom..]);
            let original = stats.mixed().then(|| bytes.clone());
            let mut file = FingerprintBuilder::new();
            file.write(&bytes[..bom]);
            let text_digest = normalize_in_place(&mut bytes, bom, Some(&mut file), stats.cr > 0);
            let (text, text_digest, reason) = match String::from_utf8(bytes) {
                Ok(text) => (text, text_digest, None),
                Err(err) => {
                    let lossy = String::from_utf8_lossy(err.as_bytes()).into_owned();
                    let digest = TextDigest::of(lossy.as_bytes());
                    (lossy, digest, Some(INVALID_UTF8_REASON))
                }
            };
            let text = with_headroom(text);
            Loaded {
                decoded: decoded(text, encoding, stats, default_ending, reason),
                fingerprint: file.finish(),
                text_digest,
                original,
            }
        }
        TextEncoding::Utf16Le | TextEncoding::Utf16Be => {
            let fingerprint = Fingerprint::of(&bytes);
            let capacity = agg_gui::text_buffer_capacity(body.len() / 2);
            let (text, reason) =
                super::decode_utf16(body, encoding == TextEncoding::Utf16Le, capacity);
            let mut text = text.into_bytes();
            let stats = count_endings(&text);
            let text_digest = normalize_in_place(&mut text, 0, None, stats.cr > 0);
            // Only '\r' bytes were removed or replaced: the text is still UTF-8.
            let text = match String::from_utf8(text) {
                Ok(text) => text,
                Err(err) => String::from_utf8_lossy(err.as_bytes()).into_owned(),
            };
            let original = stats.mixed().then_some(bytes);
            Loaded {
                decoded: decoded(with_headroom(text), encoding, stats, default_ending, reason),
                fingerprint,
                text_digest,
                original,
            }
        }
    }
}

/// `text` with the room the editor's buffer keeps (no copy when the buffer has it already).
fn with_headroom(mut text: String) -> String {
    agg_gui::reserve_text_headroom(&mut text);
    text
}

fn decoded(
    text: String,
    encoding: TextEncoding,
    stats: EndingStats,
    default_ending: LineEnding,
    reason: Option<&'static str>,
) -> Decoded {
    Decoded {
        text,
        encoding,
        line_ending: stats.majority(default_ending),
        mixed_endings: stats.mixed(),
        read_only: reason.is_some(),
        read_only_reason: reason.map(str::to_owned),
    }
}

/// Line-break counts of a text or a file body.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct EndingStats {
    pub(super) crlf: usize,
    pub(super) lf: usize,
    pub(super) lone_cr: usize,
    /// Every `'\r'`, in pairs or alone.
    pub(super) cr: usize,
}

impl EndingStats {
    fn kinds(&self) -> [(LineEnding, usize); 3] {
        [
            (LineEnding::Lf, self.lf),
            (LineEnding::CrLf, self.crlf),
            (LineEnding::Cr, self.lone_cr),
        ]
    }

    /// Two or more kinds of break.
    pub(super) fn mixed(&self) -> bool {
        self.kinds().iter().filter(|&&(_, n)| n > 0).count() > 1
    }

    /// The most common ending, or `default_ending` when there are no breaks or it ties for the
    /// most (other ties prefer LF, then CRLF).
    pub(super) fn majority(&self, default_ending: LineEnding) -> LineEnding {
        let counts = self.kinds();
        let most = counts.iter().map(|&(_, n)| n).max().unwrap_or(0);
        if most == 0 || counts.contains(&(default_ending, most)) {
            return default_ending;
        }
        counts
            .iter()
            .find(|&&(_, n)| n == most)
            .map_or(default_ending, |&(ending, _)| ending)
    }
}

/// Count the line breaks of `bytes`: the `'\n'` and `'\r'` bytes in one pass of byte-wide
/// vector code ([`count_two`]), and the pairs only when there is a `'\r'`.
pub(super) fn count_endings(bytes: &[u8]) -> EndingStats {
    let (newlines, cr) = count_two(bytes, b'\n', b'\r');
    let crlf = if cr == 0 {
        0
    } else {
        bytes.windows(2).filter(|w| w == b"\r\n").count()
    };
    EndingStats {
        crlf,
        lf: newlines - crlf,
        lone_cr: cr - crlf,
        cr,
    }
}

/// How many of `bytes` are `a` and how many are `b`. The bytes are counted in blocks of 255
/// into byte-wide sums, which the compiler turns into vector code adding a byte per lane (a
/// count per byte in a `usize` runs several times slower over a 100 MB file).
fn count_two(bytes: &[u8], a: u8, b: u8) -> (usize, usize) {
    let (mut total_a, mut total_b) = (0usize, 0usize);
    for block in bytes.chunks(255) {
        let (mut in_a, mut in_b) = (0u8, 0u8);
        for &byte in block {
            in_a += u8::from(byte == a);
            in_b += u8::from(byte == b);
        }
        total_a += usize::from(in_a);
        total_b += usize::from(in_b);
    }
    (total_a, total_b)
}

/// Make `bytes[from..]` the text at the start of `bytes`: every `"\r\n"` and lone `'\r'` a
/// `'\n'` (only when `has_cr`), the buffer truncated to it. In the same pass, `file` (a
/// fingerprint of the bytes before `from`) takes in the bytes from `from` on as they were, and
/// the text is digested a block at a time as it is made; the text's digest is returned. When
/// nothing moves (`from` is 0 and there is no `'\r'`) the text is the bytes, and each block is
/// fingerprinted and digested in turn.
fn normalize_in_place(
    bytes: &mut Vec<u8>,
    from: usize,
    file: Option<&mut FingerprintBuilder>,
    has_cr: bool,
) -> TextDigest {
    let mut text = TextDigestBuilder::new();
    if from == 0 && !has_cr {
        let mut file = file;
        for block in bytes.chunks(DIGEST_BLOCK) {
            if let Some(file) = file.as_deref_mut() {
                file.write(block);
            }
            text.write(block);
        }
        return text.finish();
    }
    let len = bytes.len();
    let (mut read, mut write, mut digested) = (from, 0, 0);
    match file {
        Some(file) => {
            while read < len {
                let b = bytes[read];
                file.push(b);
                read += 1;
                let out = if b == b'\r' {
                    if read < len && bytes[read] == b'\n' {
                        file.push(b'\n');
                        read += 1;
                    }
                    b'\n'
                } else {
                    b
                };
                bytes[write] = out;
                write += 1;
                if write - digested == DIGEST_BLOCK {
                    text.write(&bytes[digested..write]);
                    digested = write;
                }
            }
            text.write(&bytes[digested..write]);
            bytes.truncate(write);
            text.finish()
        }
        None => {
            while read < len {
                let b = bytes[read];
                read += 1;
                let out = if b == b'\r' {
                    if read < len && bytes[read] == b'\n' {
                        read += 1;
                    }
                    b'\n'
                } else {
                    b
                };
                bytes[write] = out;
                write += 1;
                if write - digested == DIGEST_BLOCK {
                    text.write(&bytes[digested..write]);
                    digested = write;
                }
            }
            text.write(&bytes[digested..write]);
            bytes.truncate(write);
            text.finish()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoding::{decode, encode};

    /// Every kind of file the module header names, and some edge cases.
    fn samples() -> Vec<Vec<u8>> {
        let mut out: Vec<Vec<u8>> = vec![
            b"".to_vec(),
            b"plain\nlf\n".to_vec(),
            b"crlf\r\nfile\r\n".to_vec(),
            b"cr\rfile\r".to_vec(),
            b"mixed\r\none\ntwo\rthree".to_vec(),
            b"\r".to_vec(),
            b"\r\n".to_vec(),
            b"ends in cr\r".to_vec(),
            b"\xEF\xBB\xBFbom\r\nfile\r\n".to_vec(),
            b"\xEF\xBB\xBFbom lf\n".to_vec(),
            b"\xEF\xBB\xBF".to_vec(),
            b"bad \xC3 utf8\r\n".to_vec(),
            b"bad \xC3\r\nbefore a break".to_vec(),
            "caf\u{e9} \u{1F642}\r\n".as_bytes().to_vec(),
            vec![0xFF, 0xFE, 0x3D, 0xD8, b'a', 0],
            vec![0xFF, 0xFE, b'a', 0, b'b'],
        ];
        for encoding in [TextEncoding::Utf16Le, TextEncoding::Utf16Be] {
            for ending in [LineEnding::Lf, LineEnding::CrLf, LineEnding::Cr] {
                out.push(encode("x\ny \u{e9}\n\u{1F642}", encoding, ending));
            }
        }
        out
    }

    #[test]
    fn load_gives_what_decode_gives() {
        for bytes in samples() {
            for default in [LineEnding::Lf, LineEnding::CrLf] {
                let loaded = load(bytes.clone(), default);
                assert_eq!(loaded.decoded, decode(&bytes, default), "{bytes:?}");
                assert_eq!(loaded.fingerprint, Fingerprint::of(&bytes), "{bytes:?}");
                assert_eq!(
                    loaded.text_digest,
                    TextDigest::of(loaded.decoded.text.as_bytes()),
                    "{bytes:?}"
                );
                assert_eq!(
                    loaded.original.as_deref(),
                    loaded.decoded.mixed_endings.then_some(&bytes[..]),
                    "{bytes:?}"
                );
            }
        }
    }

    #[test]
    fn a_file_read_with_room_becomes_the_text_without_a_copy() {
        for file in [
            &b"one\ntwo\n"[..],
            b"one\r\ntwo\r\n",
            b"\xEF\xBB\xBFone\r\n",
        ] {
            let mut bytes = Vec::with_capacity(agg_gui::text_buffer_capacity(1 << 16));
            bytes.extend_from_slice(file);
            let at = bytes.as_ptr();
            let loaded = load(bytes, LineEnding::Lf);
            assert_eq!(loaded.decoded.text.as_ptr(), at, "{file:?}");
            assert!(loaded.decoded.text.starts_with("one\n"));
        }
    }

    #[test]
    fn a_file_read_without_room_gets_it() {
        let text = "x\n".repeat(4096);
        let loaded = load(text.clone().into_bytes(), LineEnding::Lf);
        assert!(loaded.decoded.text.capacity() >= agg_gui::text_buffer_capacity(text.len()));
    }
}

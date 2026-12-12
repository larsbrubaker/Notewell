//! Byte-exact text decoding and encoding: file bytes to the editor's text and back.
//!
//! Notewell's promise is that a file opened and saved without edits comes back byte for byte
//! (CLAUDE.md, "Never lose or rewrite a user's file"). This module is the lossless half of that:
//!
//! - [`TextEncoding`] is detected from the byte-order mark (UTF-8 with BOM, UTF-16 LE/BE); no
//!   BOM means UTF-8. Bytes that do not decode are shown lossily and the result is flagged
//!   [`Decoded::read_only`] so the document refuses to save over the original.
//! - [`LineEnding`] is detected by majority. Text in memory always uses `'\n'`; [`encode`]
//!   writes the BOM and turns every `'\n'` back into the chosen ending. For a file with uniform
//!   endings `encode(decode(bytes))` is therefore `bytes` exactly, trailing newline included.
//! - A file whose breaks are all lone `'\r'` (classic Mac) is uniform [`LineEnding::Cr`].
//! - A file with mixed endings (two or more of CRLF, LF and lone CR) cannot round-trip through
//!   one ending, so [`Decoded::mixed_endings`] is set and `document.rs` keeps the original bytes and writes them
//!   back unchanged while the text is unedited.
//!
//! [`decode`] and [`encode`] work on whole copies, the plain statement of the format. Opening and
//! saving a document go through their streaming halves instead, which give the same results
//! without the copies: [`load`] makes the text in the buffer the file was read into
//! (`encoding/load.rs`), and [`write_encoded`] hands a writer the encoded text in chunks
//! (`encoding/stream.rs`); both fingerprint the file's bytes and the text as they go.
//! [`decodes_to`] tells whether a text is exactly what a file's bytes open as, without making
//! that text (`encoding/same.rs`), before a save writes a mixed-ending file's bytes back.

use serde::{Deserialize, Serialize};

mod load;
mod same;
mod stream;

pub use load::{load, Loaded};
pub use same::decodes_to;
pub use stream::{write_encoded, Written, CHUNK};

/// The reason shown for a file whose bytes are not valid in their detected encoding.
pub const INVALID_UTF8_REASON: &str = "Not valid UTF-8; opened read-only";

/// The reason shown for a UTF-16 file with an odd byte count or unpaired surrogates.
pub const INVALID_UTF16_REASON: &str = "Not valid UTF-16; opened read-only";

const UTF8_BOM: &[u8] = &[0xEF, 0xBB, 0xBF];
const UTF16LE_BOM: &[u8] = &[0xFF, 0xFE];
const UTF16BE_BOM: &[u8] = &[0xFE, 0xFF];

/// How a file's characters are stored on disk.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TextEncoding {
    /// UTF-8 without a byte-order mark (also the answer for files with no BOM).
    #[default]
    Utf8,
    /// UTF-8 starting with the `EF BB BF` byte-order mark.
    Utf8Bom,
    /// UTF-16 little-endian, starting with `FF FE`.
    Utf16Le,
    /// UTF-16 big-endian, starting with `FE FF`.
    Utf16Be,
}

impl TextEncoding {
    /// Every encoding, in the order a status-bar menu lists them.
    pub const ALL: [TextEncoding; 4] = [
        TextEncoding::Utf8,
        TextEncoding::Utf8Bom,
        TextEncoding::Utf16Le,
        TextEncoding::Utf16Be,
    ];

    /// The name the status bar shows.
    pub fn display_name(self) -> &'static str {
        match self {
            TextEncoding::Utf8 => "UTF-8",
            TextEncoding::Utf8Bom => "UTF-8 with BOM",
            TextEncoding::Utf16Le => "UTF-16 LE",
            TextEncoding::Utf16Be => "UTF-16 BE",
        }
    }

    /// The byte-order mark [`encode`] writes first (empty for plain UTF-8).
    pub fn bom(self) -> &'static [u8] {
        match self {
            TextEncoding::Utf8 => &[],
            TextEncoding::Utf8Bom => UTF8_BOM,
            TextEncoding::Utf16Le => UTF16LE_BOM,
            TextEncoding::Utf16Be => UTF16BE_BOM,
        }
    }
}

/// How lines end on disk. In memory every line ends in `'\n'`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LineEnding {
    /// `"\n"` (Unix, macOS).
    Lf,
    /// `"\r\n"` (Windows).
    CrLf,
    /// `"\r"` (classic Mac OS).
    Cr,
}

impl LineEnding {
    /// The ending new files use on this platform: CRLF on Windows, LF elsewhere.
    pub fn platform_default() -> LineEnding {
        if cfg!(windows) {
            LineEnding::CrLf
        } else {
            LineEnding::Lf
        }
    }

    /// The bytes written for one line break.
    pub fn as_str(self) -> &'static str {
        match self {
            LineEnding::Lf => "\n",
            LineEnding::CrLf => "\r\n",
            LineEnding::Cr => "\r",
        }
    }

    /// The name the status bar shows.
    pub fn display_name(self) -> &'static str {
        match self {
            LineEnding::Lf => "LF",
            LineEnding::CrLf => "CRLF",
            LineEnding::Cr => "CR",
        }
    }
}

/// The result of [`decode`]: the editor's text plus everything needed to write it back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decoded {
    /// The text with every line break as `'\n'`.
    pub text: String,
    /// The detected encoding.
    pub encoding: TextEncoding,
    /// The majority line ending, or the caller's default when there are no breaks or the
    /// default ties for the majority (other ties prefer LF, then CRLF).
    pub line_ending: LineEnding,
    /// The file mixes two or more of CRLF, LF and lone `'\r'`, so encoding the text with one
    /// ending would not reproduce it; the document keeps the original bytes for an unedited save.
    pub mixed_endings: bool,
    /// The bytes did not decode cleanly; `text` is a lossy rendering and must not be saved.
    pub read_only: bool,
    /// Why the document is read-only, for the status bar.
    pub read_only_reason: Option<String>,
}

/// Decode file bytes. `default_ending` is used when the file has no line breaks or ties for
/// the most common ending (pass [`LineEnding::platform_default`] outside tests).
pub fn decode(bytes: &[u8], default_ending: LineEnding) -> Decoded {
    let (encoding, body) = detect_bom(bytes);
    let (raw, reason) = match encoding {
        TextEncoding::Utf8 | TextEncoding::Utf8Bom => match std::str::from_utf8(body) {
            Ok(s) => (s.to_owned(), None),
            Err(_) => (
                String::from_utf8_lossy(body).into_owned(),
                Some(INVALID_UTF8_REASON),
            ),
        },
        TextEncoding::Utf16Le | TextEncoding::Utf16Be => {
            decode_utf16(body, encoding == TextEncoding::Utf16Le, body.len() / 2)
        }
    };
    let stats = count_endings(&raw);
    let counts = [
        (LineEnding::Lf, stats.lf),
        (LineEnding::CrLf, stats.crlf),
        (LineEnding::Cr, stats.lone_cr),
    ];
    let most = counts.iter().map(|&(_, n)| n).max().unwrap_or(0);
    let line_ending = if most == 0 || counts.contains(&(default_ending, most)) {
        default_ending
    } else {
        counts
            .iter()
            .find(|&&(_, n)| n == most)
            .map_or(default_ending, |&(ending, _)| ending)
    };
    let mixed_endings = counts.iter().filter(|&&(_, n)| n > 0).count() > 1;
    Decoded {
        text: normalize_breaks(&raw),
        encoding,
        line_ending,
        mixed_endings,
        read_only: reason.is_some(),
        read_only_reason: reason.map(str::to_owned),
    }
}

/// Encode `text` for disk: the encoding's BOM, then the text with every line break (`'\n'`,
/// and defensively `"\r\n"` or a lone `'\r'`) written as `line_ending`.
pub fn encode(text: &str, encoding: TextEncoding, line_ending: LineEnding) -> Vec<u8> {
    let normalized = normalize_breaks(text);
    let with_endings = match line_ending {
        LineEnding::Lf => normalized,
        LineEnding::CrLf => normalized.replace('\n', "\r\n"),
        LineEnding::Cr => normalized.replace('\n', "\r"),
    };
    let mut out = Vec::with_capacity(with_endings.len() + 3);
    out.extend_from_slice(encoding.bom());
    match encoding {
        TextEncoding::Utf8 | TextEncoding::Utf8Bom => {
            out.extend_from_slice(with_endings.as_bytes())
        }
        TextEncoding::Utf16Le => {
            for unit in with_endings.encode_utf16() {
                out.extend_from_slice(&unit.to_le_bytes());
            }
        }
        TextEncoding::Utf16Be => {
            for unit in with_endings.encode_utf16() {
                out.extend_from_slice(&unit.to_be_bytes());
            }
        }
    }
    out
}

/// Split off a byte-order mark: the encoding it names and the bytes after it.
/// Known limitation: UTF-16 without a BOM is not detected (it decodes as UTF-8, usually
/// invalid, so it opens read-only).
pub(super) fn detect_bom(bytes: &[u8]) -> (TextEncoding, &[u8]) {
    if let Some(rest) = bytes.strip_prefix(UTF8_BOM) {
        (TextEncoding::Utf8Bom, rest)
    } else if let Some(rest) = bytes.strip_prefix(UTF16LE_BOM) {
        (TextEncoding::Utf16Le, rest)
    } else if let Some(rest) = bytes.strip_prefix(UTF16BE_BOM) {
        (TextEncoding::Utf16Be, rest)
    } else {
        (TextEncoding::Utf8, bytes)
    }
}

/// Decode UTF-16 code units into a string of `capacity` bytes (more if it needs them); an odd
/// trailing byte or an unpaired surrogate gives a lossy text and the read-only reason.
fn decode_utf16(
    body: &[u8],
    little_endian: bool,
    capacity: usize,
) -> (String, Option<&'static str>) {
    let units = body.as_chunks::<2>().0.iter().map(|pair| {
        if little_endian {
            u16::from_le_bytes([pair[0], pair[1]])
        } else {
            u16::from_be_bytes([pair[0], pair[1]])
        }
    });
    let mut text = String::with_capacity(capacity);
    let mut valid = body.len().is_multiple_of(2);
    for decoded in char::decode_utf16(units) {
        match decoded {
            Ok(c) => text.push(c),
            Err(_) => {
                valid = false;
                text.push(char::REPLACEMENT_CHARACTER);
            }
        }
    }
    if !body.len().is_multiple_of(2) {
        text.push(char::REPLACEMENT_CHARACTER);
    }
    (
        text,
        if valid {
            None
        } else {
            Some(INVALID_UTF16_REASON)
        },
    )
}

/// Line-break counts of a decoded text.
struct EndingStats {
    crlf: usize,
    lf: usize,
    lone_cr: usize,
}

fn count_endings(text: &str) -> EndingStats {
    let bytes = text.as_bytes();
    let mut stats = EndingStats {
        crlf: 0,
        lf: 0,
        lone_cr: 0,
    };
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\r' if bytes.get(i + 1) == Some(&b'\n') => {
                stats.crlf += 1;
                i += 1;
            }
            b'\r' => stats.lone_cr += 1,
            b'\n' => stats.lf += 1,
            _ => {}
        }
        i += 1;
    }
    stats
}

/// Turn `"\r\n"` and lone `'\r'` into `'\n'`. Borrow-free fast path when there is no `'\r'`.
fn normalize_breaks(text: &str) -> String {
    if !text.contains('\r') {
        return text.to_owned();
    }
    text.replace("\r\n", "\n").replace('\r', "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uniform_files_round_trip() {
        for bytes in [
            &b"a\nb\n"[..],
            b"a\r\nb\r\n",
            b"no newline",
            b"",
            b"\xEF\xBB\xBFbom\r\n",
        ] {
            let d = decode(bytes, LineEnding::Lf);
            assert!(!d.mixed_endings);
            assert_eq!(encode(&d.text, d.encoding, d.line_ending), bytes);
        }
    }

    #[test]
    fn ties_and_no_breaks_use_the_default() {
        assert_eq!(decode(b"x", LineEnding::CrLf).line_ending, LineEnding::CrLf);
        assert_eq!(decode(b"x", LineEnding::Lf).line_ending, LineEnding::Lf);
        let tie = decode(b"a\r\nb\n", LineEnding::CrLf);
        assert_eq!(tie.line_ending, LineEnding::CrLf);
        assert!(tie.mixed_endings);
    }

    #[test]
    fn lone_cr_counts_as_mixed() {
        let d = decode(b"a\rb\n", LineEnding::Lf);
        assert!(d.mixed_endings);
        assert_eq!(d.text, "a\nb\n");
    }

    #[test]
    fn lone_cr_files_are_uniform_cr() {
        let d = decode(b"a\rb\r", LineEnding::Lf);
        assert!(!d.mixed_endings);
        assert_eq!(d.line_ending, LineEnding::Cr);
        assert_eq!(d.text, "a\nb\n");
        assert_eq!(encode(&d.text, d.encoding, d.line_ending), b"a\rb\r");
        assert_eq!(LineEnding::Cr.display_name(), "CR");
        assert_eq!(LineEnding::Cr.as_str(), "\r");
        // Blank lines are runs of lone CRs, not CRLF.
        let blank = decode(b"a\r\rb", LineEnding::CrLf);
        assert_eq!(blank.line_ending, LineEnding::Cr);
        assert!(!blank.mixed_endings);
        assert_eq!(
            encode(&blank.text, blank.encoding, LineEnding::Cr),
            b"a\r\rb"
        );
        // UTF-16 too.
        let utf16 = encode("x\ny\n", TextEncoding::Utf16Le, LineEnding::Cr);
        let back = decode(&utf16, LineEnding::Lf);
        assert_eq!(back.line_ending, LineEnding::Cr);
        assert_eq!(encode(&back.text, back.encoding, back.line_ending), utf16);
    }

    #[test]
    fn bom_only_files_round_trip() {
        for encoding in TextEncoding::ALL {
            let bytes = encoding.bom().to_vec();
            let d = decode(&bytes, LineEnding::CrLf);
            assert_eq!(d.encoding, encoding, "{encoding:?}");
            assert_eq!(d.text, "");
            assert!(!d.read_only && !d.mixed_endings);
            assert_eq!(encode(&d.text, d.encoding, d.line_ending), bytes);
        }
    }

    #[test]
    fn a_lone_crlf_round_trips() {
        for default in [LineEnding::Lf, LineEnding::CrLf, LineEnding::Cr] {
            let d = decode(b"\r\n", default);
            assert_eq!(d.line_ending, LineEnding::CrLf);
            assert!(!d.mixed_endings);
            assert_eq!(d.text, "\n");
            assert_eq!(encode(&d.text, d.encoding, d.line_ending), b"\r\n");
        }
    }

    #[test]
    fn unpaired_utf16_surrogates_are_read_only() {
        // A high surrogate followed by an ordinary letter, in both byte orders.
        let le = [0xFF, 0xFE, 0x3D, 0xD8, b'a', 0];
        let be = [0xFE, 0xFF, 0xD8, 0x3D, 0, b'a'];
        for bytes in [&le[..], &be[..]] {
            let d = decode(bytes, LineEnding::Lf);
            assert!(d.read_only);
            assert_eq!(d.read_only_reason.as_deref(), Some(INVALID_UTF16_REASON));
            assert!(d.text.contains(char::REPLACEMENT_CHARACTER));
        }
        // A lone low surrogate at the end.
        let d = decode(&[0xFF, 0xFE, b'a', 0, 0x00, 0xDC], LineEnding::Lf);
        assert!(d.read_only);
    }

    #[test]
    fn odd_utf16_is_read_only() {
        let d = decode(&[0xFF, 0xFE, b'a', 0, b'b'], LineEnding::Lf);
        assert!(d.read_only);
        assert_eq!(d.read_only_reason.as_deref(), Some(INVALID_UTF16_REASON));
    }
}

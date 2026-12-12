//! Writing the editor's text to a file without a copy of it: the half of
//! [`encode`](super::encode) a save streams through (`document.rs`, `Platform::write_file_with`),
//! split out of `encoding.rs` (800-line cap).
//!
//! [`write_encoded`] walks the text once and hands the writer the BOM, then the encoded bytes in
//! chunks of [`CHUNK`] bytes, each line break written as the chosen ending (a `'\n'`, and
//! defensively a `"\r\n"` or a lone `'\r'`, as [`encode`](super::encode) treats them). In the
//! same pass it fingerprints the bytes written (the document's base, `fingerprint.rs`) and
//! digests the text (what the document's unsaved-changes mark compares later texts with,
//! `text_digest.rs`), the text a chunk's worth at a time. UTF-8 text with no `'\r'` saved with
//! LF is written as it is, in chunks of itself, each fingerprinted and digested in turn.

use std::io::{self, Write};

use super::{LineEnding, TextEncoding};
use crate::fingerprint::{Fingerprint, FingerprintBuilder};
use crate::text_digest::{TextDigest, TextDigestBuilder};

/// The bytes handed to the writer at a time.
pub const CHUNK: usize = 64 * 1024;

/// What [`write_encoded`] wrote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Written {
    /// The fingerprint of every byte written.
    pub fingerprint: Fingerprint,
    /// The digest of the text.
    pub text_digest: TextDigest,
}

/// Write `text` to `out` as `encoding` with `line_ending` (see the module header): the same
/// bytes [`encode`](super::encode) makes, without making them all at once.
pub fn write_encoded(
    text: &str,
    encoding: TextEncoding,
    line_ending: LineEnding,
    out: &mut dyn Write,
) -> io::Result<Written> {
    let bom = encoding.bom();
    out.write_all(bom)?;
    let mut file = FingerprintBuilder::new();
    file.write(bom);
    let mut chunk = Chunk {
        bytes: Vec::with_capacity(CHUNK + 8),
        file,
        out,
    };
    let text_digest = match encoding {
        TextEncoding::Utf8 | TextEncoding::Utf8Bom => {
            let as_is = line_ending == LineEnding::Lf && !text.as_bytes().contains(&b'\r');
            if as_is && bom.is_empty() {
                let mut digest = TextDigestBuilder::new();
                for piece in text.as_bytes().chunks(CHUNK) {
                    chunk.file.write(piece);
                    digest.write(piece);
                    chunk.out.write_all(piece)?;
                }
                return Ok(Written {
                    fingerprint: chunk.file.finish(),
                    text_digest: digest.finish(),
                });
            }
            write_utf8(text, line_ending, &mut chunk)?
        }
        TextEncoding::Utf16Le | TextEncoding::Utf16Be => {
            write_utf16(
                text,
                encoding == TextEncoding::Utf16Le,
                line_ending,
                &mut chunk,
            )?;
            TextDigest::of(text.as_bytes())
        }
    };
    chunk.flush()?;
    Ok(Written {
        fingerprint: chunk.file.finish(),
        text_digest,
    })
}

/// The bytes on their way to the writer, and the fingerprint of every byte so far.
struct Chunk<'a> {
    bytes: Vec<u8>,
    file: FingerprintBuilder,
    out: &'a mut dyn Write,
}

impl Chunk<'_> {
    #[inline]
    fn push(&mut self, byte: u8) {
        self.file.push(byte);
        self.bytes.push(byte);
    }

    /// Hand the bytes over when a chunk's worth is waiting.
    #[inline]
    fn maybe_flush(&mut self) -> io::Result<()> {
        if self.bytes.len() >= CHUNK {
            self.flush()?;
        }
        Ok(())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.out.write_all(&self.bytes)?;
        self.bytes.clear();
        Ok(())
    }
}

/// The UTF-8 bytes of `text` with each break as `line_ending`; returns the text's digest,
/// taken a [`CHUNK`] of text at a time behind the walk.
fn write_utf8(
    text: &str,
    line_ending: LineEnding,
    chunk: &mut Chunk<'_>,
) -> io::Result<TextDigest> {
    let ending = line_ending.as_str().as_bytes();
    let mut digest = TextDigestBuilder::new();
    let bytes = text.as_bytes();
    let (mut i, mut digested) = (0, 0);
    while i < bytes.len() {
        let b = bytes[i];
        i += 1;
        match b {
            b'\r' => {
                if bytes.get(i) == Some(&b'\n') {
                    i += 1;
                }
                ending.iter().for_each(|&e| chunk.push(e));
            }
            b'\n' => ending.iter().for_each(|&e| chunk.push(e)),
            _ => chunk.push(b),
        }
        chunk.maybe_flush()?;
        if i - digested >= CHUNK {
            digest.write(&bytes[digested..i]);
            digested = i;
        }
    }
    digest.write(&bytes[digested..]);
    Ok(digest.finish())
}

/// The UTF-16 code units of `text` with each break as `line_ending`, in the byte order asked.
fn write_utf16(
    text: &str,
    little_endian: bool,
    line_ending: LineEnding,
    chunk: &mut Chunk<'_>,
) -> io::Result<()> {
    let mut units = [0u16; 2];
    let mut push_char = |chunk: &mut Chunk<'_>, c: char| {
        for unit in c.encode_utf16(&mut units).iter() {
            let pair = if little_endian {
                unit.to_le_bytes()
            } else {
                unit.to_be_bytes()
            };
            chunk.push(pair[0]);
            chunk.push(pair[1]);
        }
    };
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                line_ending
                    .as_str()
                    .chars()
                    .for_each(|e| push_char(chunk, e));
            }
            '\n' => line_ending
                .as_str()
                .chars()
                .for_each(|e| push_char(chunk, e)),
            _ => push_char(chunk, c),
        }
        chunk.maybe_flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A writer that keeps every piece it is handed, to see the chunks.
    #[derive(Default)]
    struct Pieces(Vec<Vec<u8>>);

    impl Write for Pieces {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.push(buf.to_vec());
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_large_text_streams_in_chunks_and_fingerprints_what_it_wrote() {
        let text = "line \u{e9}\u{1F642} of text\n".repeat(20_000) + "last\r\nlone\r";
        for encoding in TextEncoding::ALL {
            for ending in [LineEnding::Lf, LineEnding::CrLf, LineEnding::Cr] {
                let mut pieces = Pieces::default();
                let written = write_encoded(&text, encoding, ending, &mut pieces).expect("writes");
                let largest = pieces.0.iter().map(Vec::len).max().unwrap_or(0);
                assert!(largest <= CHUNK + 8, "{encoding:?} {ending:?}: {largest}");
                let bytes = pieces.0.concat();
                assert_eq!(bytes, super::super::encode(&text, encoding, ending));
                assert_eq!(written.fingerprint, Fingerprint::of(&bytes));
                assert_eq!(written.text_digest, TextDigest::of(text.as_bytes()));
            }
        }
    }

    #[test]
    fn lf_text_is_written_as_it_is() {
        let text = "a\nb\n".repeat(50_000);
        let mut pieces = Pieces::default();
        let written =
            write_encoded(&text, TextEncoding::Utf8, LineEnding::Lf, &mut pieces).expect("w");
        assert_eq!(pieces.0.concat(), text.as_bytes());
        assert_eq!(written.fingerprint, Fingerprint::of(text.as_bytes()));
        assert_eq!(written.text_digest, TextDigest::of(text.as_bytes()));
    }

    #[test]
    fn a_failed_write_is_reported() {
        struct Full;
        impl Write for Full {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::Error::other("disk full"))
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let text = "x\n".repeat(100_000);
        for encoding in TextEncoding::ALL {
            let result = write_encoded(&text, encoding, LineEnding::CrLf, &mut Full);
            assert!(result.is_err(), "{encoding:?}");
        }
    }
}

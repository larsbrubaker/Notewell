//! Large texts through `Document` byte for byte: a text of megabytes in every encoding and line
//! ending opens, saves unedited to the same bytes, and saves edited to the bytes
//! `encoding::encode` makes, while the save reaches the platform in chunks
//! (`Platform::write_file_with`, `encoding/stream.rs`) rather than as one copy of the file, and
//! the document is clean after it and opens again to the same text.

use std::cell::RefCell;
use std::io;
use std::path::{Path, PathBuf};

use notewell_core::document::Document;
use notewell_core::encoding::{self, LineEnding, TextEncoding, CHUNK};
use notewell_core::fingerprint::Fingerprint;
use notewell_core::platform::MemoryPlatform;
use notewell_core::{DirEntry, FileStamp, Platform};

/// A [`MemoryPlatform`] whose streamed writes are kept as the pieces they came in.
struct Streaming {
    files: MemoryPlatform,
    pieces: RefCell<Vec<usize>>,
}

/// A writer that keeps the bytes and the size of every piece.
struct Gather<'a> {
    bytes: Vec<u8>,
    pieces: &'a RefCell<Vec<usize>>,
}

impl io::Write for Gather<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.pieces.borrow_mut().push(buf.len());
        self.bytes.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Platform for Streaming {
    fn read_file(&self, path: &Path) -> io::Result<Vec<u8>> {
        self.files.read_file(path)
    }

    fn write_file(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        self.files.write_file(path, bytes)
    }

    fn write_file_with(
        &self,
        path: &Path,
        write: &mut dyn FnMut(&mut dyn io::Write) -> io::Result<()>,
    ) -> io::Result<()> {
        self.pieces.borrow_mut().clear();
        let mut out = Gather {
            bytes: Vec::new(),
            pieces: &self.pieces,
        };
        write(&mut out)?;
        self.files.write_file(path, &out.bytes)
    }

    fn file_stamp(&self, path: &Path) -> Option<FileStamp> {
        self.files.file_stamp(path)
    }

    fn list_dir(&self, path: &Path) -> io::Result<Vec<DirEntry>> {
        self.files.list_dir(path)
    }

    fn pick_open_files(&self) -> Vec<PathBuf> {
        Vec::new()
    }

    fn pick_folder(&self) -> Option<PathBuf> {
        None
    }

    fn pick_save_path(&self, _: &str, _: Option<&Path>) -> Option<PathBuf> {
        None
    }

    fn load_session(&self) -> Option<String> {
        None
    }

    fn save_session(&self, _: &str) {}
}

/// About `megabytes` MB of text with multi-byte characters and no trailing newline.
fn large_text(megabytes: usize) -> String {
    let mut text = String::new();
    let mut i = 0;
    while text.len() < megabytes << 20 {
        text.push_str(&format!(
            "line {i}: caf\u{e9} \u{1F642} \u{3b1}\u{3b2}\u{3b3}\n"
        ));
        i += 1;
    }
    text.push_str("the end");
    text
}

#[test]
fn large_texts_round_trip_in_every_encoding_and_line_ending() {
    let text = large_text(2);
    let path = PathBuf::from("/big/file.txt");
    for encoding in TextEncoding::ALL {
        for ending in [LineEnding::Lf, LineEnding::CrLf, LineEnding::Cr] {
            let case = format!("{encoding:?} {ending:?}");
            let bytes = encoding::encode(&text, encoding, ending);
            let p = Streaming {
                files: MemoryPlatform::new().with_file(&path, bytes.clone()),
                pieces: RefCell::new(Vec::new()),
            };
            let mut doc =
                Document::open_with_default_ending(&p, &path, LineEnding::Lf).expect("opens");
            assert_eq!(doc.encoding(), encoding, "{case}");
            assert_eq!(doc.line_ending(), ending, "{case}");
            assert!(!doc.is_dirty(), "{case}");
            assert!(doc.edit_state().borrow().text == text, "{case}: the text");

            // Unedited: the same bytes, streamed.
            doc.save(&p).expect("saves");
            assert!(
                p.files.file(&path).expect("file") == bytes,
                "{case}: unedited"
            );
            let pieces = p.pieces.borrow().clone();
            assert!(
                pieces.len() > 1,
                "{case}: one piece of {} bytes",
                bytes.len()
            );
            assert!(pieces.iter().all(|&n| n <= CHUNK + 8), "{case}: {pieces:?}");
            assert_eq!(doc.base_fingerprint(), Some(Fingerprint::of(&bytes)));
            assert!(!doc.is_dirty(), "{case}");

            // Edited: the encoded new text, and clean after.
            let edited = format!("first\n{text}\nlast\n");
            doc.set_text(edited.clone());
            assert!(doc.is_dirty(), "{case}");
            doc.save(&p).expect("saves");
            let saved = p.files.file(&path).expect("file");
            assert!(
                saved == encoding::encode(&edited, encoding, ending),
                "{case}: edited"
            );
            assert!(!doc.is_dirty(), "{case}");
            let again =
                Document::open_with_default_ending(&p, &path, LineEnding::Lf).expect("reopens");
            assert!(
                again.edit_state().borrow().text == edited,
                "{case}: reopened"
            );
        }
    }
}

#[test]
fn a_large_mixed_ending_file_keeps_its_bytes_until_edited() {
    let text = large_text(1);
    let mut bytes = encoding::encode(&text, TextEncoding::Utf8, LineEnding::CrLf);
    bytes.extend_from_slice(b"\nlf\rcr\n");
    let path = PathBuf::from("/big/mixed.txt");
    let p = Streaming {
        files: MemoryPlatform::new().with_file(&path, bytes.clone()),
        pieces: RefCell::new(Vec::new()),
    };
    let mut doc = Document::open_with_default_ending(&p, &path, LineEnding::Lf).expect("opens");
    assert!(doc.has_mixed_endings());
    doc.save(&p).expect("saves");
    assert!(p.files.file(&path).expect("file") == bytes);
    assert!(doc.has_mixed_endings());
    let edited = format!("{}!", doc.text());
    doc.set_text(edited.clone());
    doc.save(&p).expect("saves");
    let saved = p.files.file(&path).expect("file");
    assert!(saved == encoding::encode(&edited, TextEncoding::Utf8, LineEnding::CrLf));
    assert!(!doc.has_mixed_endings());
}

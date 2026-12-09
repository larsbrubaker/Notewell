//! Byte-exact round trips through `Document`: every fixture in `tests/fixtures/` (kept
//! byte-exact by `.gitattributes`) opens and saves unchanged to identical bytes, edits save in
//! the file's own encoding and line ending, and undecodable files refuse to save.

use std::path::{Path, PathBuf};

use notewell_core::document::{Document, SaveError};
use notewell_core::encoding::{LineEnding, TextEncoding};
use notewell_core::platform::MemoryPlatform;

const FIXTURES: &[&str] = &[
    "lf.txt",
    "crlf.txt",
    "mixed.txt",
    "utf8_bom.md",
    "utf16le.txt",
    "utf16be.txt",
    "invalid_utf8.txt",
    "no_trailing_newline.rs",
    "empty.txt",
];

fn fixture_bytes(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// A platform holding the fixture at `/f/<name>`, and that path.
fn load(name: &str) -> (MemoryPlatform, PathBuf) {
    let path = PathBuf::from(format!("/f/{name}"));
    let platform = MemoryPlatform::new().with_file(&path, fixture_bytes(name));
    (platform, path)
}

fn open(platform: &MemoryPlatform, path: &Path, default: LineEnding) -> Document {
    Document::open_with_default_ending(platform, path, default).expect("open fixture")
}

#[test]
fn unedited_saves_are_byte_identical() {
    for name in FIXTURES.iter().filter(|n| **n != "invalid_utf8.txt") {
        for default in [LineEnding::Lf, LineEnding::CrLf] {
            let (platform, path) = load(name);
            let mut doc = open(&platform, &path, default);
            assert!(!doc.is_dirty(), "{name} opens clean");
            doc.save(&platform).expect("save");
            assert_eq!(
                platform.file(&path).expect("saved"),
                fixture_bytes(name),
                "{name} round-trips with default {default:?}"
            );
        }
    }
}

#[test]
fn detection_matches_the_fixtures() {
    let cases = [
        ("lf.txt", TextEncoding::Utf8, LineEnding::Lf, false),
        ("crlf.txt", TextEncoding::Utf8, LineEnding::CrLf, false),
        ("mixed.txt", TextEncoding::Utf8, LineEnding::CrLf, true),
        (
            "utf8_bom.md",
            TextEncoding::Utf8Bom,
            LineEnding::CrLf,
            false,
        ),
        (
            "utf16le.txt",
            TextEncoding::Utf16Le,
            LineEnding::CrLf,
            false,
        ),
        ("utf16be.txt", TextEncoding::Utf16Be, LineEnding::Lf, false),
    ];
    for (name, encoding, ending, mixed) in cases {
        let (platform, path) = load(name);
        let doc = open(&platform, &path, LineEnding::Lf);
        assert_eq!(doc.encoding(), encoding, "{name}");
        assert_eq!(doc.line_ending(), ending, "{name}");
        assert_eq!(doc.has_mixed_endings(), mixed, "{name}");
        assert!(!doc.text().contains('\r'), "{name} text uses \\n only");
    }
}

#[test]
fn text_in_memory_is_decoded() {
    let (platform, path) = load("utf16le.txt");
    let doc = open(&platform, &path, LineEnding::Lf);
    assert_eq!(doc.text(), "Hello UTF-16 é\nline two 😀\n");
    let (platform, path) = load("utf8_bom.md");
    let doc = open(&platform, &path, LineEnding::Lf);
    assert_eq!(doc.text(), "# Title\n\nCafé ☕\n");
}

#[test]
fn edits_save_in_the_files_own_format() {
    let (platform, path) = load("crlf.txt");
    let mut doc = open(&platform, &path, LineEnding::Lf);
    doc.set_text(format!("{}fourth line\n", doc.text()));
    assert!(doc.is_dirty());
    doc.save(&platform).expect("save");
    assert_eq!(
        platform.file(&path).expect("saved"),
        b"first line\r\nsecond line\r\nthird line\r\nfourth line\r\n"
    );
    assert!(!doc.is_dirty());

    let (platform, path) = load("utf16be.txt");
    let mut doc = open(&platform, &path, LineEnding::CrLf);
    doc.set_text("Big endian\nedited\n".to_owned());
    doc.save(&platform).expect("save");
    let mut expected = vec![0xFE, 0xFF];
    for unit in "Big endian\nedited\n".encode_utf16() {
        expected.extend_from_slice(&unit.to_be_bytes());
    }
    assert_eq!(platform.file(&path).expect("saved"), expected);

    let (platform, path) = load("no_trailing_newline.rs");
    let mut doc = open(&platform, &path, LineEnding::CrLf);
    doc.set_text(doc.text().replace("hi", "hello"));
    doc.save(&platform).expect("save");
    assert_eq!(
        platform.file(&path).expect("saved"),
        b"fn main() {\n    println!(\"hello\");\n}"
    );

    let (platform, path) = load("empty.txt");
    let mut doc = open(&platform, &path, LineEnding::CrLf);
    doc.set_text("a\nb".to_owned());
    doc.save(&platform).expect("save");
    assert_eq!(platform.file(&path).expect("saved"), b"a\r\nb");
}

#[test]
fn mixed_endings_survive_until_edited() {
    let (platform, path) = load("mixed.txt");
    let mut doc = open(&platform, &path, LineEnding::Lf);
    // An edit that is undone leaves the original bytes in charge.
    let original = doc.text();
    doc.set_text(format!("{original}x"));
    doc.set_text(original);
    doc.save(&platform).expect("save");
    assert_eq!(
        platform.file(&path).expect("saved"),
        fixture_bytes("mixed.txt")
    );

    // A real edit normalises to the majority ending (3 CRLF vs 1 LF).
    doc.set_text("one\ntwo\n".to_owned());
    doc.save(&platform).expect("save");
    assert_eq!(platform.file(&path).expect("saved"), b"one\r\ntwo\r\n");
    assert!(!doc.has_mixed_endings());
}

#[test]
fn changing_the_line_ending_rewrites_a_mixed_file() {
    let (platform, path) = load("mixed.txt");
    let mut doc = open(&platform, &path, LineEnding::Lf);
    doc.set_line_ending(LineEnding::Lf);
    assert!(doc.is_dirty());
    doc.save(&platform).expect("save");
    assert_eq!(
        platform.file(&path).expect("saved"),
        b"one\ntwo\nthree\nfour\n"
    );
}

#[test]
fn invalid_utf8_opens_read_only_and_refuses_to_save() {
    let (platform, path) = load("invalid_utf8.txt");
    let mut doc = open(&platform, &path, LineEnding::Lf);
    assert!(doc.is_read_only());
    assert_eq!(
        doc.read_only_reason(),
        Some("Not valid UTF-8; opened read-only")
    );
    assert!(doc.text().starts_with("valid start\n"));
    doc.set_text("overwrite".to_owned());
    assert!(matches!(doc.save(&platform), Err(SaveError::ReadOnly(_))));
    // Save-as onto its own file is refused too (a new path is allowed, see below).
    assert!(matches!(
        doc.save_as(&platform, &path),
        Err(SaveError::ReadOnly(_))
    ));
    assert_eq!(
        platform.file(&path).expect("untouched"),
        fixture_bytes("invalid_utf8.txt")
    );
}

#[test]
fn save_as_follows_the_new_name() {
    let (platform, path) = load("lf.txt");
    let mut doc = open(&platform, &path, LineEnding::Lf);
    doc.save_as(&platform, Path::new("/f/notes.md"))
        .expect("save as");
    assert_eq!(doc.name(), "notes.md");
    assert_eq!(doc.language(), notewell_core::Language::Markdown);
    assert_eq!(
        platform.file("/f/notes.md").expect("written"),
        fixture_bytes("lf.txt")
    );
}

#[test]
fn read_only_documents_save_as_utf8_to_a_new_path() {
    let (platform, path) = load("invalid_utf8.txt");
    let mut doc = open(&platform, &path, LineEnding::CrLf);
    assert!(doc.is_read_only());
    let text = doc.text();
    // The original path stays refused, through save-as too.
    assert!(matches!(
        doc.save_as(&platform, &path),
        Err(SaveError::ReadOnly(_))
    ));
    assert!(matches!(
        doc.save_as(&platform, Path::new("/f/./invalid_utf8.txt")),
        Err(SaveError::ReadOnly(_))
    ));
    doc.save_as(&platform, Path::new("/f/copy.txt"))
        .expect("save as a new file");
    // UTF-8 without a BOM, with the document's own (LF) line ending.
    assert_eq!(
        platform.file("/f/copy.txt").expect("written"),
        text.as_bytes()
    );
    assert!(!doc.is_read_only());
    assert_eq!(doc.read_only_reason(), None);
    assert_eq!(doc.encoding(), TextEncoding::Utf8);
    assert_eq!(doc.path(), Some(Path::new("/f/copy.txt")));
    assert!(!doc.is_dirty());
    // Plain saves now go to the copy; the original is never touched.
    doc.set_text("fixed\n".to_owned());
    doc.save(&platform).expect("save");
    assert_eq!(platform.file("/f/copy.txt").expect("saved"), b"fixed\n");
    assert_eq!(
        platform.file(&path).expect("untouched"),
        fixture_bytes("invalid_utf8.txt")
    );
}

#[test]
fn read_only_utf16_saves_as_utf8_with_its_line_ending() {
    // Odd byte count: not valid UTF-16. CRLF endings.
    let bytes = [0xFF, 0xFE, b'a', 0, b'\r', 0, b'\n', 0, b'b', 0, b'!'];
    let platform = MemoryPlatform::new().with_file("/f/odd.txt", bytes.to_vec());
    let mut doc = open(&platform, Path::new("/f/odd.txt"), LineEnding::Lf);
    assert!(doc.is_read_only());
    assert_eq!(doc.line_ending(), LineEnding::CrLf);
    doc.save_as(&platform, Path::new("/f/fixed.txt"))
        .expect("save as");
    assert_eq!(
        platform.file("/f/fixed.txt").expect("written"),
        "a\r\nb\u{FFFD}".as_bytes()
    );
    assert_eq!(doc.encoding(), TextEncoding::Utf8);
}

#[test]
fn utf16_with_mixed_endings_round_trips() {
    let text_bytes = "one\r\ntwo\nthree\rfour\r\n";
    for encoding in [TextEncoding::Utf16Le, TextEncoding::Utf16Be] {
        let mut bytes = encoding.bom().to_vec();
        for unit in text_bytes.encode_utf16() {
            if encoding == TextEncoding::Utf16Le {
                bytes.extend_from_slice(&unit.to_le_bytes());
            } else {
                bytes.extend_from_slice(&unit.to_be_bytes());
            }
        }
        let platform = MemoryPlatform::new().with_file("/f/m.txt", bytes.clone());
        let mut doc = open(&platform, Path::new("/f/m.txt"), LineEnding::Lf);
        assert!(doc.has_mixed_endings());
        assert_eq!(doc.encoding(), encoding);
        assert_eq!(doc.text(), "one\ntwo\nthree\nfour\n");
        doc.save(&platform).expect("save");
        assert_eq!(platform.file("/f/m.txt").expect("saved"), bytes);
        // An edit normalises to the majority ending (CRLF) in the same encoding.
        doc.set_text("x\ny\n".to_owned());
        doc.save(&platform).expect("save");
        let back = platform.file("/f/m.txt").expect("saved");
        assert_eq!(
            back,
            notewell_core::encoding::encode("x\ny\n", encoding, LineEnding::CrLf)
        );
    }
}

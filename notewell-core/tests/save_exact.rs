//! A save and the unsaved-changes mark never take a different text for the saved one
//! (CLAUDE.md, "Never lose or rewrite a user's file"), even when the two texts share the
//! stable FNV-1a fingerprint the session stores (`fingerprint.rs`).
//!
//! `"VAGvImv8qwO"` and `"1fITXphKU1B"` are a real same-length FNV-1a-64 collision, so any text
//! that starts with one and goes on the same way collides with the other. A mixed-ending file's
//! original bytes are written back only when the text is exactly what they decode to
//! (`encoding::decodes_to`).

use std::path::Path;

use notewell_core::document::Document;
use notewell_core::encoding::LineEnding;
use notewell_core::fingerprint::Fingerprint;
use notewell_core::platform::MemoryPlatform;

const SAVED: &str = "VAGvImv8qwO";
const OTHER: &str = "1fITXphKU1B";

fn open(platform: &MemoryPlatform, path: &str) -> Document {
    Document::open_with_default_ending(platform, Path::new(path), LineEnding::Lf).expect("open")
}

/// Write `OTHER` over the first bytes the way a single Replace does (`ui/find_state.rs`): in
/// place in the buffer, then the change recorded as an outside edit.
fn replace_start_with_other(doc: &mut Document) {
    {
        let edit = doc.edit_state();
        let mut st = edit.borrow_mut();
        st.text.replace_range(0..OTHER.len(), OTHER);
        st.note_text_change();
    }
    doc.note_outside_edit();
}

#[test]
fn the_pair_collides_in_fnv() {
    // The premise of every test below: same length, same stored fingerprint, other text.
    assert_eq!(SAVED.len(), OTHER.len());
    assert_ne!(SAVED, OTHER);
    assert_eq!(
        Fingerprint::of(SAVED.as_bytes()),
        Fingerprint::of(OTHER.as_bytes())
    );
    assert_eq!(
        Fingerprint::of(SAVED.as_bytes()).hash,
        0xdc11_5cdc_f846_fd56
    );
    assert_eq!(
        Fingerprint::of(format!("{SAVED}\nx\ny\n").as_bytes()),
        Fingerprint::of(format!("{OTHER}\nx\ny\n").as_bytes())
    );
}

#[test]
fn a_replace_over_a_mixed_ending_file_with_a_colliding_text_is_saved() {
    let path = "/d/mixed.txt";
    let bytes = format!("{SAVED}\r\nx\ny\r\n").into_bytes();
    let platform = MemoryPlatform::new().with_file(path, bytes.clone());
    let mut doc = open(&platform, path);
    assert!(doc.has_mixed_endings());
    replace_start_with_other(&mut doc);
    assert_eq!(doc.text(), format!("{OTHER}\nx\ny\n"));
    assert!(doc.is_dirty(), "the edit shows as unsaved");
    assert_eq!(
        doc.bytes_to_save(),
        format!("{OTHER}\r\nx\r\ny\r\n").into_bytes()
    );
    doc.save(&platform).expect("save");
    assert_eq!(
        platform.file(path).expect("file"),
        format!("{OTHER}\r\nx\r\ny\r\n").into_bytes(),
        "the edit is written (normalised to the majority ending), not the old bytes"
    );
    assert!(!doc.is_dirty());
    assert!(!doc.has_mixed_endings());
}

#[test]
fn a_mixed_ending_file_whose_text_is_back_is_still_saved_byte_for_byte() {
    let path = "/d/mixed.txt";
    let bytes = format!("{SAVED}\r\nx\ny\r\n").into_bytes();
    let platform = MemoryPlatform::new().with_file(path, bytes.clone());
    let mut doc = open(&platform, path);
    replace_start_with_other(&mut doc);
    {
        let edit = doc.edit_state();
        let mut st = edit.borrow_mut();
        st.text.replace_range(0..SAVED.len(), SAVED);
        st.note_text_change();
    }
    doc.note_outside_edit();
    doc.save(&platform).expect("save");
    assert_eq!(platform.file(path).expect("file"), bytes);
    assert!(doc.has_mixed_endings());
    assert!(!doc.is_dirty());
}

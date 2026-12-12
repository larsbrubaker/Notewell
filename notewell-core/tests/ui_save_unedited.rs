//! A file whose text is back to what was loaded is saved byte for byte, through the real `App`
//! (CLAUDE.md, "Never lose or rewrite a user's file"): a letter typed and deleted again makes a
//! new undo revision of the same text, so the document counts as edited (`document/saved.rs`),
//! but the save finds the text equals the text loaded and writes a mixed-ending file's
//! original bytes back unchanged, BOM and UTF-16 included, rather than normalising its line
//! endings.

mod common;

use agg_gui::{Key, Modifiers};
use common::{Harness, DESKTOP};
use notewell_core::samples::demo_platform;
use notewell_core::Workspace;

/// Open `bytes` as `/d/mixed.txt`, type a letter and delete it, save, and return what the
/// file holds then.
fn type_delete_and_save(bytes: Vec<u8>) -> Vec<u8> {
    let path = "/d/mixed.txt";
    let platform = demo_platform().with_file(path, bytes.clone());
    let mut h = Harness::with_workspace(DESKTOP, platform, Some(Workspace::new()));
    h.open(&[path]);
    assert_eq!(h.app.focused_widget_type_name(), Some("TextArea"));
    let loaded = h.active_text();
    for key in [Key::Char('q'), Key::Backspace] {
        h.app.on_key_down(key.clone(), Modifiers::default());
        h.app.on_key_up(key, Modifiers::default());
        h.settle();
    }
    assert_eq!(h.active_text(), loaded, "typed and deleted again");
    h.state.save_active();
    h.settle();
    let dirty = h
        .state
        .workspace()
        .borrow()
        .active_document()
        .is_some_and(|d| d.is_dirty());
    assert!(!dirty, "clean after the save");
    let mixed = h
        .state
        .workspace()
        .borrow()
        .active_document()
        .is_some_and(|d| d.has_mixed_endings());
    assert!(mixed, "still the mixed-ending file it was");
    h.platform.file(path).expect("the file is there")
}

fn utf16le_with_bom(text: &str) -> Vec<u8> {
    let mut out = vec![0xFF, 0xFE];
    out.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    out
}

#[test]
fn a_mixed_ending_file_typed_into_and_back_saves_byte_for_byte() {
    let bytes = b"one\r\ntwo\nthree\r\n".to_vec();
    assert_eq!(type_delete_and_save(bytes.clone()), bytes);
}

#[test]
fn a_mixed_ending_file_with_a_bom_saves_byte_for_byte() {
    let bytes = b"\xEF\xBB\xBFone\r\ntwo\nthree\r\n".to_vec();
    assert_eq!(type_delete_and_save(bytes.clone()), bytes);
}

#[test]
fn a_mixed_ending_utf16_file_saves_byte_for_byte() {
    let bytes = utf16le_with_bom("one\r\ntwo\nthree\r\nfour\n");
    assert_eq!(type_delete_and_save(bytes.clone()), bytes);
}

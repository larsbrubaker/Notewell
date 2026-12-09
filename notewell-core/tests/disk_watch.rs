//! The model side of following files on disk, without widgets: a save looks at the file
//! itself rather than trusting the last poll, Keep mine over a deleted file, a tab restored
//! unreadable that becomes readable, and how much work restoring the recent files costs.
//! The UI side (banners, the question sheet) is `ui_disk.rs`.

use std::io;
use std::path::{Path, PathBuf};

use notewell_core::encoding::LineEnding;
use notewell_core::platform::MemoryPlatform;
use notewell_core::{DiskState, Document, SaveError, Workspace};

const NOTES: &str = "/d/notes.txt";

fn opened(platform: &MemoryPlatform) -> Document {
    Document::open_with_default_ending(platform, Path::new(NOTES), LineEnding::Lf).expect("open")
}

#[test]
fn a_save_right_after_an_external_change_is_refused_without_a_poll() {
    let p = MemoryPlatform::new().with_file(NOTES, "alpha\n");
    let mut doc = opened(&p);
    doc.set_text("mine\n".to_owned());
    p.change_externally(NOTES, "theirs\n");
    // No check_disk in between: the save itself must notice.
    assert!(matches!(doc.save(&p), Err(SaveError::ChangedOnDisk)));
    assert_eq!(p.file(NOTES).expect("file"), b"theirs\n", "file untouched");
    assert_eq!(doc.disk_state(), DiskState::Changed);
    assert!(matches!(
        doc.save_as(&p, Path::new("/d/./notes.txt")),
        Err(SaveError::ChangedOnDisk)
    ));
    assert_eq!(p.file(NOTES).expect("file"), b"theirs\n");
}

#[test]
fn a_save_after_a_touch_without_changes_goes_ahead() {
    let p = MemoryPlatform::new().with_file(NOTES, "alpha\n");
    let mut doc = opened(&p);
    doc.set_text("mine\n".to_owned());
    assert!(p.touch(NOTES));
    doc.save(&p).expect("same bytes: not a change");
    assert_eq!(p.file(NOTES).expect("file"), b"mine\n");
    assert_eq!(doc.disk_state(), DiskState::InSync);
}

#[test]
fn a_save_after_an_unnoticed_deletion_recreates_the_file() {
    let p = MemoryPlatform::new().with_file(NOTES, "alpha\n");
    // The folder stays when its only file goes.
    p.insert_dir("/d");
    let mut doc = opened(&p);
    doc.set_text("mine\n".to_owned());
    assert!(p.remove_file(NOTES));
    doc.save(&p).expect("a deleted file is recreated");
    assert_eq!(p.file(NOTES).expect("file"), b"mine\n");
}

#[test]
fn save_all_refuses_an_unnoticed_change_too() {
    let p = MemoryPlatform::new().with_file(NOTES, "alpha\n");
    let mut ws = Workspace::new();
    ws.set_default_line_ending(LineEnding::Lf);
    assert!(ws.open_paths(&p, &[PathBuf::from(NOTES)]).is_empty());
    ws.active_document_mut()
        .expect("open")
        .set_text("mine\n".to_owned());
    p.change_externally(NOTES, "theirs\n");
    assert!(matches!(
        ws.save_at(&p, 0, false),
        Err(SaveError::ChangedOnDisk)
    ));
    assert_eq!(p.file(NOTES).expect("file"), b"theirs\n");
}

#[test]
fn keep_mine_over_a_file_deleted_meanwhile_marks_it_missing() {
    let p = MemoryPlatform::new().with_file(NOTES, "alpha\n");
    let mut ws = Workspace::new();
    assert!(ws.open_paths(&p, &[PathBuf::from(NOTES)]).is_empty());
    ws.active_document_mut()
        .expect("open")
        .set_text("mine\n".to_owned());
    p.change_externally(NOTES, "theirs\n");
    ws.check_disk(&p);
    assert_eq!(
        ws.document(0).expect("doc").disk_state(),
        DiskState::Changed
    );
    // Gone between the banner showing and the answer.
    assert!(p.remove_file(NOTES));
    ws.keep_mine(&p, 0);
    let doc = ws.document(0).expect("doc");
    assert_eq!(doc.disk_state(), DiskState::DeletedKept);
    assert!(doc.disk_state().is_missing());
    assert!(doc.is_dirty());
}

#[test]
fn a_tab_restored_unreadable_recovers_once_the_file_reads() {
    let p = MemoryPlatform::new().with_file(NOTES, "alpha\n");
    let mut ws = Workspace::new();
    assert!(ws.open_paths(&p, &[PathBuf::from(NOTES)]).is_empty());
    let json = ws.to_session_json();
    p.fail_reads(NOTES, io::ErrorKind::PermissionDenied);
    let mut ws = Workspace::restore(&p, &json);
    assert!(ws.document(0).expect("doc").is_read_only());
    ws.check_disk(&p);
    assert!(ws.document(0).expect("doc").is_read_only(), "still locked");
    p.clear_read_failure(NOTES);
    let report = ws.check_disk(&p);
    assert_eq!(report.reloaded, ["notes.txt"]);
    let doc = ws.document(0).expect("doc");
    assert!(!doc.is_read_only(), "the lock is gone");
    assert_eq!(doc.text(), "alpha\n");
}

#[test]
fn restoring_the_recent_files_canonicalises_each_path_once() {
    let p = MemoryPlatform::new();
    let paths: Vec<PathBuf> = (0..15)
        .map(|i| PathBuf::from(format!("/d/f{i}.txt")))
        .collect();
    let mut ws = Workspace::new();
    for path in paths.iter().rev() {
        ws.note_recent(&p, path);
    }
    let mut json: serde_json::Value = serde_json::from_str(&ws.to_session_json()).expect("json");
    // A duplicate spelt differently, as an older session may hold.
    json["recent"]
        .as_array_mut()
        .expect("list")
        .push(serde_json::Value::from("/d/./f3.txt"));
    let json = json.to_string();
    let before = p.canonical_path_calls();
    let restored = Workspace::restore(&p, &json);
    let calls = p.canonical_path_calls() - before;
    assert!(calls <= 16, "{calls} canonical_path calls for 16 paths");
    assert_eq!(restored.recent_files(), paths.as_slice());
}

#[test]
fn a_large_file_that_changes_asks_instead_of_reloading_every_poll() {
    use notewell_core::disk_watch::SILENT_RELOAD_LIMIT;
    let big = "x".repeat(SILENT_RELOAD_LIMIT as usize + 1);
    let p = MemoryPlatform::new().with_file(NOTES, big.clone());
    let mut ws = Workspace::new();
    assert!(ws.open_paths(&p, &[PathBuf::from(NOTES)]).is_empty());
    p.change_externally(NOTES, big.clone() + "more\n");
    // Were the file read, the failing read would leave everything as it was.
    p.fail_reads(NOTES, io::ErrorKind::PermissionDenied);
    let report = ws.check_disk(&p);
    assert_eq!(report.changed, ["notes.txt"], "asked, not reloaded");
    assert!(report.reloaded.is_empty());
    let doc = ws.document(0).expect("doc");
    assert_eq!(doc.disk_state(), DiskState::Changed);
    assert_eq!(doc.text().len(), big.len(), "the text is not replaced");
    p.change_externally(NOTES, big.clone() + "even more\n");
    assert!(!ws.check_disk(&p).any, "already asked; nothing more to do");
    p.clear_read_failure(NOTES);
    ws.reload_from_disk(&p, 0).expect("reload on request");
    let doc = ws.document(0).expect("doc");
    assert!(doc.text().ends_with("even more\n"));
    assert_eq!(doc.disk_state(), DiskState::InSync);
}

#[test]
fn a_small_file_still_reloads_silently() {
    use notewell_core::disk_watch::SILENT_RELOAD_LIMIT;
    let near = "x".repeat(SILENT_RELOAD_LIMIT as usize - 10);
    let p = MemoryPlatform::new().with_file(NOTES, near.clone());
    let mut ws = Workspace::new();
    assert!(ws.open_paths(&p, &[PathBuf::from(NOTES)]).is_empty());
    p.change_externally(NOTES, near + "y\n");
    assert_eq!(ws.check_disk(&p).reloaded, ["notes.txt"]);
}

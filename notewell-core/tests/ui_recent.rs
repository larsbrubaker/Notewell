//! Recent files and reopening closed tabs: the list's order, deduplication, cap of 15,
//! session round trip, clearing and missing files; the Open button's right-click Recent menu;
//! Ctrl+Shift+T.
//!
//! `NOTEWELL_SNAPSHOT_DIR=dir cargo test --test ui_recent` writes the open menu there
//! (`recent-menu-*.png`).

mod common;

use std::path::{Path, PathBuf};

use agg_gui::{Key, MouseButton, Point};
use common::{Harness, DESKTOP, NARROW};
use notewell_core::recent::RECENT_LIMIT;
use notewell_core::samples::{demo_path, demo_platform};
use notewell_core::ui::recent_menu::{recent_folder_text, OpenMenuButton};
use notewell_core::{MemoryPlatform, Workspace};

fn paths(ws: &Workspace) -> Vec<String> {
    ws.recent_files()
        .iter()
        .map(|p| p.display().to_string().replace('\\', "/"))
        .collect()
}

fn files(p: &MemoryPlatform, n: usize) -> Vec<PathBuf> {
    (0..n)
        .map(|i| {
            let path = PathBuf::from(format!("/r/file{i:02}.txt"));
            p.insert_file(&path, format!("{i}\n"));
            path
        })
        .collect()
}

#[test]
fn opening_puts_files_first_without_duplicates() {
    let p = MemoryPlatform::new();
    let f = files(&p, 3);
    let mut ws = Workspace::new();
    ws.open_paths(&p, &[f[0].clone(), f[1].clone()]);
    assert_eq!(paths(&ws), ["/r/file01.txt", "/r/file00.txt"]);
    // The same file spelt another way moves to the front instead of appearing twice.
    ws.open_paths(&p, &[PathBuf::from("/r/./sub/../file00.txt")]);
    assert_eq!(ws.recent_files().len(), 2);
    assert!(paths(&ws)[0].ends_with("file00.txt"));
    // A preview (single click) is browsing, not opening.
    ws.open_preview(&p, &f[2]).expect("opens");
    assert_eq!(ws.recent_files().len(), 2);
    // Failures are not remembered.
    ws.open_paths(&p, &[PathBuf::from("/r/nope.txt")]);
    assert_eq!(ws.recent_files().len(), 2);
}

#[test]
fn the_list_keeps_the_newest_fifteen() {
    let p = MemoryPlatform::new();
    let f = files(&p, RECENT_LIMIT + 5);
    let mut ws = Workspace::new();
    for path in &f {
        ws.open_paths(&p, std::slice::from_ref(path));
    }
    assert_eq!(RECENT_LIMIT, 15);
    assert_eq!(ws.recent_files().len(), 15);
    assert_eq!(paths(&ws)[0], "/r/file19.txt");
    assert_eq!(paths(&ws)[14], "/r/file05.txt");
}

#[test]
fn save_as_counts_as_recent() {
    let p = MemoryPlatform::new();
    p.insert_dir("/r");
    let mut ws = Workspace::new();
    ws.new_tab();
    p.queue_save_path(Some(PathBuf::from("/r/new.txt")));
    ws.save_active(&p).expect("saves");
    assert_eq!(paths(&ws), ["/r/new.txt"]);
}

#[test]
fn the_list_survives_a_session_round_trip() {
    let p = MemoryPlatform::new();
    let f = files(&p, 3);
    let mut ws = Workspace::new();
    for path in &f {
        ws.open_paths(&p, std::slice::from_ref(path));
    }
    p.remove_file(&f[1]);
    let json = ws.to_session_json();
    let back = Workspace::restore(&p, &json);
    assert_eq!(
        paths(&back),
        ["/r/file02.txt", "/r/file01.txt", "/r/file00.txt"],
        "order kept, the missing file still listed"
    );
    let old = Workspace::restore(&p, r#"{ "version": 1 }"#);
    assert!(old.recent_files().is_empty(), "older sessions have none");
}

#[test]
fn clear_and_remove_missing() {
    let p = MemoryPlatform::new();
    let f = files(&p, 3);
    let mut ws = Workspace::new();
    for path in &f {
        ws.open_paths(&p, std::slice::from_ref(path));
    }
    p.remove_file(&f[0]);
    assert_eq!(ws.forget_missing_recent(&p), 1);
    assert_eq!(paths(&ws), ["/r/file02.txt", "/r/file01.txt"]);
    ws.clear_recent();
    assert!(ws.recent_files().is_empty());
}

#[test]
fn folder_text_shows_the_last_two_folders() {
    assert_eq!(recent_folder_text(Path::new("/a/b.txt")), "/a");
    assert_eq!(
        recent_folder_text(Path::new("/notewell/notewell-core/src/lib.rs")),
        "…/notewell-core/src"
    );
}

#[test]
fn ctrl_shift_t_reopens_the_last_closed_tab() {
    let mut h = Harness::new(DESKTOP);
    let (a, b) = (
        demo_path("notewell-core/src/lib.rs"),
        demo_path("CLAUDE.md"),
    );
    h.state.open_paths(&[a.clone(), b.clone()]);
    h.settle();
    h.command_key(Key::Char('w'), false);
    h.command_key(Key::Char('w'), false);
    assert_eq!(h.state.workspace().borrow().len(), 0);
    h.command_key(Key::Char('T'), true);
    let name = |h: &Harness| {
        h.state
            .workspace()
            .borrow()
            .active_document()
            .map(|d| d.name().to_owned())
    };
    assert_eq!(name(&h).as_deref(), Some("lib.rs"), "the last closed first");
    h.command_key(Key::Char('T'), true);
    assert_eq!(name(&h).as_deref(), Some("CLAUDE.md"));
    assert_eq!(h.state.workspace().borrow().len(), 2);
    h.command_key(Key::Char('T'), true);
    assert_eq!(h.state.message(), "No closed tab to reopen");
    // Untitled tabs leave nothing to reopen.
    h.state.new_tab();
    h.state.close_active();
    assert!(!h.state.workspace().borrow().has_closed_tabs());
}

/// The harness with three recent files, the middle one since deleted.
fn with_recent(size: agg_gui::Size) -> Harness {
    let p = demo_platform();
    p.insert_file("/notewell/gone.txt", "bye\n");
    let mut h = Harness::with_workspace(size, p, None);
    h.open(&["/notewell/README.md", "/notewell/gone.txt"]);
    h.open(&["/notewell/notewell-core/src/lib.rs"]);
    while !h.state.workspace().borrow().is_empty() {
        let index = h.state.workspace().borrow().len() - 1;
        h.state.workspace().borrow_mut().force_close(index);
    }
    h.platform.remove_file("/notewell/gone.txt");
    h.settle();
    h
}

fn open_menu(h: &mut Harness) {
    h.click_named_with("open-button", MouseButton::Right);
    assert!(
        h.widget::<OpenMenuButton>("OpenMenuButton").is_open(),
        "a right-click on Open opens the Recent menu"
    );
}

fn choose(h: &mut Harness, label: &str) {
    let row = h
        .widget::<OpenMenuButton>("OpenMenuButton")
        .row_rect(label)
        .unwrap_or_else(|| panic!("no row {label}"));
    let button = h.rect("open-button");
    let p = Point::new(
        button.x + row.x + row.width / 2.0,
        button.y + row.y + row.height / 2.0,
    );
    let (x, y) = h.shell(p.x, p.y);
    h.click_at(x, y, MouseButton::Left);
}

#[test]
fn the_recent_menu_opens_files_and_greys_missing_ones() {
    for size in [DESKTOP, NARROW] {
        let mut h = with_recent(size);
        open_menu(&mut h);
        for label in ["lib.rs", "gone.txt", "README.md", "Clear Recent"] {
            assert!(
                h.widget::<OpenMenuButton>("OpenMenuButton")
                    .row_rect(label)
                    .is_some(),
                "{label} row"
            );
        }
        h.snapshot("recent-menu");
        choose(&mut h, "README.md");
        assert!(!h.widget::<OpenMenuButton>("OpenMenuButton").is_open());
        let name = h
            .state
            .workspace()
            .borrow()
            .active_document()
            .map(|d| d.name().to_owned());
        assert_eq!(name.as_deref(), Some("README.md"));
        assert_eq!(
            h.state.recent_files()[0],
            PathBuf::from("/notewell/README.md"),
            "and it moves to the front"
        );

        // The missing file's row is greyed out: clicking it does nothing (the menu stays).
        open_menu(&mut h);
        choose(&mut h, "gone.txt");
        assert_eq!(h.state.workspace().borrow().len(), 1);
        assert!(h.widget::<OpenMenuButton>("OpenMenuButton").is_open());
        choose(&mut h, "Remove Missing Files");
        assert_eq!(h.state.recent_files().len(), 2);

        open_menu(&mut h);
        choose(&mut h, "Clear Recent");
        assert!(h.state.recent_files().is_empty());
        open_menu(&mut h);
        assert!(h
            .widget::<OpenMenuButton>("OpenMenuButton")
            .row_rect("No recent files")
            .is_some());
    }
}

#[test]
fn a_recent_file_that_vanished_is_removed_with_a_notice() {
    let h = with_recent(DESKTOP);
    h.platform.remove_file("/notewell/README.md");
    h.state.open_recent(Path::new("/notewell/README.md"));
    assert!(h
        .state
        .message()
        .contains("removed it from the recent files"));
    assert!(!h
        .state
        .recent_files()
        .contains(&PathBuf::from("/notewell/README.md")));
}

#[test]
fn a_left_click_on_open_still_opens_files() {
    let mut h = Harness::new(DESKTOP);
    h.platform.queue_open_files(vec![demo_path("CLAUDE.md")]);
    h.click_named("open-button");
    assert!(!h.widget::<OpenMenuButton>("OpenMenuButton").is_open());
    assert_eq!(h.state.workspace().borrow().len(), 1);
}

#[test]
fn sidebar_history_is_independent_capped_and_persistent() {
    let p = MemoryPlatform::new();
    let mut ws = Workspace::new();
    p.insert_file("/first/a.txt", "hello");
    ws.open_paths(&p, &[PathBuf::from("/first/a.txt")]);
    assert_eq!(ws.recent_folders(), [PathBuf::from("/first")]);
    for i in 0..=RECENT_LIMIT {
        let folder = PathBuf::from(format!("/folder{i}"));
        p.insert_dir(&folder);
        assert!(ws.open_paths(&p, &[folder]).is_empty());
    }
    ws.set_sidebar_root(Some(PathBuf::from("/folder1")));
    assert_eq!(ws.recent_folders().len(), RECENT_LIMIT);
    assert_eq!(ws.recent_folders()[0], Path::new("/folder1"));
    assert_eq!(ws.recent_folders()[1], Path::new("/folder15"));
    assert!(!ws.recent_folders().contains(&PathBuf::from("/folder0")));
    let mut restored = Workspace::restore(&p, &ws.to_session_json());
    assert_eq!(restored.recent_folders(), ws.recent_folders());
    restored.clear_recent_folders();
    let cleared = Workspace::restore(&p, &restored.to_session_json());
    assert!(cleared.recent_folders().is_empty());
    assert_eq!(cleared.recent_files(), ws.recent_files());
    assert_eq!(cleared.sidebar_root(), ws.sidebar_root());
    let old = Workspace::restore(&p, r#"{"version":1,"sidebar_root":"/old"}"#);
    assert_eq!(old.recent_folders(), [PathBuf::from("/old")]);
}

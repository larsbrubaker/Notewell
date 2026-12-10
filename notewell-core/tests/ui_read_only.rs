//! Headless UI tests of a read-only document (bytes that did not decode, `Document::read_only`):
//! the code editor shows it in agg-gui's read-only `TextArea` mode, so it takes the keyboard
//! and the text can be selected and copied, while typing, Paste, Cut, Undo and Replace leave
//! it alone. A read-only Markdown document's Rendered view is a `MarkdownView`, with no rich
//! editor that could write back, and the document refuses a rendered-view write anyway.
//! The real widget tree over a `MemoryPlatform` (`common/mod.rs`), keys sent through
//! the same `App` entry points the shells use, the clipboard a simulated one
//! (`agg_gui::clipboard::simulate`) so the tests never touch the user's.

mod common;

use agg_gui::{find_widget_by_type, Key, Modifiers, TextArea};
use common::{Harness, DESKTOP};
use notewell_core::samples::demo_platform;
use notewell_core::MarkdownView;

/// Not UTF-8, so it opens read-only.
const BAD: &str = "/test/bad.txt";
/// Markdown that is not UTF-8, so it opens read-only (in the Rendered view by default).
const BAD_MD: &str = "/test/bad.md";

fn harness_on(path: &str) -> Harness {
    let platform = demo_platform();
    platform.insert_file(BAD, b"alpha \xff\xfe broken alpha\n".to_vec());
    platform.insert_file(BAD_MD, b"# Title \xff\xfe\n\nSome *text*.\n".to_vec());
    let mut h = Harness::with_workspace(DESKTOP, platform, None);
    h.open(&[path]);
    assert!(h.state.active_read_only(), "the fixture opens read-only");
    h
}

fn harness() -> Harness {
    harness_on(BAD)
}

fn has_widget(h: &Harness, type_name: &str) -> bool {
    find_widget_by_type(h.app.root(), type_name).is_some()
}

fn press(h: &mut Harness, key: Key) {
    h.app.on_key_down(key.clone(), Modifiers::default());
    h.app.on_key_up(key, Modifiers::default());
    h.settle();
}

fn selection(h: &Harness) -> (usize, usize) {
    let ws = h.state.workspace().borrow();
    let edit = ws.active_document().expect("a document").edit_state();
    let st = edit.borrow();
    (st.anchor, st.cursor)
}

fn is_dirty(h: &Harness) -> bool {
    h.state
        .workspace()
        .borrow()
        .active_document()
        .is_some_and(|d| d.is_dirty())
}

#[test]
fn the_editor_is_read_only_and_keeps_the_lock_banner() {
    let h = harness();
    let area: &TextArea = h.widget("TextArea");
    assert!(area.is_read_only());
    assert!(agg_gui::Widget::is_enabled(area), "not a disabled editor");
    assert!(agg_gui::Widget::is_focusable(area));
    assert!(has_widget(&h, "Banner"), "the lock banner shows the reason");
}

#[test]
fn a_read_only_markdown_document_renders_without_the_rich_editor() {
    let mut h = harness_on(BAD_MD);
    let view = |h: &Harness| {
        let ws = h.state.workspace().borrow();
        ws.active_document().expect("a document").markdown_view
    };
    assert_eq!(view(&h), MarkdownView::Rendered);
    assert!(!has_widget(&h, "RenderedMarkdown"), "no editing view");
    assert!(has_widget(&h, "MarkdownView"), "the text is rendered");
    assert!(has_widget(&h, "Banner"));
    let before = h.active_text();
    for ch in "zz".chars() {
        press(&mut h, Key::Char(ch));
    }
    assert_eq!(h.active_text(), before);
    h.state.set_markdown_view(MarkdownView::Split);
    h.settle();
    assert!(!has_widget(&h, "RenderedMarkdown"));
    let area: &TextArea = h.widget("TextArea");
    assert!(area.is_read_only(), "Split's source side is read-only too");
}

#[test]
fn the_document_refuses_a_rendered_view_write_while_read_only() {
    let h = harness_on(BAD_MD);
    let before = h.active_text();
    {
        let mut ws = h.state.workspace().borrow_mut();
        let doc = ws.active_document_mut().expect("a document");
        doc.set_text_from_rendered_view("# Rewritten\n".to_owned());
    }
    assert_eq!(h.active_text(), before);
    assert!(!is_dirty(&h));
}

#[test]
fn select_all_and_copy_put_the_text_on_the_clipboard() {
    let _clip = agg_gui::clipboard::simulate();
    let mut h = harness();
    let text = h.active_text();
    // The editor took the keyboard when the document was shown.
    h.command_key(Key::Char('a'), false);
    assert_eq!(
        selection(&h),
        (0, text.len()),
        "Select All reached the editor"
    );
    h.command_key(Key::Char('c'), false);
    assert_eq!(agg_gui::clipboard::get_text(), Some(text));
}

#[test]
fn typing_paste_cut_and_undo_leave_the_text_alone() {
    let _clip = agg_gui::clipboard::simulate();
    let mut h = harness();
    let before = h.active_text();
    for ch in "zz".chars() {
        press(&mut h, Key::Char(ch));
    }
    press(&mut h, Key::Enter);
    press(&mut h, Key::Backspace);
    agg_gui::clipboard::set_text("PASTED");
    h.command_key(Key::Char('v'), false);
    h.command_key(Key::Char('a'), false);
    h.command_key(Key::Char('x'), false);
    h.command_key(Key::Char('z'), false);
    assert_eq!(h.active_text(), before);
    assert!(!is_dirty(&h));
    assert_eq!(
        agg_gui::clipboard::get_text().as_deref(),
        Some("PASTED"),
        "a refused Cut copies nothing"
    );
}

#[test]
fn find_selects_matches_but_replace_changes_nothing() {
    let mut h = harness();
    let before = h.active_text();
    h.state.open_find(true);
    h.settle();
    *h.state.find_query_cell().borrow_mut() = "alpha".into();
    h.state.find_query_changed();
    h.state.find_next();
    h.settle();
    let (anchor, caret) = selection(&h);
    assert_eq!(&before[anchor.min(caret)..anchor.max(caret)], "alpha");
    *h.state.find_replacement_cell().borrow_mut() = "omega".into();
    h.state.replace_current();
    h.state.replace_all();
    h.settle();
    assert_eq!(h.active_text(), before);
    assert!(!is_dirty(&h));
}

//! Undo and scrolling across tab switches, through the real `App`: each document keeps its
//! editor's undo steps and scroll position in a `TextAreaHistory` beside its edit buffer
//! (`document.rs`), and the editor area builds its `TextArea` on it (`ui/editor.rs`), so
//! switching to another tab and back, which rebuilds the editor, loses neither. A reload from
//! disk forgets the steps, so undo never leads back into the text it replaced, and the
//! Markdown Split view's source editor shares the Source view's history.

mod common;

use agg_gui::{Key, Modifiers, TextArea};
use common::{Harness, DESKTOP};
use notewell_core::samples::demo_path;
use notewell_core::{LineEnding, MarkdownView};

/// Two files open, the first one active and its editor focused.
fn two_tabs() -> Harness {
    let mut h = Harness::new(DESKTOP);
    h.state.open_paths(&[
        demo_path("notewell-core/src/workspace.rs"),
        demo_path("notewell-core/src/lib.rs"),
    ]);
    h.settle();
    switch_to(&mut h, 0);
    h
}

fn switch_to(h: &mut Harness, index: usize) {
    h.state.activate(index);
    h.settle();
}

fn type_text(h: &mut Harness, text: &str) {
    for ch in text.chars() {
        h.app.on_key_down(Key::Char(ch), Modifiers::default());
        h.app.on_key_up(Key::Char(ch), Modifiers::default());
    }
    h.settle();
}

fn editor_scroll(h: &Harness) -> f64 {
    h.widget::<TextArea>("TextArea").scroll_offset()
}

#[test]
fn undo_after_switching_tabs_and_back_undoes_the_typing() {
    let mut h = two_tabs();
    let original = h.active_text();
    assert_eq!(h.app.focused_widget_type_name(), Some("TextArea"));
    type_text(&mut h, "xy");
    let typed = h.active_text();
    assert_ne!(typed, original);

    switch_to(&mut h, 1);
    switch_to(&mut h, 0);
    assert_eq!(h.active_text(), typed);
    assert_eq!(h.app.focused_widget_type_name(), Some("TextArea"));
    h.command_key(Key::Char('z'), false);
    h.command_key(Key::Char('z'), false);
    assert_eq!(
        h.active_text(),
        original,
        "each typed character undoes after the switch"
    );
    h.command_key(Key::Char('z'), true);
    assert_eq!(h.active_text().len(), original.len() + 1, "and redoes");
}

#[test]
fn the_scroll_position_survives_switching_tabs() {
    let mut h = two_tabs();
    h.wheel_over("editor-area", -10.0, Modifiers::default());
    let scrolled = editor_scroll(&h);
    assert!(scrolled > 0.0, "the long file scrolls");

    switch_to(&mut h, 1);
    assert_eq!(editor_scroll(&h), 0.0, "the other tab opens at its own top");
    switch_to(&mut h, 0);
    assert_eq!(editor_scroll(&h), scrolled);
}

#[test]
fn each_tab_keeps_its_own_undo_steps() {
    let mut h = two_tabs();
    type_text(&mut h, "a");
    switch_to(&mut h, 1);
    let other = h.active_text();
    h.command_key(Key::Char('z'), false);
    assert_eq!(h.active_text(), other, "the other tab has nothing to undo");
}

#[test]
fn a_reload_from_disk_forgets_the_undo_steps() {
    let mut h = two_tabs();
    type_text(&mut h, "a");
    let reloaded = "fn reloaded() {}\n".to_owned();
    {
        let mut ws = h.state.workspace().borrow_mut();
        let doc = ws.active_document_mut().expect("a document is open");
        doc.reload_from_bytes(reloaded.clone().into_bytes(), None, LineEnding::Lf);
    }
    h.settle();
    h.command_key(Key::Char('z'), false);
    assert_eq!(h.active_text(), reloaded);
}

#[test]
fn the_split_view_source_editor_shares_the_source_view_history() {
    let mut h = Harness::new(DESKTOP);
    h.state.open_paths(&[demo_path("CLAUDE.md")]);
    let set_view = |h: &mut Harness, view: MarkdownView| {
        h.state.set_markdown_view(view);
        h.settle();
    };
    set_view(&mut h, MarkdownView::Source);
    let original = h.active_text();
    type_text(&mut h, "q");
    set_view(&mut h, MarkdownView::Split);
    assert_eq!(
        h.app.focused_widget_type_name(),
        Some("TextArea"),
        "the split view's source editor takes the keyboard"
    );
    h.command_key(Key::Char('z'), false);
    assert_eq!(h.active_text(), original);
}

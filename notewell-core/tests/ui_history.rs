//! Undo and scrolling across tab switches, through the real `App`: each document keeps its
//! editor's undo steps and scroll position in a `TextAreaHistory` beside its edit buffer
//! (`document.rs`), and the editor area builds its `TextArea` on it (`ui/editor.rs`), so
//! switching to another tab and back, which rebuilds the editor, loses neither. A reload from
//! disk forgets the steps, so undo never leads back into the text it replaced, and the
//! Markdown Split view's source editor shares the Source view's history. An edit made outside
//! the editor (in the rendered Markdown view, by Replace or Replace All) is one undo step of its
//! own, which redo re-applies; several Replace clicks in a row undo one at a time, and a
//! Replace All forgets an undone step that redo could otherwise have put back over it. Typing
//! a word is one undo step, as in other editors (agg-gui's TextArea groups a typed run).
//! Undoing or redoing back to the text last loaded or saved shows the tab clean again, and so
//! does writing that text back; a letter typed and deleted again needs saving, as in other
//! editors (`document/saved.rs`).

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
    assert_eq!(
        h.active_text(),
        original,
        "the typed word undoes after the switch"
    );
    h.command_key(Key::Char('z'), true);
    assert_eq!(h.active_text(), typed, "and redoes");
}

#[test]
fn undo_takes_back_a_typed_word_in_one_step() {
    let mut h = Harness::new(DESKTOP);
    h.state.new_tab();
    h.settle();
    assert_eq!(h.app.focused_widget_type_name(), Some("TextArea"));
    type_text(&mut h, "this");
    assert_eq!(h.active_text(), "this");
    h.command_key(Key::Char('z'), false);
    assert_eq!(h.active_text(), "", "one Ctrl+Z removes the whole word");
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

/// The command key with `ch`, as the shells send it.
fn command_char(h: &mut Harness, ch: char, shift: bool) {
    h.command_key(Key::Char(ch), shift);
}

#[test]
fn an_edit_in_the_rendered_view_is_one_undo_step_in_the_source_view() {
    let mut h = Harness::new(DESKTOP);
    h.state.open_paths(&[demo_path("CLAUDE.md")]);
    h.state.set_markdown_view(MarkdownView::Source);
    h.settle();
    let original = h.active_text();
    type_text(&mut h, "q");
    let typed = h.active_text();

    h.state.set_markdown_view(MarkdownView::Rendered);
    h.settle();
    h.click_at(900.0, 300.0, agg_gui::MouseButton::Left);
    type_text(&mut h, "Z");
    let rendered = h.active_text();
    assert_ne!(rendered, typed, "the rendered edit is written back");

    h.state.set_markdown_view(MarkdownView::Source);
    h.settle();
    assert_eq!(h.active_text(), rendered);
    command_char(&mut h, 'z', false);
    assert_eq!(
        h.active_text(),
        typed,
        "undo takes back the rendered edit alone"
    );
    command_char(&mut h, 'z', false);
    assert_eq!(h.active_text(), original, "then the typing");
    command_char(&mut h, 'z', true);
    command_char(&mut h, 'z', true);
    assert_eq!(
        h.active_text(),
        rendered,
        "redo reaches the rendered edit again"
    );
}

/// Replace the first `query` match (or all of them) through the find bar, then give the
/// editor the keyboard back.
fn replace(h: &mut Harness, query: &str, replacement: &str, all: bool) {
    h.state.open_find(true);
    *h.state.find_query_cell().borrow_mut() = query.to_owned();
    h.state.find_query_changed();
    *h.state.find_replacement_cell().borrow_mut() = replacement.to_owned();
    h.settle();
    if all {
        h.state.replace_all();
    } else {
        h.state.replace_current();
    }
    h.settle();
    h.state.close_find();
    h.settle();
    assert_eq!(h.app.focused_widget_type_name(), Some("TextArea"));
}

#[test]
fn replace_is_an_undo_step_and_redo_reapplies_it() {
    let mut h = two_tabs();
    let original = h.active_text();
    replace(&mut h, "Workspace", "Wurkspace", false);
    let replaced = h.active_text();
    assert_ne!(replaced, original);
    command_char(&mut h, 'z', false);
    assert_eq!(
        h.active_text(),
        original,
        "undo restores the text before the replace"
    );
    command_char(&mut h, 'y', false);
    assert_eq!(h.active_text(), replaced, "Ctrl+Y re-applies it");
}

#[test]
fn replace_all_is_one_undo_step_and_redo_reapplies_it() {
    let mut h = two_tabs();
    type_text(&mut h, "k");
    let before = h.active_text();
    replace(&mut h, "Workspace", "Wurkspace", true);
    let replaced = h.active_text();
    assert!(!replaced.contains("Workspace"));
    command_char(&mut h, 'z', false);
    assert_eq!(
        h.active_text(),
        before,
        "one undo takes back every replacement"
    );
    command_char(&mut h, 'y', false);
    assert_eq!(h.active_text(), replaced);
    command_char(&mut h, 'z', false);
    command_char(&mut h, 'z', false);
    assert_eq!(h.active_text().len(), before.len() - 1, "then the typing");
}

#[test]
fn several_replace_clicks_undo_one_at_a_time() {
    let mut h = two_tabs();
    let mut texts = vec![h.active_text()];
    h.state.open_find(true);
    *h.state.find_query_cell().borrow_mut() = "Workspace".to_owned();
    h.state.find_query_changed();
    *h.state.find_replacement_cell().borrow_mut() = "Wurkspace".to_owned();
    h.settle();
    for _ in 0..3 {
        h.state.replace_current();
        h.settle();
        texts.push(h.active_text());
    }
    assert_ne!(texts[2], texts[3], "each click replaced a match");
    h.state.close_find();
    h.settle();
    for back in (0..3).rev() {
        command_char(&mut h, 'z', false);
        assert_eq!(
            h.active_text(),
            texts[back],
            "one replace undone per Ctrl+Z"
        );
    }
}

#[test]
fn replace_all_while_redo_is_pending_forgets_the_redo() {
    let mut h = two_tabs();
    let original = h.active_text();
    type_text(&mut h, "k");
    command_char(&mut h, 'z', false);
    assert_eq!(h.active_text(), original);
    replace(&mut h, "Workspace", "Wurkspace", true);
    let replaced = h.active_text();
    command_char(&mut h, 'y', false);
    assert_eq!(
        h.active_text(),
        replaced,
        "the undone typing cannot be redone over it"
    );
    command_char(&mut h, 'z', false);
    assert_eq!(h.active_text(), original);
    command_char(&mut h, 'y', false);
    assert_eq!(h.active_text(), replaced, "redo re-applies the Replace All");
}

fn active_dirty(h: &Harness) -> bool {
    h.state
        .workspace()
        .borrow()
        .active_document()
        .is_some_and(|d| d.is_dirty())
}

#[test]
fn undoing_back_to_the_save_shows_the_tab_clean() {
    let mut h = two_tabs();
    assert!(!active_dirty(&h));
    type_text(&mut h, "xy");
    assert!(active_dirty(&h));
    h.command_key(Key::Char('z'), false);
    assert!(!active_dirty(&h), "undo back to the text loaded is clean");
    h.command_key(Key::Char('z'), true);
    assert!(active_dirty(&h), "redo is the edit again");

    h.state.save_active();
    h.settle();
    assert!(!active_dirty(&h));
    h.command_key(Key::Char('z'), false);
    assert!(active_dirty(&h), "undo past the save needs saving");
    h.command_key(Key::Char('z'), true);
    assert!(!active_dirty(&h), "redo back to the save is clean");

    // A letter typed and deleted again is an edit, as other editors mark it.
    type_text(&mut h, "q");
    h.app.on_key_down(Key::Backspace, Modifiers::default());
    h.app.on_key_up(Key::Backspace, Modifiers::default());
    h.settle();
    assert!(active_dirty(&h));
}

#[test]
fn writing_the_saved_text_back_leaves_the_tab_clean() {
    let mut h = two_tabs();
    let original = h.active_text();
    let set = |h: &mut Harness, text: String| {
        if let Some(doc) = h.state.workspace().borrow_mut().active_document_mut() {
            doc.set_text(text);
        }
        h.settle();
    };
    set(&mut h, original.replace("fn ", "fx "));
    assert!(active_dirty(&h), "same length, other text");
    set(&mut h, original.clone());
    assert!(!active_dirty(&h));
    type_text(&mut h, "z");
    h.command_key(Key::Char('z'), false);
    assert!(
        !active_dirty(&h),
        "undo back to the written saved text is clean"
    );
}

#[test]
fn undoing_back_to_text_saved_before_the_history_recorded_it_is_clean() {
    let mut h = Harness::new(DESKTOP);
    h.state.open_paths(&[demo_path("CLAUDE.md")]);
    h.state.set_markdown_view(MarkdownView::Source);
    h.settle();
    // The rendered view writes its edit back without recording it in the history, so the
    // save happens while the history has no revision for the text.
    if let Some(doc) = h.state.workspace().borrow_mut().active_document_mut() {
        doc.set_text_from_rendered_view("hello world\n".to_owned());
    }
    h.state.save_active();
    h.settle();
    assert!(!active_dirty(&h));
    type_text(&mut h, "z");
    assert!(active_dirty(&h));
    h.command_key(Key::Char('z'), false);
    assert_eq!(h.active_text(), "hello world\n");
    assert!(
        !active_dirty(&h),
        "undo back to the text saved before the history recorded it is clean"
    );
}

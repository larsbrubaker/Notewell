//! The rendered Markdown view never holds stale text: find and replace actions taken while it
//! shows move the tab to Split (the search runs over the source, and its selection must be
//! seen), any write to the document from outside the view rebuilds it, and a keystroke made in
//! the view in the same frame as an outside write never writes the old text back over it.

mod common;

use agg_gui::{Key, Modifiers, MouseButton};
use common::{Harness, DESKTOP};
use notewell_core::samples::demo_platform;
use notewell_core::MarkdownView;

const NOTES: &str = "/notewell/notes.md";

fn harness() -> Harness {
    let p = demo_platform();
    let body: String = (1..=30).map(|i| format!("alpha line {i}\n\n")).collect();
    p.insert_file(NOTES, body);
    let mut h = Harness::with_workspace(DESKTOP, p, None);
    h.open(&[NOTES]);
    assert_eq!(view(&h), MarkdownView::Rendered);
    h
}

fn view(h: &Harness) -> MarkdownView {
    h.state
        .workspace()
        .borrow()
        .active_document()
        .expect("open")
        .markdown_view
}

/// Click into the rendered text and type `ch` there.
fn type_in_rendered(h: &mut Harness, ch: char) {
    h.click_at(700.0, 200.0, MouseButton::Left);
    h.app.on_key_down(Key::Char(ch), Modifiers::default());
    h.app.on_key_up(Key::Char(ch), Modifiers::default());
    h.settle();
}

fn open_replace(h: &mut Harness) {
    h.state.open_find(true);
    h.settle();
    *h.state.find_query_cell().borrow_mut() = "alpha".to_owned();
    *h.state.find_replacement_cell().borrow_mut() = "omega".to_owned();
    h.state.find_query_changed();
    h.settle();
}

#[test]
fn replace_all_from_the_rendered_view_keeps_the_replacements() {
    let mut h = harness();
    open_replace(&mut h);
    assert_eq!(
        view(&h),
        MarkdownView::Split,
        "opening find shows the source"
    );
    h.state.set_markdown_view(MarkdownView::Rendered);
    h.settle();
    h.click_named("find-replace-all");
    assert_eq!(view(&h), MarkdownView::Split, "replacing shows the source");
    assert!(!h.active_text().contains("alpha"));

    h.state.set_markdown_view(MarkdownView::Rendered);
    h.settle();
    type_in_rendered(&mut h, 'Z');
    let text = h.active_text();
    assert!(text.contains('Z'), "the keystroke landed: {text:?}");
    assert!(
        !text.contains("alpha"),
        "the replacements are kept: {text:?}"
    );
    assert_eq!(text.matches("omega").count(), 30);
}

#[test]
fn find_next_and_replace_from_the_rendered_view_show_the_source() {
    let mut h = harness();
    open_replace(&mut h);
    for action in [
        |h: &Harness| h.state.find_next(),
        |h: &Harness| h.state.find_prev(),
        |h: &Harness| h.state.replace_current(),
    ] {
        h.state.set_markdown_view(MarkdownView::Rendered);
        h.settle();
        action(&h);
        h.settle();
        assert_eq!(view(&h), MarkdownView::Split);
    }
    assert!(h.active_text().contains("omega"), "Replace replaced");
}

#[test]
fn a_write_from_outside_rebuilds_the_rendered_view() {
    let mut h = harness();
    {
        let mut ws = h.state.workspace().borrow_mut();
        let doc = ws.active_document_mut().expect("open");
        let text = doc.text().replace("alpha", "omega");
        doc.set_text(text);
    }
    h.settle();
    type_in_rendered(&mut h, 'Z');
    let text = h.active_text();
    assert!(text.contains('Z'), "the keystroke landed: {text:?}");
    assert!(
        !text.contains("alpha"),
        "the outside write is kept: {text:?}"
    );
}

#[test]
fn a_reload_in_the_same_frame_as_a_keystroke_is_not_written_over() {
    let mut h = harness();
    h.click_at(700.0, 200.0, MouseButton::Left);
    // The keystroke reaches the view, and before the frame that would write it back, the
    // poll reloads the (clean) tab from a changed file.
    h.app.on_key_down(Key::Char('Z'), Modifiers::default());
    h.app.on_key_up(Key::Char('Z'), Modifiers::default());
    h.platform.change_externally(NOTES, "theirs\n");
    assert!(h.state.check_disk_now());
    h.settle();
    assert_eq!(
        h.active_text(),
        "theirs\n",
        "the reload is not written over"
    );
    let ws = h.state.workspace().borrow();
    assert!(!ws.active_document().expect("open").is_dirty());
}

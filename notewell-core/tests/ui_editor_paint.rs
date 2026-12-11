//! What moving the caret, scrolling and typing cost the code editor's text bitmap, through the
//! real app tree: the editor `TextArea` (frameless, over the editor's background) keeps its text
//! in a cached over-scan band and draws the caret over it, so a caret move by an arrow key or a
//! click repaints none of that bitmap, a scroll that stays inside the band (a wheel notch, a Down
//! past the view's last line) only moves its blit, a move that scrolls further repaints it at
//! most once and never again on the frames after with no event, and a typed key or Backspace
//! repaints only the strip of the lines it changed. Read through the area's public raster
//! counters (`TextArea::debug_raster_count`, `debug_strip_raster_count`) across the frames that
//! follow each event.

mod common;

use agg_gui::{Key, Modifiers, MouseButton, TextArea};
use common::{Harness, DESKTOP};
use notewell_core::samples::demo_path;

/// The editor's rasters so far.
fn rasters(h: &Harness) -> u64 {
    h.widget::<TextArea>("TextArea").debug_raster_count()
}

/// The editor's strip rasters (repaints of only the changed lines' rows) so far.
fn strips(h: &Harness) -> u64 {
    h.widget::<TextArea>("TextArea").debug_strip_raster_count()
}

/// The editor's scroll offset.
fn offset(h: &Harness) -> f64 {
    h.widget::<TextArea>("TextArea").scroll_offset()
}

/// A long source file open, the caret placed mid-document and mid-view by a click, Ctrl+Home,
/// PageDowns and Ups, and the pointer resting over the text (so hover does not change later).
fn editor_mid_document() -> Harness {
    let mut h = Harness::new(DESKTOP);
    h.open(&[demo_path("notewell-core/src/workspace.rs")
        .to_str()
        .expect("utf-8 path")]);
    let r = h.rect("editor-area");
    let (x, y) = h.shell(r.x + r.width / 2.0, r.y + r.height / 2.0);
    h.click_at(x, y, MouseButton::Left);
    h.command_key(Key::Home, false);
    for _ in 0..3 {
        press(&mut h, Key::PageDown);
    }
    // PageDown leaves the caret on the view's last line: bring it inside the view, so a Down
    // does not scroll.
    for _ in 0..10 {
        press(&mut h, Key::ArrowUp);
    }
    h
}

/// Press and release `key` without modifiers, then let the frames after it land.
fn press(h: &mut Harness, key: Key) {
    let mods = Modifiers::default();
    h.app.on_key_down(key.clone(), mods);
    h.app.on_key_up(key, mods);
    h.settle();
}

#[test]
fn arrow_keys_repaint_no_text() {
    let mut h = editor_mid_document();
    for key in [
        Key::ArrowRight,
        Key::ArrowLeft,
        Key::ArrowDown,
        Key::ArrowUp,
        Key::End,
        Key::Home,
    ] {
        let before = rasters(&h);
        press(&mut h, key.clone());
        assert_eq!(rasters(&h), before, "{key:?} repaints none of the text");
    }
}

#[test]
fn a_click_that_places_the_caret_repaints_no_text() {
    let mut h = editor_mid_document();
    let r = h.rect("editor-area");
    for (dx, dy) in [(120.0, 80.0), (260.0, 140.0), (90.0, 230.0)] {
        let (x, y) = h.shell(r.x + dx, r.y + r.height - dy);
        let before = rasters(&h);
        h.click_at(x, y, MouseButton::Left);
        assert_eq!(
            rasters(&h),
            before,
            "a click at ({dx}, {dy}) repaints no text"
        );
    }
}

#[test]
fn a_caret_move_that_scrolls_repaints_the_text_at_most_once() {
    let mut h = editor_mid_document();
    let start = h.widget::<TextArea>("TextArea").scroll_offset();
    // Walk the caret off the bottom of the view: every Down past it scrolls one line.
    for i in 0..60 {
        let before = rasters(&h);
        press(&mut h, Key::ArrowDown);
        // The text repaints for the scroll when it is drawn at the live offset, and not even
        // then when the scroll stays inside a retained band; never on a later frame.
        let rasters_now = rasters(&h) - before;
        assert!(rasters_now <= 1, "Down {i}: {rasters_now} repaints");
    }
    let end = h.widget::<TextArea>("TextArea").scroll_offset();
    assert!(
        end > start,
        "the caret moves scrolled the view (offset {start} before, {end} after)"
    );
}

#[test]
fn a_typed_key_repaints_the_text_once() {
    let mut h = editor_mid_document();
    for c in ['a', 'b', 'c'] {
        let before = rasters(&h);
        press(&mut h, Key::Char(c));
        assert_eq!(rasters(&h) - before, 1, "typing {c:?} repaints once");
    }
}

#[test]
fn a_typed_key_and_backspace_repaint_only_their_strip() {
    let mut h = editor_mid_document();
    for key in [
        Key::Char('q'),
        Key::Backspace,
        Key::Char('z'),
        Key::Backspace,
    ] {
        let (r0, s0) = (rasters(&h), strips(&h));
        press(&mut h, key.clone());
        assert_eq!(
            (rasters(&h) - r0, strips(&h) - s0),
            (1, 1),
            "{key:?}: one raster, and it is a strip"
        );
    }
}

#[test]
fn a_wheel_notch_inside_the_band_repaints_no_text() {
    let mut h = editor_mid_document();
    for notch in [-1.0, 1.0, -1.0, -1.0] {
        let (before, at) = (rasters(&h), offset(&h));
        h.wheel_over("editor-area", notch, Modifiers::default());
        assert_ne!(offset(&h), at, "notch {notch} scrolled");
        assert_eq!(rasters(&h), before, "notch {notch} repaints no text");
    }
}

#[test]
fn a_down_that_scrolls_inside_the_band_repaints_no_text() {
    let mut h = editor_mid_document();
    // Walk the caret to the view's last line without scrolling.
    let at = offset(&h);
    let mut guard = 0;
    loop {
        let before = rasters(&h);
        press(&mut h, Key::ArrowDown);
        assert_eq!(
            rasters(&h),
            before,
            "a Down inside the view repaints no text"
        );
        if offset(&h) != at {
            break;
        }
        guard += 1;
        assert!(guard < 100, "the Downs never scrolled");
    }
    // That Down scrolled one line; so do the next ones, inside the band.
    for i in 0..3 {
        let (before, at) = (rasters(&h), offset(&h));
        press(&mut h, Key::ArrowDown);
        assert!(offset(&h) > at, "Down {i} scrolled");
        assert_eq!(rasters(&h), before, "Down {i} repaints no text");
    }
}

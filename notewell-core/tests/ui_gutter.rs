//! The line-number gutter beside the code editor (`ui/gutter.rs`) reads where each source line
//! starts from the editor's scroll watch, which the `TextArea` publishes when it wraps. The
//! editor is rebuilt on a theme change and on every tab switch, and the rebuilt area takes over
//! the wrap of the one before it (agg-gui's parked layout) with nothing to wrap again: the
//! gutter must still number every line it shows, not only the first.

mod common;

use agg_gui::ThemePreference;
use common::{Harness, DESKTOP};
use notewell_core::samples::demo_path;
use notewell_core::ui::gutter::LineGutter;

fn shown(h: &Harness) -> Vec<usize> {
    h.widget::<LineGutter>("LineGutter").shown_line_numbers()
}

/// Two files open, the first one active.
fn two_tabs() -> Harness {
    let mut h = Harness::new(DESKTOP);
    h.state.open_paths(&[
        demo_path("notewell-core/src/workspace.rs"),
        demo_path("notewell-core/src/lib.rs"),
    ]);
    h.settle();
    h.state.activate(0);
    h.settle();
    h
}

#[test]
fn the_gutter_numbers_every_shown_line_after_a_theme_change() {
    let mut h = two_tabs();
    let before = shown(&h);
    assert!(before.len() > 10, "setup: a screenful of lines, {before:?}");
    let other = if h.state.is_dark() {
        ThemePreference::Light
    } else {
        ThemePreference::Dark
    };
    h.state.set_theme_preference(other);
    h.settle();
    assert_eq!(shown(&h), before);
}

#[test]
fn the_gutter_numbers_every_shown_line_after_a_tab_switch() {
    let mut h = two_tabs();
    let before = shown(&h);
    assert!(before.len() > 10, "setup: a screenful of lines, {before:?}");
    h.state.activate(1);
    h.settle();
    h.state.activate(0);
    h.settle();
    assert_eq!(shown(&h), before);
}

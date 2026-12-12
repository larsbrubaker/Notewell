//! The line-number gutter beside the code editor (`ui/gutter.rs`) reads where each source line
//! starts from the editor's scroll watch, which the `TextArea` publishes when it wraps. The
//! editor is rebuilt on a theme change and on every tab switch, and the rebuilt area takes over
//! the wrap of the one before it (agg-gui's parked layout) with nothing to wrap again: the
//! gutter must still number every line it shows, not only the first. A large file is wrapped
//! only where it is shown, the rows of the other lines estimated until they come into view: the
//! gutter must number the lines in view after a jump to the end or to a line.

mod common;

use agg_gui::{Key, ThemePreference};
use common::{Harness, DESKTOP};
use notewell_core::samples::{demo_path, DEMO_ROOT};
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

/// A large file the editor wraps only where it is shown (agg-gui estimates the rows of lines far
/// from the view and wraps them as they come into it): after Ctrl+End and after Go to Line the
/// gutter numbers a run of lines in view with the caret's line among them.
#[test]
fn the_gutter_numbers_the_lines_in_view_of_a_file_wrapped_where_it_is_shown() {
    let path = std::path::PathBuf::from(DEMO_ROOT).join("wide.txt");
    let text: String = (0..20_000)
        .map(|i| format!("{i} é ü ß {}\n", "ünïcödé wörds ".repeat(i % 12)))
        .collect();
    let mut h = Harness::new(DESKTOP);
    h.state.workspace().borrow_mut().set_word_wrap(true);
    h.platform.insert_file(&path, text);
    h.state.open_paths(&[path]);
    h.settle();
    let contiguous = |s: &[usize]| s.windows(2).all(|w| w[1] == w[0] + 1);

    h.command_key(Key::End, false);
    let end = shown(&h);
    assert!(end.len() > 5 && contiguous(&end), "{end:?}");
    assert_eq!(
        end.last(),
        Some(&20_001),
        "the last line is in view: {end:?}"
    );

    h.state.open_goto();
    h.settle();
    *h.state.goto_input_cell().borrow_mut() = "12345".to_owned();
    h.state.goto_commit();
    h.settle();
    let goto = shown(&h);
    assert!(goto.len() > 5 && contiguous(&goto), "{goto:?}");
    assert!(
        goto.contains(&12_345),
        "Go to Line shows its line: {goto:?}"
    );
}

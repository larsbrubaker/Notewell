//! The editor zoom: Ctrl+= / Ctrl++ / Ctrl+- / Ctrl+0, Ctrl+wheel over the editor (which must
//! not also scroll it), the 50%–300% range in 10% steps, the session round trip, the status
//! bar's percentage (a click resets it). Also that the toolbar still fits a 700 px window with
//! the Markdown view switch showing.
//!
//! `NOTEWELL_SNAPSHOT_DIR=dir cargo test --test ui_zoom` writes the code and rendered views at
//! 150% (`zoom-150-code-*.png`, `zoom-150-markdown-*.png`) and the narrow window's toolbar
//! (`toolbar-fits-700x500.png`).

mod common;

use agg_gui::trackpad_pinch::browser_wheel_notches;
use agg_gui::wheel::WheelDeltaMode;
use agg_gui::{Key, Modifiers, MouseButton, TextArea};
use common::{command, Harness, DESKTOP, NARROW};
use notewell_core::samples::{demo_path, demo_platform};
use notewell_core::ui::status_bar::StatusBar;
use notewell_core::workspace::{ZOOM_MAX, ZOOM_MIN};
use notewell_core::Workspace;

fn code_harness(size: agg_gui::Size) -> Harness {
    let mut h = Harness::new(size);
    h.state
        .open_paths(&[demo_path("notewell-core/src/workspace.rs")]);
    h.settle();
    h
}

fn text_area(h: &Harness) -> &TextArea {
    h.widget::<TextArea>("TextArea")
}

#[test]
fn the_keys_zoom_in_out_and_reset() {
    let mut h = code_harness(DESKTOP);
    assert_eq!(h.state.zoom(), 100);
    let height = text_area(&h).content_height();
    h.command_key(Key::Char('='), false);
    assert_eq!(h.state.zoom(), 110);
    h.command_key(Key::Char('+'), true);
    assert_eq!(h.state.zoom(), 120);
    assert!(
        text_area(&h).content_height() > height * 1.15,
        "the editor's text grew"
    );
    h.command_key(Key::Char('-'), false);
    assert_eq!(h.state.zoom(), 110);
    h.command_key(Key::Char('0'), false);
    assert_eq!(h.state.zoom(), 100);
    assert!((text_area(&h).content_height() - height).abs() < 0.5);
    assert!(
        !h.state
            .workspace()
            .borrow()
            .active_document()
            .expect("open")
            .is_dirty(),
        "the zoom keys type nothing"
    );
}

#[test]
fn the_zoom_stays_in_range_and_on_steps() {
    let mut ws = Workspace::new();
    for _ in 0..40 {
        ws.zoom_by(1);
    }
    assert_eq!(ws.zoom(), ZOOM_MAX);
    for _ in 0..40 {
        ws.zoom_by(-1);
    }
    assert_eq!(ws.zoom(), ZOOM_MIN);
    assert_eq!((ZOOM_MIN, ZOOM_MAX), (50, 300));
    ws.set_zoom(1000);
    assert_eq!(ws.zoom(), 300);
    ws.set_zoom(0);
    assert_eq!(ws.zoom(), 50);
    // Off-step values (an edited session) land back on a step.
    ws.set_zoom(125);
    ws.zoom_by(1);
    assert_eq!(ws.zoom(), 130);
    ws.set_zoom(125);
    ws.zoom_by(-1);
    assert_eq!(ws.zoom(), 120);
}

#[test]
fn the_zoom_survives_a_session_round_trip() {
    let platform = demo_platform();
    let mut ws = Workspace::new();
    ws.set_zoom(170);
    let back = Workspace::restore(&platform, &ws.to_session_json());
    assert_eq!(back.zoom(), 170);
    let old = Workspace::restore(&platform, r#"{ "version": 1 }"#);
    assert_eq!(old.zoom(), 100, "older sessions are at 100%");
    let wild = Workspace::restore(&platform, r#"{ "version": 1, "zoom": 9000 }"#);
    assert_eq!(wild.zoom(), 300, "clamped");
}

#[test]
fn ctrl_wheel_zooms_and_does_not_scroll() {
    let mut h = code_harness(DESKTOP);
    assert_eq!(text_area(&h).scroll_offset(), 0.0);
    for _ in 0..3 {
        h.wheel_over("editor-area", -1.0, command(false));
    }
    assert_eq!(h.state.zoom(), 70, "three notches back");
    assert_eq!(text_area(&h).scroll_offset(), 0.0, "and no scrolling");
    for _ in 0..2 {
        h.wheel_over("editor-area", 1.0, command(false));
    }
    assert_eq!(h.state.zoom(), 90);
    // Half notches (a touchpad) add up to a step.
    h.wheel_over("editor-area", 0.5, command(false));
    assert_eq!(h.state.zoom(), 90);
    h.wheel_over("editor-area", 0.5, command(false));
    assert_eq!(h.state.zoom(), 100);
    assert_eq!(text_area(&h).scroll_offset(), 0.0);
    // Without the modifier the wheel scrolls as before.
    h.wheel_over("editor-area", -3.0, Modifiers::default());
    assert_eq!(h.state.zoom(), 100);
    assert!(text_area(&h).scroll_offset() > 0.0, "a plain wheel scrolls");
}

#[test]
fn one_web_ctrl_wheel_notch_is_one_step() {
    // The web shell maps Ctrl+wheel as a pinch, and Chrome sends one mouse notch as
    // deltaY = 100 CSS px with ctrlKey: several agg-gui notches in one event.
    let (_, notch) = browser_wheel_notches(0.0, -100.0, WheelDeltaMode::Pixel, true);
    assert!(
        notch > 1.0,
        "the web shell's notch is more than one: {notch}"
    );
    let mut h = code_harness(DESKTOP);
    h.wheel_over("editor-area", notch, command(false));
    assert_eq!(h.state.zoom(), 110, "one notch forward is one step");
    h.wheel_over("editor-area", -notch, command(false));
    h.wheel_over("editor-area", -notch, command(false));
    assert_eq!(h.state.zoom(), 90, "one notch back is one step each");
    // Small pinch deltas still add up to a step.
    for _ in 0..4 {
        h.wheel_over("editor-area", 0.25, command(false));
    }
    assert_eq!(h.state.zoom(), 100);
}

#[test]
fn the_status_bar_shows_the_zoom_and_a_click_resets_it() {
    let mut h = code_harness(NARROW);
    h.state.zoom_steps(5);
    h.settle();
    assert_eq!(h.state.zoom(), 150);
    let item = h
        .widget::<StatusBar>("StatusBar")
        .zoom_rect()
        .expect("the zoom shows");
    let bar = h.rect("status-bar");
    let (x, y) = h.shell(
        bar.x + item.x + item.width / 2.0,
        bar.y + item.y + item.height / 2.0,
    );
    h.click_at(x, y, MouseButton::Left);
    assert_eq!(h.state.zoom(), 100);
    assert!(
        h.widget::<StatusBar>("StatusBar").zoom_rect().is_some(),
        "always shown, as in Notepad"
    );
}

#[test]
fn zoomed_views_paint() {
    for size in [DESKTOP, NARROW] {
        let mut h = code_harness(size);
        h.state.zoom_steps(5);
        h.settle();
        assert_eq!(h.state.zoom(), 150);
        h.snapshot("zoom-150-code");
        h.state.open_paths(&[demo_path("README.md")]);
        h.settle();
        h.snapshot("zoom-150-markdown");
        assert_eq!(
            h.state
                .workspace()
                .borrow()
                .active_document()
                .map(|d| d.is_dirty()),
            Some(false),
            "zooming the rendered view does not rewrite the file"
        );
    }
}

#[test]
fn the_toolbar_fits_a_narrow_window_with_the_markdown_switch() {
    let mut h = Harness::new(NARROW);
    h.state.open_paths(&[demo_path("README.md")]);
    h.settle();
    let switch = h.rect("markdown-view");
    let open = h.rect("open-button");
    assert!(open.x + open.width < switch.x, "nothing overlaps");
    assert!(
        switch.x + switch.width <= NARROW.width - 4.0,
        "the switch ends at {} in a {} px window",
        switch.x + switch.width,
        NARROW.width
    );
    // And nothing is painted in the last columns of the toolbar band (the switch's rounded
    // end is not clipped).
    let toolbar = h.rect("toolbar");
    let pixels = h.frame();
    let w = NARROW.width as usize;
    let top = (NARROW.height - (toolbar.y + toolbar.height)) as usize;
    let rows = top + 2..top + toolbar.height as usize - 2;
    let at = |x: usize, y: usize| -> [u8; 4] {
        let i = (y * w + x) * 4;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    let background = at(w - 1, top + 2);
    for y in rows {
        for x in w - 4..w {
            assert_eq!(at(x, y), background, "something is painted at ({x}, {y})");
        }
    }
    h.snapshot("toolbar-fits");
}

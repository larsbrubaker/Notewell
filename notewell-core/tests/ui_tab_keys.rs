//! Switching document tabs from the keyboard through the real `App`: Ctrl+Tab /
//! Ctrl+Shift+Tab (the platform's command key, and Ctrl on macOS too) and Ctrl+PageDown /
//! Ctrl+PageUp go to the next / previous tab, wrapping at either end, while the editor holds
//! the keyboard. The editor takes a plain Tab (it indents), so this is also the check that
//! agg-gui hands Ctrl+Tab to the app's shortcut handler before its own focus traversal, and
//! that the chord never reaches the editor as text; the editor moves the caret a page on a
//! plain PageDown, so this also checks that it leaves the Ctrl chord to the app.

mod common;

use agg_gui::{Key, Modifiers};
use common::{command, Harness, DESKTOP};
use notewell_core::samples::demo_path;
use notewell_core::ui::handle_shortcut;

/// Three files open, the last one active, the editor focused.
fn three_tabs() -> Harness {
    let mut h = Harness::new(DESKTOP);
    h.state.open_paths(&[
        demo_path("README.md"),
        demo_path("notewell-core/src/lib.rs"),
        demo_path("notewell-core/src/workspace.rs"),
    ]);
    h.settle();
    assert_eq!(active(&h), 2, "the last file opened is active");
    assert_eq!(
        h.app.focused_widget_type_name(),
        Some("TextArea"),
        "the editor holds the keyboard, as after opening a file"
    );
    h
}

fn active(h: &Harness) -> usize {
    h.state
        .workspace()
        .borrow()
        .active_index()
        .expect("a tab is active")
}

/// Press and release `key` with `mods` through the `App`, as the shells do.
fn chord(h: &mut Harness, key: Key, mods: Modifiers) {
    h.app.on_key_down(key.clone(), mods);
    h.app.on_key_up(key, mods);
    h.settle();
}

/// The text of every open document, to show no key landed in one.
fn texts(h: &Harness) -> Vec<String> {
    h.state
        .workspace()
        .borrow()
        .documents()
        .iter()
        .map(|d| d.text())
        .collect()
}

#[test]
fn ctrl_tab_and_ctrl_shift_tab_switch_tabs_and_wrap() {
    let mut h = three_tabs();
    let before = texts(&h);

    chord(&mut h, Key::Tab, command(false));
    assert_eq!(
        active(&h),
        0,
        "Ctrl+Tab from the last tab wraps to the first"
    );
    chord(&mut h, Key::Tab, command(false));
    assert_eq!(active(&h), 1, "Ctrl+Tab goes to the next tab");
    chord(&mut h, Key::Tab, command(true));
    assert_eq!(active(&h), 0, "Ctrl+Shift+Tab goes to the previous tab");
    chord(&mut h, Key::Tab, command(true));
    assert_eq!(
        active(&h),
        2,
        "Ctrl+Shift+Tab from the first tab wraps to the last"
    );

    assert_eq!(texts(&h), before, "no tab character went into a document");
    assert_eq!(
        h.app.focused_widget_type_name(),
        Some("TextArea"),
        "the editor keeps the keyboard"
    );
}

/// Ctrl+PageDown / Ctrl+PageUp switch and wrap the same way, through the `App` with the
/// editor focused: the editor moves the caret a page on a plain PageDown but leaves the
/// Ctrl chord to the app. This is the way to switch tabs on the web, where the browser keeps
/// Ctrl+Tab.
#[test]
fn ctrl_page_down_and_up_switch_tabs_like_ctrl_tab() {
    let mut h = three_tabs();
    let before = texts(&h);
    chord(&mut h, Key::PageDown, command(false));
    assert_eq!(
        active(&h),
        0,
        "Ctrl+PageDown from the last tab wraps to the first"
    );
    chord(&mut h, Key::PageDown, command(false));
    assert_eq!(active(&h), 1, "Ctrl+PageDown goes to the next tab");
    chord(&mut h, Key::PageUp, command(false));
    assert_eq!(active(&h), 0, "Ctrl+PageUp goes to the previous tab");
    chord(&mut h, Key::PageUp, command(false));
    assert_eq!(
        active(&h),
        2,
        "Ctrl+PageUp from the first tab wraps to the last"
    );
    chord(&mut h, Key::Tab, command(false));
    assert_eq!(active(&h), 0, "Ctrl+Tab wraps the same way");
    chord(&mut h, Key::Tab, command(true));
    assert_eq!(active(&h), 2);
    assert_eq!(texts(&h), before, "no document changed");
    assert_eq!(
        h.app.focused_widget_type_name(),
        Some("TextArea"),
        "the editor keeps the keyboard"
    );
}

/// Each document's name with its text, in tab order.
fn names_and_texts(h: &Harness) -> Vec<(String, String)> {
    h.state
        .workspace()
        .borrow()
        .documents()
        .iter()
        .map(|d| (d.name().to_owned(), d.text()))
        .collect()
}

/// Ctrl+Shift+PageUp / Ctrl+Shift+PageDown, through the `App` with the editor focused, move
/// the active tab one place left / right in agg-gui's tab strip (the editor and the shortcut
/// handler both leave the chord to it). The tab stays active, no text changes and the editor
/// keeps the keyboard.
#[test]
fn ctrl_shift_page_keys_move_the_active_tab_with_the_editor_focused() {
    let mut h = three_tabs();
    let mut before = names_and_texts(&h);
    let names =
        |h: &Harness| -> Vec<String> { names_and_texts(h).into_iter().map(|(n, _)| n).collect() };
    assert_eq!(names(&h), ["README.md", "lib.rs", "workspace.rs"]);

    chord(&mut h, Key::PageUp, command(true));
    assert_eq!(
        names(&h),
        ["README.md", "workspace.rs", "lib.rs"],
        "moved left"
    );
    assert_eq!(active(&h), 1, "the moved tab stays active");
    chord(&mut h, Key::PageUp, command(true));
    assert_eq!(names(&h), ["workspace.rs", "README.md", "lib.rs"]);
    assert_eq!(active(&h), 0);
    chord(&mut h, Key::PageUp, command(true));
    assert_eq!(active(&h), 0, "nothing further left");

    chord(&mut h, Key::PageDown, command(true));
    assert_eq!(
        names(&h),
        ["README.md", "workspace.rs", "lib.rs"],
        "moved right"
    );
    assert_eq!(active(&h), 1);

    let mut after = names_and_texts(&h);
    before.sort();
    after.sort();
    assert_eq!(after, before, "every document kept its text");
    assert_eq!(
        h.app.focused_widget_type_name(),
        Some("TextArea"),
        "the editor keeps the keyboard"
    );
}

/// Plain Ctrl+Tab switches tabs on every platform, macOS included, where Cmd+Tab belongs to
/// the system's app switcher and never reaches the window.
#[test]
fn plain_ctrl_tab_switches_tabs_on_every_platform() {
    let mut h = three_tabs();
    let ctrl = |shift| Modifiers {
        ctrl: true,
        shift,
        ..Modifiers::default()
    };
    chord(&mut h, Key::Tab, ctrl(false));
    assert_eq!(active(&h), 0);
    chord(&mut h, Key::Tab, ctrl(true));
    assert_eq!(active(&h), 2);
}

/// One file open, the editor focused.
fn one_tab() -> Harness {
    let mut h = Harness::new(DESKTOP);
    h.state
        .open_paths(&[demo_path("notewell-core/src/workspace.rs")]);
    h.settle();
    assert_eq!(h.app.focused_widget_type_name(), Some("TextArea"));
    h
}

/// With fewer than two tabs there is nothing to switch to, so Ctrl+Tab is left to agg-gui's
/// focus traversal: the keyboard can always leave the editor, which takes a plain Tab.
#[test]
fn ctrl_tab_with_one_tab_moves_focus_out_of_the_editor() {
    let mut h = one_tab();
    assert!(!handle_shortcut(&h.state, &Key::Tab, command(false)));
    chord(&mut h, Key::Tab, command(false));
    assert_eq!(active(&h), 0, "still the one tab");
    assert_ne!(
        h.app.focused_widget_type_name(),
        Some("TextArea"),
        "Ctrl+Tab moved the keyboard out of the editor"
    );
    let empty = Harness::new(DESKTOP);
    assert!(!handle_shortcut(&empty.state, &Key::Tab, command(false)));
    assert!(!handle_shortcut(&empty.state, &Key::Tab, command(true)));
}

#[test]
fn ctrl_alt_tab_and_ctrl_shift_page_keys_do_not_switch_tabs() {
    let h = three_tabs();
    let ctrl_alt = Modifiers {
        alt: true,
        ..command(false)
    };
    assert!(!handle_shortcut(&h.state, &Key::Tab, ctrl_alt));
    // Ctrl+Shift+PageUp / PageDown move a tab in the tab strip; they do not switch.
    assert!(!handle_shortcut(&h.state, &Key::PageDown, command(true)));
    assert!(!handle_shortcut(&h.state, &Key::PageUp, command(true)));
    assert_eq!(active(&h), 2, "no chord switched tabs");
}

/// F6 / Shift+F6 move the keyboard to the next / previous area (agg-gui's focus traversal),
/// the Windows pane-cycling key, so the keyboard can leave the editor without the mouse.
#[test]
fn f6_and_shift_f6_move_focus_between_areas() {
    let mut h = one_tab();
    chord(&mut h, Key::F(6), Modifiers::default());
    assert_ne!(
        h.app.focused_widget_type_name(),
        Some("TextArea"),
        "F6 moved the keyboard out of the editor"
    );
    let shift = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    chord(&mut h, Key::F(6), shift);
    assert_eq!(
        h.app.focused_widget_type_name(),
        Some("TextArea"),
        "Shift+F6 brought it back"
    );
    assert!(handle_shortcut(&h.state, &Key::F(6), Modifiers::default()));
}

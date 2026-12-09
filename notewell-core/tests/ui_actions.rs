//! `AppState`'s actions and the shortcut table, without pixels where none are needed: the
//! close queue and its Save / Don't Save / Cancel answers, Close Others, the shortcuts, Reveal
//! in Sidebar, the window title, and the session round trip. The tab menu is opened with a
//! real right-click through the `App`.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use agg_gui::{
    find_widget_by_type, find_widget_screen_rect, App, Framebuffer, GfxCtx, Key, Modifiers,
    MouseButton, Size, ThemePreference, Widget,
};
use notewell_core::samples::{demo_path, demo_platform, DEMO_ROOT};
use notewell_core::ui::doc_tabs::DocTabs;
use notewell_core::ui::handle_shortcut;
use notewell_core::{
    build_app, install_theme_and_fonts, AppState, MemoryPlatform, Platform, Workspace,
};

fn state_over(platform: &Rc<MemoryPlatform>, workspace: Workspace) -> AppState {
    let fonts = install_theme_and_fonts(1.0).expect("bundled fonts load");
    // The OS reads as Dark, so nothing depends on the host's theme.
    AppState::with_theme_detector(
        workspace,
        Rc::clone(platform) as Rc<dyn Platform>,
        fonts,
        Rc::new(|| ThemePreference::Dark),
    )
}

fn demo_state() -> (AppState, Rc<MemoryPlatform>) {
    let platform = Rc::new(demo_platform());
    let state = state_over(&platform, Workspace::new());
    (state, platform)
}

fn command() -> Modifiers {
    let mac = agg_gui::current_platform() == agg_gui::Platform::MacOS;
    Modifiers {
        ctrl: !mac,
        meta: mac,
        ..Modifiers::default()
    }
}

fn names(state: &AppState) -> Vec<String> {
    state
        .workspace()
        .borrow()
        .documents()
        .iter()
        .map(|d| d.name().to_owned())
        .collect()
}

fn edit(state: &AppState, index: usize, text: &str) {
    state
        .workspace()
        .borrow_mut()
        .document_mut(index)
        .expect("open")
        .set_text(text.to_owned());
}

#[test]
fn shortcuts_run_their_actions() {
    let (state, _) = demo_state();
    state.open_paths(&[PathBuf::from(DEMO_ROOT)]);
    assert!(handle_shortcut(&state, &Key::Char('n'), command()));
    assert!(handle_shortcut(&state, &Key::Char('N'), command()));
    assert_eq!(names(&state), vec!["Untitled-1", "Untitled-2"]);
    assert!(handle_shortcut(&state, &Key::PageUp, command()));
    assert_eq!(state.workspace().borrow().active_index(), Some(0));
    assert!(handle_shortcut(&state, &Key::PageDown, command()));
    assert_eq!(state.workspace().borrow().active_index(), Some(1));
    let visible = state.workspace().borrow().sidebar_visible();
    assert!(handle_shortcut(&state, &Key::Char('b'), command()));
    assert_ne!(state.workspace().borrow().sidebar_visible(), visible);
    assert!(handle_shortcut(&state, &Key::Char('w'), command()));
    assert_eq!(names(&state), vec!["Untitled-1"]);
    assert!(!handle_shortcut(
        &state,
        &Key::Char('w'),
        Modifiers::default()
    ));
    assert!(!handle_shortcut(&state, &Key::Char('q'), command()));
}

#[test]
fn open_shortcuts_use_the_dialogs() {
    let (state, platform) = demo_state();
    platform.queue_open_files(vec![demo_path("README.md"), demo_path("Cargo.toml")]);
    assert!(handle_shortcut(&state, &Key::Char('o'), command()));
    assert_eq!(names(&state), vec!["README.md", "Cargo.toml"]);
    platform.queue_folder(Some(demo_path("web")));
    let shift = Modifiers {
        shift: true,
        ..command()
    };
    assert!(handle_shortcut(&state, &Key::Char('O'), shift));
    assert_eq!(
        state.workspace().borrow().sidebar_root(),
        Some(demo_path("web").as_path())
    );
}

#[test]
fn save_from_the_confirm_sheet_writes_and_closes() {
    let (state, platform) = demo_state();
    state.open_paths(&[demo_path("Cargo.toml")]);
    edit(&state, 0, "[package]\n");
    state.close_active();
    assert!(state.confirm_visible().get());
    assert_eq!(state.pending_close_name().as_deref(), Some("Cargo.toml"));
    state.confirm_save();
    assert!(!state.confirm_visible().get());
    assert!(names(&state).is_empty());
    let written = platform.file(demo_path("Cargo.toml")).expect("still there");
    assert!(written.starts_with(b"[package]"));
}

#[test]
fn saving_an_untitled_tab_from_the_sheet_asks_for_a_name() {
    let (state, platform) = demo_state();
    state.new_tab();
    edit(&state, 0, "notes\n");
    state.close_tab(0);
    assert!(state.confirm_visible().get());
    // The save dialog is cancelled: the tab stays and the sheet goes.
    platform.queue_save_path(None);
    state.confirm_save();
    assert!(!state.confirm_visible().get());
    assert_eq!(names(&state), vec!["Untitled-1"]);
    // Now with a name.
    state.close_tab(0);
    platform.queue_save_path(Some(demo_path("notes.txt")));
    state.confirm_save();
    assert!(names(&state).is_empty());
    assert!(platform.file(demo_path("notes.txt")).is_some());
}

#[test]
fn close_others_closes_clean_tabs_and_asks_about_dirty_ones() {
    let (state, _) = demo_state();
    state.open_paths(&[
        demo_path("README.md"),
        demo_path("Cargo.toml"),
        demo_path("CLAUDE.md"),
        demo_path("web/index.html"),
    ]);
    edit(&state, 1, "dirty\n");
    edit(&state, 3, "dirty\n");
    state.close_others(2);
    assert!(state.confirm_visible().get());
    assert_eq!(names(&state), vec!["Cargo.toml", "CLAUDE.md", "index.html"]);
    assert_eq!(state.pending_close_name().as_deref(), Some("Cargo.toml"));
    state.confirm_discard();
    assert_eq!(state.pending_close_name().as_deref(), Some("index.html"));
    state.confirm_cancel();
    assert_eq!(names(&state), vec!["CLAUDE.md", "index.html"]);
    assert!(!state.confirm_visible().get());
}

#[test]
fn close_to_the_right_keeps_the_left() {
    let (state, _) = demo_state();
    state.open_paths(&[
        demo_path("README.md"),
        demo_path("Cargo.toml"),
        demo_path("CLAUDE.md"),
    ]);
    state.close_to_right(0);
    assert_eq!(names(&state), vec!["README.md"]);
    assert!(!state.confirm_visible().get());
}

#[test]
fn reveal_in_sidebar_and_the_window_title() {
    let (state, platform) = demo_state();
    state.open_paths(&[demo_path("web/src/main.ts")]);
    state.sync_frame();
    assert_eq!(platform.window_title(), "main.ts — Notewell");
    edit(&state, 0, "changed\n");
    state.sync_frame();
    assert_eq!(platform.window_title(), "● main.ts — Notewell");
    state.reveal_in_sidebar(0);
    assert_eq!(
        state.workspace().borrow().sidebar_root(),
        Some(Path::new("/notewell/web/src"))
    );
}

#[test]
fn an_edited_preview_is_kept_by_the_frame_sync() {
    let (state, _) = demo_state();
    state.open_preview(&demo_path("README.md"));
    assert!(state.workspace().borrow().documents()[0].preview);
    edit(&state, 0, "typed\n");
    state.sync_frame();
    assert!(!state.workspace().borrow().documents()[0].preview);
}

#[test]
fn open_failures_reach_the_status_bar() {
    let (state, _) = demo_state();
    state.open_paths(&[PathBuf::from("/nowhere/missing.txt")]);
    assert!(
        state.message().starts_with("Could not open"),
        "{}",
        state.message()
    );
}

#[test]
fn the_session_round_trips_through_the_platform() {
    let (state, platform) = demo_state();
    state.open_paths(&[PathBuf::from(DEMO_ROOT), demo_path("README.md")]);
    state.new_tab();
    edit(&state, 1, "unsaved words\n");
    state.save_session();
    let restored = state_over(&platform, Workspace::load_session(&*platform));
    assert_eq!(names(&restored), vec!["README.md", "Untitled-1"]);
    assert_eq!(
        restored.workspace().borrow().documents()[1].text(),
        "unsaved words\n"
    );
}

/// One frame of `app` at `size`.
fn frame(app: &mut App, size: Size) {
    app.layout(size);
    let mut fb = Framebuffer::new(size.width as u32, size.height as u32);
    let mut ctx = GfxCtx::new(&mut fb);
    app.paint(&mut ctx);
}

#[test]
fn a_right_click_opens_the_tab_menu_and_a_click_away_closes_it() {
    let size = Size::new(1280.0, 800.0);
    let (state, _) = demo_state();
    state.open_paths(&[demo_path("README.md"), demo_path("Cargo.toml")]);
    let mut app = build_app(state.clone());
    for _ in 0..3 {
        frame(&mut app, size);
    }
    let strip = find_widget_screen_rect(app.root(), "doc-tabs").expect("tab strip");
    let tabs = |app: &App| -> bool {
        find_widget_by_type(app.root(), "DocTabs")
            .and_then(|w| w.as_any())
            .and_then(|a| a.downcast_ref::<DocTabs>())
            .expect("tab strip")
            .has_active_modal()
    };
    let (x, y) = (strip.x + 30.0, size.height - (strip.y + strip.height / 2.0));
    app.on_mouse_move(x, y);
    app.on_mouse_down(x, y, MouseButton::Right, Modifiers::default());
    app.on_mouse_up(x, y, MouseButton::Right, Modifiers::default());
    frame(&mut app, size);
    assert!(tabs(&app), "the menu is open");
    // A press far from the menu closes it and does nothing else.
    app.on_mouse_move(1200.0, 700.0);
    app.on_mouse_down(1200.0, 700.0, MouseButton::Left, Modifiers::default());
    app.on_mouse_up(1200.0, 700.0, MouseButton::Left, Modifiers::default());
    frame(&mut app, size);
    assert!(!tabs(&app), "the menu closed");
    assert_eq!(names(&state), vec!["README.md", "Cargo.toml"]);
}

#[test]
fn restore_notices_reach_the_status_bar() {
    let (state, platform) = demo_state();
    state.open_paths(&[demo_path("README.md")]);
    edit(&state, 0, "my edits\n");
    state.save_session();
    platform.insert_file(demo_path("README.md"), "edited elsewhere\n");
    let restored = state_over(&platform, Workspace::load_session(&*platform));
    assert_eq!(names(&restored), vec!["README.md", "README.md (conflict)"]);
    assert!(
        restored.message().contains("changed on disk"),
        "{}",
        restored.message()
    );
}

#[test]
fn the_line_ending_toggle_takes_cr_to_lf() {
    let (state, platform) = demo_state();
    platform.insert_file("/mac.txt", b"a\rb\r".to_vec());
    state.open_paths(&[PathBuf::from("/mac.txt")]);
    let ending = |state: &AppState| state.workspace().borrow().documents()[0].line_ending();
    assert_eq!(ending(&state), notewell_core::LineEnding::Cr);
    state.toggle_line_ending();
    assert_eq!(ending(&state), notewell_core::LineEnding::Lf);
    state.toggle_line_ending();
    assert_eq!(ending(&state), notewell_core::LineEnding::CrLf);
    state.toggle_line_ending();
    assert_eq!(ending(&state), notewell_core::LineEnding::Lf);
}

#[test]
fn save_as_onto_a_dirty_open_file_explains_in_the_status_bar() {
    let (state, platform) = demo_state();
    state.open_paths(&[demo_path("README.md"), demo_path("Cargo.toml")]);
    edit(&state, 0, "unsaved\n");
    platform.queue_save_path(Some(demo_path("README.md")));
    state.save_active_as();
    assert!(
        state.message().contains("open in another tab"),
        "{}",
        state.message()
    );
    assert_eq!(names(&state), vec!["README.md", "Cargo.toml"]);
}

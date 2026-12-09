//! The theme: System (the default) follows the OS, Light and Dark pin one; the choice lives in
//! the session as `theme`, and the toolbar's theme button opens a System / Light / Dark menu.
//!
//! The OS is never asked: every `AppState` here gets a scripted detector
//! (`AppState::with_theme_detector`), so the tests pass whatever theme the host is in, and
//! the poll interval runs on agg-gui's virtual clock.
//!
//! `NOTEWELL_SNAPSHOT_DIR=dir cargo test --test ui_theme` writes the open menu in both
//! resolved themes there (`theme-menu-dark-1280x800.png`, `theme-menu-light-1280x800.png`).

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use agg_gui::{
    clock, current_visuals, find_widget_by_type, find_widget_screen_rect, App, Framebuffer, GfxCtx,
    Modifiers, MouseButton, Point, Size, ThemePreference,
};
use notewell_core::samples::{demo_path, demo_platform, DEMO_ROOT};
use notewell_core::ui::theme_menu::ThemeMenuButton;
use notewell_core::ui::theme_state::SYSTEM_THEME_POLL;
use notewell_core::{
    build_app, install_theme_and_fonts, AppState, MemoryPlatform, Platform, Workspace,
};

const DESKTOP: Size = Size::new(1280.0, 800.0);

/// An OS theme the test can switch.
type FakeOs = Rc<Cell<ThemePreference>>;

fn state_with(workspace: Workspace, platform: Rc<MemoryPlatform>, os: &FakeOs) -> AppState {
    let fonts = install_theme_and_fonts(1.0).expect("bundled fonts load");
    let os = Rc::clone(os);
    AppState::with_theme_detector(
        workspace,
        platform as Rc<dyn Platform>,
        fonts,
        Rc::new(move || os.get()),
    )
}

fn fake_os(theme: ThemePreference) -> FakeOs {
    Rc::new(Cell::new(theme))
}

fn state(os: &FakeOs) -> AppState {
    state_with(Workspace::new(), Rc::new(demo_platform()), os)
}

#[test]
fn the_default_is_system() {
    assert_eq!(Workspace::new().theme(), ThemePreference::System);
    let light_os = fake_os(ThemePreference::Light);
    let s = state(&light_os);
    assert_eq!(s.theme_preference(), ThemePreference::System);
    assert!(!s.is_dark(), "System follows a light OS");
    assert!(!current_visuals().is_dark());

    let dark_os = fake_os(ThemePreference::Dark);
    let s = state(&dark_os);
    assert!(s.is_dark(), "System follows a dark OS");
    assert!(current_visuals().is_dark());
}

#[test]
fn the_choice_survives_a_session_round_trip() {
    let os = fake_os(ThemePreference::Dark);
    for choice in [
        ThemePreference::Light,
        ThemePreference::Dark,
        ThemePreference::System,
    ] {
        let s = state(&os);
        s.set_theme_preference(choice);
        let json = s.session_json();
        assert!(
            json.contains(&format!("\"theme\": \"{}\"", choice.key())),
            "{json}"
        );
        let back = Workspace::restore(&*s.platform().clone(), &json);
        assert_eq!(back.theme(), choice);
    }
}

#[test]
fn a_session_without_theme_loads_as_system() {
    let platform = demo_platform();
    for json in [
        r#"{ "version": 1 }"#,
        r#"{ "version": 1, "dark_theme": true }"#,
        r#"{ "version": 1, "theme": "sepia" }"#,
    ] {
        let ws = Workspace::restore(&platform, json);
        assert_eq!(ws.theme(), ThemePreference::System, "{json}");
    }
}

#[test]
fn an_older_sessions_light_choice_is_kept() {
    // Before the theme menu, a sun/moon toggle stored `dark_theme`; dark was the default, so
    // only `false` was a real choice, and it means Light.
    let platform = demo_platform();
    let ws = Workspace::restore(&platform, r#"{ "version": 1, "dark_theme": false }"#);
    assert_eq!(ws.theme(), ThemePreference::Light);
    let ws = Workspace::restore(
        &platform,
        r#"{ "version": 1, "dark_theme": false, "theme": "dark" }"#,
    );
    assert_eq!(ws.theme(), ThemePreference::Dark, "the newer field wins");
}

#[test]
fn switching_the_preference_changes_the_visuals() {
    let os = fake_os(ThemePreference::Dark);
    let s = state(&os);
    assert!(current_visuals().is_dark());

    let before = s.workspace().borrow().version();
    s.set_theme_preference(ThemePreference::Light);
    assert!(!s.is_dark());
    assert!(!current_visuals().is_dark());
    assert!(s.workspace().borrow().version() > before, "rebuilds");

    s.set_theme_preference(ThemePreference::Dark);
    assert!(s.is_dark());
    assert!(current_visuals().is_dark());

    os.set(ThemePreference::Light);
    s.set_theme_preference(ThemePreference::System);
    assert!(!s.is_dark(), "choosing System reads the OS at once");
    assert!(!current_visuals().is_dark());
}

#[test]
fn system_follows_the_os_live_and_pinned_choices_do_not() {
    let _clock = clock::scoped_virtual(None);
    let os = fake_os(ThemePreference::Dark);
    let s = state(&os);
    assert!(s.is_dark());

    os.set(ThemePreference::Light);
    assert!(
        !s.poll_system_theme(),
        "not asked again within the interval"
    );
    assert!(s.is_dark());
    clock::advance(SYSTEM_THEME_POLL);
    let before = s.workspace().borrow().version();
    assert!(s.poll_system_theme(), "the OS turned light");
    assert!(!s.is_dark());
    assert!(!current_visuals().is_dark());
    assert!(s.workspace().borrow().version() > before, "rebuilds");

    clock::advance(SYSTEM_THEME_POLL);
    let before = s.workspace().borrow().version();
    assert!(!s.poll_system_theme(), "no change, nothing to do");
    assert_eq!(s.workspace().borrow().version(), before, "no rebuild");

    s.set_theme_preference(ThemePreference::Dark);
    os.set(ThemePreference::Light);
    clock::advance(SYSTEM_THEME_POLL);
    assert!(!s.poll_system_theme(), "a pinned theme ignores the OS");
    assert!(s.is_dark());
}

/// The app at 1280×800 over the sample folder with one file open.
struct Harness {
    state: AppState,
    app: App,
}

impl Harness {
    fn new(os: &FakeOs) -> Harness {
        let mut workspace = Workspace::new();
        workspace.set_sidebar_root(Some(PathBuf::from(DEMO_ROOT)));
        let state = state_with(workspace, Rc::new(demo_platform()), os);
        state.open_paths(&[demo_path("notewell-core/src/samples.rs")]);
        let app = build_app(state.clone());
        let mut h = Harness { state, app };
        h.settle();
        h
    }

    fn frame(&mut self) -> Vec<u8> {
        self.app.layout(DESKTOP);
        let mut fb = Framebuffer::new(DESKTOP.width as u32, DESKTOP.height as u32);
        {
            let mut ctx = GfxCtx::new(&mut fb);
            self.app.paint(&mut ctx);
        }
        fb.pixels_flipped()
    }

    fn settle(&mut self) {
        for _ in 0..3 {
            self.frame();
        }
    }

    fn click(&mut self, x: f64, y: f64) {
        let (button, mods) = (MouseButton::Left, Modifiers::default());
        self.app.on_mouse_move(x, y);
        self.app.on_mouse_down(x, y, button, mods);
        self.app.on_mouse_up(x, y, button, mods);
        self.settle();
    }

    fn theme_button(&self) -> &ThemeMenuButton {
        find_widget_by_type(self.app.root(), "ThemeMenuButton")
            .and_then(|w| w.as_any())
            .and_then(|a| a.downcast_ref::<ThemeMenuButton>())
            .expect("the theme button")
    }

    /// Shell coordinates (Y down) of `local` inside the theme button.
    fn button_point(&self, local: Point) -> (f64, f64) {
        let r = find_widget_screen_rect(self.app.root(), "theme-button").expect("theme button");
        (r.x + local.x, DESKTOP.height - (r.y + local.y))
    }

    fn open_menu(&mut self) {
        let r = find_widget_screen_rect(self.app.root(), "theme-button").expect("theme button");
        let local = Point::new(r.width / 2.0, r.height / 2.0);
        let (x, y) = self.button_point(local);
        self.click(x, y);
        assert!(self.theme_button().is_open(), "the click opens the menu");
    }

    fn choose(&mut self, label: &str) {
        let row = self.theme_button().row_rect(label).expect("row on show");
        let (x, y) = self.button_point(Point::new(
            row.x + row.width / 2.0,
            row.y + row.height / 2.0,
        ));
        self.click(x, y);
    }

    fn snapshot(&mut self, name: &str) {
        let Ok(dir) = std::env::var("NOTEWELL_SNAPSHOT_DIR") else {
            return;
        };
        let pixels = self.frame();
        let (w, h) = (DESKTOP.width as u32, DESKTOP.height as u32);
        let png = agg_gui::encode_png_rgba_at_density(&pixels, w, h, 1).expect("encodes");
        std::fs::create_dir_all(&dir).expect("snapshot folder");
        std::fs::write(Path::new(&dir).join(format!("{name}-{w}x{h}.png")), png)
            .expect("writes snapshot");
    }
}

#[test]
fn the_theme_menu_chooses_light_and_dark() {
    let os = fake_os(ThemePreference::Dark);
    let mut h = Harness::new(&os);
    h.open_menu();
    for label in ["System", "Light", "Dark"] {
        assert!(h.theme_button().row_rect(label).is_some(), "{label} row");
    }
    h.snapshot("theme-menu-dark");

    h.choose("Light");
    assert_eq!(h.state.theme_preference(), ThemePreference::Light);
    assert!(!h.state.is_dark());
    assert!(!current_visuals().is_dark());
    assert!(!h.theme_button().is_open(), "choosing closes the menu");

    h.open_menu();
    h.snapshot("theme-menu-light");
    h.choose("Dark");
    assert_eq!(h.state.theme_preference(), ThemePreference::Dark);
    assert!(h.state.is_dark());

    os.set(ThemePreference::Light);
    h.open_menu();
    h.choose("System");
    assert_eq!(h.state.theme_preference(), ThemePreference::System);
    assert!(!h.state.is_dark(), "System follows the (light) OS");
}

#[test]
fn a_click_outside_closes_the_menu_without_changing_the_theme() {
    let os = fake_os(ThemePreference::Dark);
    let mut h = Harness::new(&os);
    h.open_menu();
    h.click(900.0, 400.0);
    assert!(!h.theme_button().is_open());
    assert_eq!(h.state.theme_preference(), ThemePreference::System);
}

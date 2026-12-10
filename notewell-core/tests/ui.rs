//! Headless UI tests: the real widget tree (`build_app`) over the web demo's sample folder
//! (`samples::demo_platform`), laid out and painted into a software framebuffer at 1280×800
//! and a narrow 700×500, with clicks and keys sent through the same `App` entry points the
//! shells use.
//!
//! `NOTEWELL_SNAPSHOT_DIR=dir cargo test --test ui` also writes the screens as PNGs there,
//! for checking the look by eye.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use agg_gui::DocumentTabs;
use agg_gui::{
    find_widget_by_type, find_widget_screen_rect, App, Framebuffer, GfxCtx, Key, Modifiers,
    MouseButton, Point, Rect, Size, TextArea, ThemePreference, Widget,
};
use notewell_core::samples::{demo_path, demo_platform, DEMO_ROOT};
use notewell_core::ui::folder_tree::FolderTree;
use notewell_core::{
    build_app, install_theme_and_fonts, AppState, MarkdownView, MemoryPlatform, Platform, Workspace,
};

const DESKTOP: Size = Size::new(1280.0, 800.0);
const NARROW: Size = Size::new(700.0, 500.0);

struct Harness {
    state: AppState,
    app: App,
    size: Size,
}

impl Harness {
    /// The app over the sample folder, with the sidebar on it and nothing open.
    fn new(size: Size) -> Harness {
        Harness::over(size, demo_platform())
    }

    /// The app over `platform`, with the sidebar on [`DEMO_ROOT`] and nothing open.
    fn over(size: Size, platform: MemoryPlatform) -> Harness {
        let fonts = install_theme_and_fonts(1.0).expect("bundled fonts load");
        let platform: Rc<MemoryPlatform> = Rc::new(platform);
        let mut workspace = Workspace::new();
        workspace.set_sidebar_root(Some(PathBuf::from(DEMO_ROOT)));
        // The OS reads as Dark, so the pixels do not depend on the host's theme.
        let state = AppState::with_theme_detector(
            workspace,
            platform as Rc<dyn Platform>,
            fonts,
            Rc::new(|| ThemePreference::Dark),
        );
        let app = build_app(state.clone());
        let mut h = Harness { state, app, size };
        h.settle();
        h
    }

    /// Lay out and paint one frame; returns RGBA pixels, top row first.
    fn frame(&mut self) -> Vec<u8> {
        self.app.layout(self.size);
        let mut fb = Framebuffer::new(self.size.width as u32, self.size.height as u32);
        {
            let mut ctx = GfxCtx::new(&mut fb);
            self.app.paint(&mut ctx);
        }
        fb.pixels_flipped()
    }

    /// A few frames, so rebuilt subtrees and focus requests land.
    fn settle(&mut self) {
        for _ in 0..3 {
            self.frame();
        }
    }

    fn open(&mut self, relative: &[&str]) {
        let paths: Vec<PathBuf> = relative.iter().map(|r| demo_path(r)).collect();
        self.state.open_paths(&paths);
        self.settle();
    }

    /// Press and release at shell coordinates (Y down), stating the click count.
    fn click_n(&mut self, x: f64, y: f64, button: MouseButton, clicks: u32) {
        let mods = Modifiers::default();
        self.app.on_mouse_move(x, y);
        self.app.on_mouse_down_clicks(x, y, button, mods, clicks);
        self.app.on_mouse_up(x, y, button, mods);
        self.settle();
    }

    fn click(&mut self, x: f64, y: f64) {
        self.click_n(x, y, MouseButton::Left, 1);
    }

    /// The shell point (Y down) of `local` inside the widget named `name`.
    fn screen_point(&self, name: &str, local: Point) -> (f64, f64) {
        let r = find_widget_screen_rect(self.app.root(), name)
            .unwrap_or_else(|| panic!("no widget named {name}"));
        (r.x + local.x, self.size.height - (r.y + local.y))
    }

    /// The centre (shell coordinates) of the widget named `name`.
    fn center_of(&self, name: &str) -> (f64, f64) {
        let r = find_widget_screen_rect(self.app.root(), name)
            .unwrap_or_else(|| panic!("no widget named {name}"));
        (
            r.x + r.width / 2.0,
            self.size.height - (r.y + r.height / 2.0),
        )
    }

    fn tabs(&self) -> &DocumentTabs {
        find_widget_by_type(self.app.root(), "DocumentTabs")
            .and_then(|w| w.as_any())
            .and_then(|a| a.downcast_ref::<DocumentTabs>())
            .expect("the tab strip")
    }

    fn tree(&self) -> &FolderTree {
        find_widget_by_type(self.app.root(), "FolderTree")
            .and_then(|w| w.as_any())
            .and_then(|a| a.downcast_ref::<FolderTree>())
            .expect("the folder tree")
    }

    fn click_tab(&mut self, index: usize) {
        let r: Rect = self.tabs().tab_rect(index).expect("tab laid out");
        let (x, y) = self.screen_point("doc-tabs", Point::new(r.x + 20.0, r.height / 2.0));
        self.click(x, y);
    }

    fn click_tree_row(&mut self, relative: &str, clicks: u32) {
        let p = self
            .tree()
            .row_center(&demo_path(relative))
            .unwrap_or_else(|| panic!("{relative} is not in the tree"));
        let (x, y) = self.screen_point("folder-tree", p);
        self.click_n(x, y, MouseButton::Left, clicks);
    }

    fn command_key(&mut self, ch: char, shift: bool) {
        let mac = agg_gui::current_platform() == agg_gui::Platform::MacOS;
        let mods = Modifiers {
            ctrl: !mac,
            meta: mac,
            shift,
            alt: false,
        };
        self.app.on_key_down(Key::Char(ch), mods);
        self.app.on_key_up(Key::Char(ch), mods);
        self.settle();
    }

    fn doc_count(&self) -> usize {
        self.state.workspace().borrow().len()
    }

    fn active_name(&self) -> String {
        self.state
            .workspace()
            .borrow()
            .active_document()
            .map(|d| d.name().to_owned())
            .unwrap_or_default()
    }

    /// Distinct colours in a frame (a blank or broken screen has very few).
    fn colour_count(&mut self) -> usize {
        let pixels = self.frame();
        let mut seen = std::collections::HashSet::new();
        for px in pixels.as_chunks::<4>().0.iter().step_by(7) {
            seen.insert([px[0] >> 3, px[1] >> 3, px[2] >> 3]);
        }
        seen.len()
    }

    fn snapshot(&mut self, name: &str) {
        let Ok(dir) = std::env::var("NOTEWELL_SNAPSHOT_DIR") else {
            return;
        };
        let pixels = self.frame();
        let (w, h) = (self.size.width as u32, self.size.height as u32);
        let png = agg_gui::encode_png_rgba_at_density(&pixels, w, h, 1).expect("encodes");
        std::fs::create_dir_all(&dir).expect("snapshot folder");
        std::fs::write(Path::new(&dir).join(format!("{name}-{w}x{h}.png")), png)
            .expect("writes snapshot");
    }
}

#[test]
fn the_app_paints_empty_and_with_documents_at_both_sizes() {
    for size in [DESKTOP, NARROW] {
        let mut h = Harness::new(size);
        assert!(
            h.colour_count() > 10,
            "the empty app looks blank at {size:?}"
        );
        h.snapshot("empty");
        h.open(&["notewell-core/src/workspace.rs"]);
        assert!(
            h.colour_count() > 30,
            "the code editor looks blank at {size:?}"
        );
        h.snapshot("code");
        h.open(&["README.md"]);
        assert!(
            h.colour_count() > 20,
            "the rendered view looks blank at {size:?}"
        );
        h.snapshot("markdown-rendered");
    }
}

#[test]
fn opening_files_shows_their_tab_titles() {
    let mut h = Harness::new(DESKTOP);
    h.open(&[
        "notewell-core/src/lib.rs",
        "Cargo.toml",
        "notewell-core/Cargo.toml",
        "CLAUDE.md",
    ]);
    let titles = h.tabs().titles();
    assert_eq!(titles.len(), 4);
    assert_eq!(titles[0], "lib.rs");
    assert!(titles[1].starts_with("Cargo.toml — "), "{titles:?}");
    assert!(titles[2].starts_with("Cargo.toml — "), "{titles:?}");
    assert_ne!(titles[1], titles[2], "same-named files are told apart");
    assert_eq!(titles[3], "CLAUDE.md");
    h.snapshot("tabs");
}

#[test]
fn clicking_a_tab_switches_the_editor() {
    let mut h = Harness::new(DESKTOP);
    h.open(&["notewell-core/src/lib.rs", "notewell-core/src/fonts.rs"]);
    assert_eq!(h.active_name(), "fonts.rs");
    h.click_tab(0);
    assert_eq!(h.active_name(), "lib.rs");
    let shown = find_widget_by_type(h.app.root(), "TextArea")
        .and_then(|w| w.as_any())
        .and_then(|a| a.downcast_ref::<TextArea>())
        .expect("a code editor")
        .edit_state();
    let ws = h.state.workspace().borrow();
    let doc = ws.active_document().expect("active");
    assert!(
        Rc::ptr_eq(&shown, &doc.edit_state()),
        "the editor shows lib.rs"
    );
}

#[test]
fn ctrl_w_on_a_dirty_tab_asks_and_cancel_keeps_it() {
    let mut h = Harness::new(DESKTOP);
    h.open(&["notewell-core/src/lib.rs"]);
    h.state
        .workspace()
        .borrow_mut()
        .active_document_mut()
        .expect("open")
        .set_text("changed\n".to_owned());
    h.settle();
    h.command_key('w', false);
    assert!(h.state.confirm_visible().get(), "the confirm sheet shows");
    assert_eq!(h.doc_count(), 1);
    h.snapshot("confirm");
    let (x, y) = h.center_of("confirm-cancel");
    h.click(x, y);
    assert!(!h.state.confirm_visible().get(), "Cancel hides the sheet");
    assert_eq!(h.doc_count(), 1, "Cancel keeps the tab");
    assert!(h.state.workspace().borrow().documents()[0].is_dirty());

    h.command_key('w', false);
    let (x, y) = h.center_of("confirm-dont-save");
    h.click(x, y);
    assert_eq!(h.doc_count(), 0, "Don't Save closes it");
    assert!(h.colour_count() > 5, "the empty hint paints");
}

#[test]
fn closing_the_last_clean_tab_leaves_the_empty_hint() {
    let mut h = Harness::new(NARROW);
    h.open(&["Cargo.toml"]);
    h.command_key('w', false);
    assert_eq!(h.doc_count(), 0);
    assert!(!h.state.confirm_visible().get());
    assert!(find_widget_by_type(h.app.root(), "EmptyHint").is_some());
}

#[test]
fn sidebar_clicks_open_previews_and_a_double_click_pins() {
    let mut h = Harness::new(DESKTOP);
    let rows = h.tree().row_paths();
    assert!(rows.contains(&demo_path("README.md")), "{rows:?}");
    h.click_tree_row("Cargo.toml", 1);
    assert_eq!(h.doc_count(), 1);
    assert_eq!(h.active_name(), "Cargo.toml");
    assert!(h.state.workspace().borrow().documents()[0].preview);
    h.snapshot("preview");

    h.click_tree_row("CLAUDE.md", 1);
    assert_eq!(h.doc_count(), 1, "a second preview replaces the first");
    assert_eq!(h.active_name(), "CLAUDE.md");

    h.click_tree_row("CLAUDE.md", 2);
    assert_eq!(h.doc_count(), 1);
    assert!(
        !h.state.workspace().borrow().documents()[0].preview,
        "double click pins"
    );

    h.click_tree_row("README.md", 1);
    assert_eq!(h.doc_count(), 2, "a preview opens beside a pinned tab");

    // A folder row expands on click.
    h.click_tree_row("notewell-core", 1);
    assert!(h
        .tree()
        .row_paths()
        .contains(&demo_path("notewell-core/Cargo.toml")));
}

#[test]
fn a_markdown_file_opened_and_closed_in_the_rendered_view_stays_clean() {
    let mut h = Harness::new(DESKTOP);
    h.open(&["README.md"]);
    let view = h.state.workspace().borrow().documents()[0].markdown_view;
    assert_eq!(view, MarkdownView::Rendered);
    assert!(find_widget_by_type(h.app.root(), "RichMarkdownEditor").is_some());
    // Click into the text (no edit), then look.
    let (x, y) = (900.0, 300.0);
    h.click(x, y);
    h.settle();
    assert!(
        !h.state.workspace().borrow().documents()[0].is_dirty(),
        "viewing must not rewrite the file"
    );
    h.state.close_active();
    h.settle();
    assert_eq!(h.doc_count(), 0, "a clean tab closes without asking");
    assert!(!h.state.confirm_visible().get());
}

#[test]
fn typing_in_the_rendered_view_edits_the_document() {
    let mut h = Harness::new(DESKTOP);
    h.open(&["README.md"]);
    h.click(900.0, 300.0);
    h.app.on_key_down(Key::Char('Z'), Modifiers::default());
    h.app.on_key_up(Key::Char('Z'), Modifiers::default());
    h.settle();
    let ws = h.state.workspace().borrow();
    let doc = &ws.documents()[0];
    assert!(
        doc.is_dirty(),
        "an edit in the rendered view is written back"
    );
    assert!(doc.text().contains('Z'));
}

#[test]
fn split_and_source_views_paint() {
    for size in [DESKTOP, NARROW] {
        let mut h = Harness::new(size);
        h.open(&["CLAUDE.md"]);
        h.state.set_markdown_view(MarkdownView::Split);
        h.settle();
        assert!(find_widget_by_type(h.app.root(), "MarkdownView").is_some());
        assert!(find_widget_by_type(h.app.root(), "TextArea").is_some());
        assert!(h.colour_count() > 30, "split view looks blank at {size:?}");
        h.snapshot("markdown-split");
        h.state.set_markdown_view(MarkdownView::Source);
        h.settle();
        assert!(find_widget_by_type(h.app.root(), "MarkdownView").is_none());
        assert!(find_widget_by_type(h.app.root(), "TextArea").is_some());
        assert!(h.colour_count() > 20, "source view looks blank at {size:?}");
        h.snapshot("markdown-source");
    }
}

#[test]
fn choosing_the_light_theme_repaints() {
    let mut h = Harness::new(DESKTOP);
    h.open(&["notewell-core/src/samples.rs"]);
    let dark = h.frame();
    h.state.set_theme_preference(ThemePreference::Light);
    h.settle();
    let light = h.frame();
    assert!(!h.state.workspace().borrow().is_dark());
    let luma = |px: &[u8], x: usize, y: usize| {
        let i = (y * DESKTOP.width as usize + x) * 4;
        u32::from(px[i]) + u32::from(px[i + 1]) + u32::from(px[i + 2])
    };
    // A point inside the editor body.
    let (x, y) = (900, 400);
    assert!(
        luma(&light, x, y) > luma(&dark, x, y) + 200,
        "the editor turns light"
    );
    h.snapshot("light");
}

#[test]
fn the_status_bar_switches_line_endings() {
    let mut h = Harness::new(DESKTOP);
    h.open(&["Cargo.toml"]);
    let before = h.state.workspace().borrow().documents()[0].line_ending();
    let status = find_widget_by_type(h.app.root(), "StatusBar")
        .and_then(|w| w.as_any())
        .and_then(|a| a.downcast_ref::<notewell_core::ui::status_bar::StatusBar>())
        .expect("status bar");
    let r = status.line_ending_rect().expect("line ending shown");
    let height = status.bounds().height;
    // The bar sits at the bottom of the window.
    let (x, y) = (r.x + r.width / 2.0, DESKTOP.height - height / 2.0);
    h.click(x, y);
    let ws = h.state.workspace().borrow();
    let doc = &ws.documents()[0];
    assert_ne!(doc.line_ending(), before);
    assert!(doc.is_dirty(), "a new line ending needs saving");
}

#[test]
fn the_sidebar_hides_git_folders() {
    let platform = demo_platform();
    platform.insert_file(
        demo_path(".git/HEAD"),
        "ref: refs/heads/main
",
    );
    platform.insert_file(
        demo_path(".github/workflows/ci.yml"),
        "on: push
",
    );
    platform.insert_file(
        demo_path(".gitignore"),
        "target
",
    );
    platform.insert_file(
        demo_path("notewell-core/.git"),
        "gitdir: ../.git/modules/x
",
    );
    let mut h = Harness::over(DESKTOP, platform);
    let rows = h.tree().row_paths();
    assert!(!rows.contains(&demo_path(".git")), "{rows:?}");
    assert!(
        rows.contains(&demo_path(".github")),
        "only the exact name is hidden"
    );
    assert!(rows.contains(&demo_path(".gitignore")));
    h.click_tree_row("notewell-core", 1);
    let rows = h.tree().row_paths();
    assert!(rows.contains(&demo_path("notewell-core/Cargo.toml")));
    assert!(!rows.contains(&demo_path("notewell-core/.git")), "{rows:?}");
}

#[test]
fn dragging_a_tab_past_its_neighbour_moves_it() {
    let mut h = Harness::new(DESKTOP);
    h.open(&["notewell-core/src/lib.rs", "CLAUDE.md", "README.md"]);
    let first = h.tabs().tab_rect(0).expect("tab laid out");
    let second = h.tabs().tab_rect(1).expect("tab laid out");
    let (x, y) = h.screen_point("doc-tabs", Point::new(first.x + 20.0, first.height / 2.0));
    let mods = Modifiers::default();
    h.app.on_mouse_move(x, y);
    h.app.on_mouse_down(x, y, MouseButton::Left, mods);
    // Past the drag threshold, then on until lib.rs's left edge is nearest the slot after
    // CLAUDE.md.
    h.app.on_mouse_move(x + 10.0, y);
    let to = x + second.width + 5.0;
    h.app.on_mouse_move(to, y);
    h.frame();
    assert!(h.tabs().is_dragging(), "the tab lifted");
    assert_eq!(
        h.tabs().titles(),
        ["lib.rs", "CLAUDE.md", "README.md"],
        "nothing moves before the drop"
    );
    h.app.on_mouse_up(to, y, MouseButton::Left, mods);
    h.settle();
    assert_eq!(h.tabs().titles(), ["CLAUDE.md", "lib.rs", "README.md"]);
    let active = h.state.workspace().borrow().active_index();
    assert_eq!(active, Some(1), "the dragged tab stays active");
}

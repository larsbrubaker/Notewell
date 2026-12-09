//! The widget tree, top to bottom:
//!
//! 1. [`toolbar`] — file actions, view toggles, the Markdown view switch;
//! 2. [`doc_tabs`] — the document tab strip (and [`doc_tabs_menu`], its right-click menu);
//! 3. the body — the folder sidebar ([`folder_tree`]) and the editor area ([`editor`], with
//!    [`gutter`] and [`rendered`]) side by side in a `Splitter`, or the editor alone while the
//!    sidebar is hidden or there is no folder;
//! 4. [`status_bar`] — caret position, language, encoding, line ending, the last message.
//!
//! Above it all sits the "Save changes?" sheet ([`confirm`]). [`state`] holds `AppState`, the
//! actions every part triggers; [`kit`] the shared drawing helpers.
//!
//! The tree is built once. The parts whose contents change are `Rebuilder`s keyed on what
//! they show (the toolbar, the body, the editor area, the sheet); the tab strip, the tree and
//! the status bar read the workspace live while painting. Typing does not bump
//! `Workspace::version`, so a zero-height [`FrameSync`] widget runs `AppState::sync_frame`
//! on every layout (pinning an edited preview tab, updating the window title).
//!
//! Shortcuts go through `App::set_global_key_handler` (keys the focused widget left alone),
//! with the platform's command key (Cmd on macOS, Ctrl elsewhere): N new, O open files,
//! Shift+O open folder, S save, Shift+S save as, Alt+S save all, W close, B sidebar,
//! PageDown / PageUp next / previous tab (and Tab / Shift+Tab, once agg-gui stops reserving
//! Ctrl+Tab for focus traversal).

pub mod confirm;
pub mod doc_tabs;
pub mod doc_tabs_menu;
pub mod editor;
pub mod folder_tree;
pub mod gutter;
pub mod kit;
pub mod rendered;
pub mod state;
pub mod status_bar;
pub mod toolbar;

use agg_gui::platform::command_modifier_pressed;
use agg_gui::{
    App, DrawCtx, Event, EventResult, FlexColumn, HAnchor, Key, Modifiers, Rebuilder, Rect, Size,
    Splitter, Stack, VAnchor, Widget, WidgetBase,
};

pub use state::AppState;

/// The whole app over `state`. Call `fonts::install_theme_and_fonts` first.
pub fn build_app(state: AppState) -> App {
    let mut app = App::new(build_root(&state));
    app.set_global_key_handler(move |key, mods| handle_shortcut(&state, &key, mods));
    app
}

/// The root widget (see the module header).
pub fn build_root(state: &AppState) -> Box<dyn Widget> {
    let column = FlexColumn::new()
        .with_gap(0.0)
        .with_panel_bg()
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::STRETCH)
        .add(Box::new(FrameSync::new(state.clone())))
        .add(toolbar::build_toolbar(state))
        .add(Box::new(
            doc_tabs::DocTabs::new(state.clone()).with_name("doc-tabs"),
        ))
        .add_flex(build_body(state), 1.0)
        .add(Box::new(status_bar::StatusBar::new(state.clone())));
    Box::new(
        Stack::new()
            .add(Box::new(column))
            .add(confirm::build_confirm_sheet(state)),
    )
}

/// The sidebar and the editor, or the editor alone.
fn build_body(state: &AppState) -> Box<dyn Widget> {
    let (key_state, build_state) = (state.clone(), state.clone());
    Box::new(
        Rebuilder::new(
            move || u64::from(shows_sidebar(&key_state)),
            move || {
                let editor = editor::build_editor_area(&build_state);
                if !shows_sidebar(&build_state) {
                    return editor;
                }
                Box::new(
                    Splitter::new(folder_tree::build_sidebar(&build_state), editor)
                        .with_ratio_handle(build_state.sidebar_ratio())
                        .with_h_anchor(HAnchor::STRETCH)
                        .with_v_anchor(VAnchor::STRETCH),
                )
            },
        )
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::STRETCH),
    )
}

fn shows_sidebar(state: &AppState) -> bool {
    let ws = state.workspace().borrow();
    ws.sidebar_visible() && ws.sidebar_root().is_some()
}

/// Run a shortcut; returns whether `key` was one.
pub fn handle_shortcut(state: &AppState, key: &Key, mods: Modifiers) -> bool {
    if !command_modifier_pressed(mods) {
        return false;
    }
    match key {
        Key::Char(c) => match c.to_ascii_lowercase() {
            'n' => state.new_tab(),
            'o' if mods.shift => state.open_folder_dialog(),
            'o' => state.open_files_dialog(),
            's' if mods.alt => state.save_all(),
            's' if mods.shift => state.save_active_as(),
            's' => state.save_active(),
            'w' => state.close_active(),
            'b' => state.toggle_sidebar(),
            _ => return false,
        },
        Key::Tab | Key::PageDown | Key::PageUp => {
            let back = matches!(key, Key::PageUp) || (matches!(key, Key::Tab) && mods.shift);
            if back {
                state.prev_tab();
            } else {
                state.next_tab();
            }
        }
        _ => return false,
    }
    true
}

/// A zero-height widget that runs `AppState::sync_frame` on every layout (see the module
/// header).
pub struct FrameSync {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    base: WidgetBase,
    state: AppState,
}

impl FrameSync {
    pub fn new(state: AppState) -> FrameSync {
        let mut base = WidgetBase::new();
        base.h_anchor = HAnchor::STRETCH;
        FrameSync {
            bounds: Rect::default(),
            children: Vec::new(),
            base,
            state,
        }
    }
}

impl Widget for FrameSync {
    crate::widget_common!("FrameSync");

    fn layout(&mut self, available: Size) -> Size {
        self.state.sync_frame();
        Size::new(available.width, 0.0)
    }

    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}

    fn hit_test(&self, _local_pos: agg_gui::Point) -> bool {
        false
    }

    fn on_event(&mut self, _event: &Event) -> EventResult {
        EventResult::Ignored
    }
}

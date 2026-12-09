//! The toolbar row: Font Awesome icon buttons with tooltips, in three groups.
//!
//! - New, Open files, Open folder, Save, Save all;
//! - Toggle the sidebar, word wrap (both light up while on), switch the theme (a sun on dark,
//!   a moon on light);
//! - for a Markdown tab only, a segmented Rendered / Source / Split switch on the right.
//!
//! The row is a `Rebuilder` keyed on what changes its contents (the theme, and whether the
//! active tab is Markdown and in which view); the toggles' lit state is read live.

use std::cell::Cell;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;
use std::sync::Arc;

use agg_gui::{
    Button, FlexRow, HAnchor, Insets, Rebuilder, SegmentedControl, Separator, Size, VAnchor, Widget,
};

use super::kit::chrome_bg;
use super::state::AppState;
use crate::document::MarkdownView;
use crate::fonts::fa;

/// Height of the toolbar row.
pub const TOOLBAR_HEIGHT: f64 = 36.0;

/// The toolbar (see the module header).
pub fn build_toolbar(state: &AppState) -> Box<dyn Widget> {
    let (key_state, build_state) = (state.clone(), state.clone());
    Box::new(
        Rebuilder::new(
            move || toolbar_key(&key_state),
            move || build_row(&build_state),
        )
        .with_h_anchor(HAnchor::STRETCH),
    )
}

fn toolbar_key(state: &AppState) -> u64 {
    let ws = state.workspace().borrow();
    let mut h = DefaultHasher::new();
    ws.dark_theme().hash(&mut h);
    ws.active_document()
        .filter(|d| d.language().is_markdown())
        .map(|d| d.markdown_view)
        .hash(&mut h);
    h.finish()
}

/// The Markdown views in the order the segmented control shows them.
const VIEWS: [MarkdownView; 3] = [
    MarkdownView::Rendered,
    MarkdownView::Source,
    MarkdownView::Split,
];

fn build_row(state: &AppState) -> Box<dyn Widget> {
    let (dark, markdown_view) = {
        let ws = state.workspace().borrow();
        let view = ws
            .active_document()
            .filter(|d| d.language().is_markdown())
            .map(|d| d.markdown_view);
        (ws.dark_theme(), view)
    };
    let cmd = agg_gui::platform::primary_modifier_label();
    let mut row = FlexRow::new()
        .with_gap(2.0)
        .with_background(chrome_bg(&agg_gui::current_visuals()))
        .with_inner_padding(Insets::from_sides(6.0, 6.0, 3.0, 3.0))
        .with_h_anchor(HAnchor::STRETCH)
        .with_min_size(Size::new(0.0, TOOLBAR_HEIGHT))
        .with_max_size(Size::new(f64::MAX, TOOLBAR_HEIGHT));
    let mut add = |widget: Box<dyn Widget>| row.push(widget, 0.0);
    add(button(state, fa::FILE_O, format!("New ({cmd}+N)"), |s| {
        s.new_tab()
    }));
    add(button(
        state,
        fa::FOLDER_OPEN,
        format!("Open files ({cmd}+O)"),
        |s| s.open_files_dialog(),
    ));
    add(button(
        state,
        fa::SITEMAP,
        format!("Open folder ({cmd}+Shift+O)"),
        |s| s.open_folder_dialog(),
    ));
    add(button(
        state,
        fa::FLOPPY_O,
        format!("Save ({cmd}+S)"),
        |s| s.save_active(),
    ));
    add(button(
        state,
        fa::FILES_O,
        format!("Save all ({cmd}+Alt+S)"),
        |s| s.save_all(),
    ));
    add(separator());
    let sidebar = toggle(state, fa::COLUMNS, format!("Sidebar ({cmd}+B)"), |s| {
        s.toggle_sidebar()
    })
    .with_active_fn({
        let s = state.clone();
        move || s.workspace().borrow().sidebar_visible()
    });
    add(Box::new(sidebar));
    let wrap = toggle(state, fa::LEVEL_DOWN, "Word wrap".to_owned(), |s| {
        s.toggle_word_wrap()
    })
    .with_active_fn({
        let s = state.clone();
        move || s.workspace().borrow().word_wrap()
    });
    add(Box::new(wrap));
    let (theme_icon, theme_tip) = if dark {
        (fa::SUN_O, "Light theme")
    } else {
        (fa::MOON_O, "Dark theme")
    };
    add(button(state, theme_icon, theme_tip.to_owned(), |s| {
        s.toggle_theme()
    }));
    // An empty row as the flexible filler: it has no height of its own (a `Spacer` would
    // take the whole height the column offers).
    row.push(Box::new(FlexRow::new()), 1.0);
    if let Some(view) = markdown_view {
        let selected = Rc::new(Cell::new(
            VIEWS.iter().position(|v| *v == view).unwrap_or(0),
        ));
        let s = state.clone();
        let control = SegmentedControl::new(
            vec!["Rendered", "Source", "Split"],
            selected,
            Arc::clone(&state.fonts().ui),
        )
        .with_compact()
        .with_v_anchor(VAnchor::CENTER)
        .on_change(move |i| {
            if let Some(view) = VIEWS.get(i) {
                s.set_markdown_view(*view);
            }
        });
        row.push(Box::new(control), 0.0);
    }
    Box::new(row)
}

/// A flat icon button that runs `action`.
fn toggle(
    state: &AppState,
    icon: char,
    tooltip: String,
    action: impl Fn(&AppState) + 'static,
) -> Button {
    let s = state.clone();
    Button::new(icon.to_string(), Arc::clone(&state.fonts().ui))
        .with_font_size(15.0)
        .with_ghost()
        .with_focus_on_click(false)
        .with_min_size(Size::new(30.0, 28.0))
        .with_tooltip(tooltip)
        .on_click(move || action(&s))
}

/// A flat icon button that never lights up.
fn button(
    state: &AppState,
    icon: char,
    tooltip: String,
    action: impl Fn(&AppState) + 'static,
) -> Box<dyn Widget> {
    Box::new(toggle(state, icon, tooltip, action).with_active_fn(|| false))
}

fn separator() -> Box<dyn Widget> {
    Box::new(
        Separator::vertical()
            .with_margin(Insets::from_sides(6.0, 6.0, 4.0, 4.0))
            .with_max_size(Size::new(f64::MAX, TOOLBAR_HEIGHT - 14.0)),
    )
}

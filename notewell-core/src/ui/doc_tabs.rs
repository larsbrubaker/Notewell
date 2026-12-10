//! The document tab strip: agg-gui's stock `DocumentTabs` widget wired to `AppState`.
//!
//! The widget draws and handles everything (titles elided to fit with the full path as the
//! tooltip, the dot for unsaved changes that turns into × on hover, faux italic for the preview
//! tab, a struck-through title when the file was deleted on disk, the + button, wheel scrolling,
//! the active tab scrolled into view, drag-reordering and Ctrl+Shift+PageUp / PageDown; see its
//! module header in agg-gui). This adapter only describes the workspace's documents as tabs, read
//! live on every layout and paint, and turns what the user did back into `AppState` actions:
//! activate, close, pin (double click), move (drag or keys), new, and the right-click menu,
//! whose entries and actions stay Notewell's (`doc_tabs_menu.rs`). Each tab's id is its
//! document's [`DocId`], and every event acts on the document with that id wherever it is
//! now, never on whatever happens to sit at the event's index.

use std::sync::Arc;

use agg_gui::{DocumentTab, DocumentTabs, DocumentTabsEvent, Widget};

use super::doc_tabs_menu;
use super::state::{doc_id, index_of, AppState, DocId};

/// Height of the strip; the sidebar's header matches it.
pub const TAB_STRIP_HEIGHT: f64 = 32.0;
const FONT_SIZE: f64 = 13.0;

/// The tab strip for `state`'s workspace, named "doc-tabs".
pub fn build_doc_tabs(state: &AppState) -> DocumentTabs {
    let (read, act, menu) = (state.clone(), state.clone(), state.clone());
    DocumentTabs::new(
        Arc::clone(&state.fonts().ui),
        move || tabs_of(&read),
        move |event| on_event(&act, event),
    )
    .with_height(TAB_STRIP_HEIGHT)
    .with_font_size(FONT_SIZE)
    .with_context_menu(move |index, _| doc_tabs_menu::entries(&menu, index))
    .with_name("doc-tabs")
}

/// The open documents as tabs, left to right.
pub fn tabs_of(state: &AppState) -> Vec<DocumentTab> {
    let ws = state.workspace().borrow();
    let active = ws.active_index();
    let titles = ws.tab_titles();
    ws.documents()
        .iter()
        .zip(titles)
        .enumerate()
        .map(|(i, (doc, title))| {
            let missing = doc.disk_state().is_missing();
            let tooltip = match doc.path() {
                Some(p) if missing => format!("{} (deleted on disk)", p.display()),
                Some(p) => p.display().to_string(),
                None => title.clone(),
            };
            DocumentTab::new(doc_id(doc), title)
                .with_tooltip(tooltip)
                .active(Some(i) == active)
                .dirty(doc.is_dirty())
                .preview(doc.preview)
                .missing(missing)
        })
        .collect()
}

fn on_event(state: &AppState, event: DocumentTabsEvent) {
    if let DocumentTabsEvent::New = event {
        state.new_tab();
        return;
    }
    // Every other event names its document; act where that document is now.
    let Some(index) = event.tab().and_then(|(_, id)| index_now(state, id)) else {
        return;
    };
    match event {
        DocumentTabsEvent::Activate { .. } => state.activate(index),
        DocumentTabsEvent::Close { .. } => state.close_tab(index),
        DocumentTabsEvent::Pin { .. } => state.pin(index),
        DocumentTabsEvent::Reorder { to, .. } => state.move_tab(index, to),
        DocumentTabsEvent::MenuAction { action, .. } => doc_tabs_menu::run(state, index, &action),
        DocumentTabsEvent::New => {}
    }
}

/// The current index of the document `id`, if it is still open.
fn index_now(state: &AppState, id: DocId) -> Option<usize> {
    index_of(&state.workspace().borrow(), id)
}

//! The tab strip's right-click menu: Close, Close Others, Close to the Right, Keep Open,
//! Copy Path, Reveal in Sidebar.
//!
//! agg-gui's `DocumentTabs` hosts the menu (it opens a `PopupMenu` at the click, keeps it modal
//! while open and paints it); Notewell supplies the entries for the tab clicked ([`entries`])
//! and runs the action chosen ([`run`]). The strip looks the tab up again by its id when an
//! action is chosen, so `run` gets the tab's index at that moment even if the tabs changed
//! while the menu was open.

use agg_gui::widgets::menu::{MenuEntry, MenuItem};

use super::state::AppState;

/// The menu's entries for tab `index`.
pub fn entries(state: &AppState, index: usize) -> Vec<MenuEntry> {
    let (count, preview, has_path) = {
        let ws = state.workspace().borrow();
        let d = ws.document(index);
        (
            ws.len(),
            d.is_some_and(|d| d.preview),
            d.is_some_and(|d| d.path().is_some()),
        )
    };
    let item = |label: &str, id: &str, enabled: bool| -> MenuEntry {
        let item = MenuItem::action(label, id);
        if enabled { item } else { item.disabled() }.into()
    };
    vec![
        item("Close", "close", true),
        item("Close Others", "close-others", count > 1),
        item("Close to the Right", "close-right", index + 1 < count),
        item("Keep Open", "keep-open", preview),
        MenuEntry::Separator,
        item("Copy Path", "copy-path", has_path),
        item("Reveal in Sidebar", "reveal", has_path),
    ]
}

/// Run the menu's `action` on tab `index`.
pub fn run(state: &AppState, index: usize, action: &str) {
    match action {
        "close" => state.close_tab(index),
        "close-others" => state.close_others(index),
        "close-right" => state.close_to_right(index),
        "keep-open" => state.pin(index),
        "copy-path" => state.copy_path(index),
        "reveal" => state.reveal_in_sidebar(index),
        _ => {}
    }
}

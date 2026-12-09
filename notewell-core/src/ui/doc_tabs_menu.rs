//! The tab strip's right-click menu: Close, Close Others, Close to the Right, Keep Open,
//! Copy Path, Reveal in Sidebar.
//!
//! It is agg-gui's `PopupMenu` hosted by `DocTabs` the way `menu/widget/popup_local.rs`
//! describes: opened at a strip-local point, events forwarded in strip coordinates, painted
//! from the strip's global overlay, and modal while open (the strip answers
//! `has_active_modal`), so a press outside closes it without reaching the widget beneath.
//! The menu remembers the tab by [`DocId`], so an action lands on the right document even if
//! the tabs changed while it was open.

use std::sync::Arc;

use agg_gui::text::Font;
use agg_gui::widgets::menu::{MenuEntry, MenuItem, MenuResponse, PopupMenu};
use agg_gui::{current_viewport, DrawCtx, Event, EventResult, Point};

use super::state::{doc_id, AppState, DocId};

const FONT_SIZE: f64 = 13.0;

/// An open tab menu.
pub struct TabMenu {
    menu: PopupMenu,
    doc: DocId,
}

impl TabMenu {
    /// Open the menu for tab `index` (identity `doc`) at strip-local `pos`.
    pub fn open(state: &AppState, index: usize, doc: DocId, pos: Point) -> TabMenu {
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
        let items = vec![
            item("Close", "close", true),
            item("Close Others", "close-others", count > 1),
            item("Close to the Right", "close-right", index + 1 < count),
            item("Keep Open", "keep-open", preview),
            MenuEntry::Separator,
            item("Copy Path", "copy-path", has_path),
            item("Reveal in Sidebar", "reveal", has_path),
        ];
        let mut menu = PopupMenu::new(items);
        menu.open_at_local(pos);
        TabMenu { menu, doc }
    }

    pub fn is_open(&self) -> bool {
        self.menu.is_open()
    }

    /// Record the strip's position for the menu (call from the strip's `paint`).
    pub fn sync_root_origin(&mut self, ctx: &dyn DrawCtx) {
        self.menu.sync_root_origin(ctx);
    }

    /// Paint the menu (from the strip's `paint_global_overlay`).
    pub fn paint(&mut self, ctx: &mut dyn DrawCtx, font: Arc<Font>) {
        if self.menu.is_open() {
            self.menu
                .paint_local(ctx, font, FONT_SIZE, current_viewport());
        }
    }

    /// Route a strip-local event to the menu and run a chosen action. Returns the event's
    /// result and whether the menu is finished (closed or acted on).
    pub fn handle(&mut self, event: &Event, state: &AppState) -> (EventResult, bool) {
        if matches!(event, Event::MouseUp { .. }) && self.menu.take_suppress_mouse_up() {
            return (EventResult::Consumed, !self.menu.is_open());
        }
        let (result, response) = self.menu.handle_local_event(event, current_viewport());
        match response {
            MenuResponse::Action(action) => {
                self.run(&action, state);
                (EventResult::Consumed, true)
            }
            MenuResponse::Closed => (EventResult::Consumed, true),
            MenuResponse::None => (result, !self.menu.is_open()),
        }
    }

    fn run(&self, action: &str, state: &AppState) {
        let index = state
            .workspace()
            .borrow()
            .documents()
            .iter()
            .position(|d| doc_id(d) == self.doc);
        let Some(index) = index else {
            return;
        };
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
}

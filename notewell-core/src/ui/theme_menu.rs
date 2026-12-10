//! The toolbar's theme button and its menu: System / Light / Dark, a check on the current
//! choice.
//!
//! [`ThemeMenuButton`] wraps the toolbar's ordinary icon `Button` (a moon while the resolved
//! theme is dark, a sun while light; tooltip "Theme") and hosts agg-gui's `PopupMenu` the way
//! `menu/widget/popup_local.rs` describes, like agg-gui's `DocumentTabs` hosts the tab menu:
//! the button's click asks for the menu, the next layout opens it hanging from the button's
//! lower-left corner, events reach it while it is open (the host answers `has_active_modal`
//! and `hit_test_global_overlay`), and it paints from the global overlay. Choosing a row calls
//! `AppState::set_theme_preference` (`theme_state.rs`).

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use agg_gui::widgets::menu::{menu_row_name, MenuEntry, MenuItem, MenuResponse, PopupMenu};
use agg_gui::{
    current_viewport, Button, DrawCtx, Event, EventResult, NamedTarget, Point, Rect, Size,
    ThemePreference, Widget, WidgetBase,
};

use super::state::AppState;
use crate::fonts::fa;

const FONT_SIZE: f64 = 13.0;

/// The menu's rows: label, action id, icon, the preference it chooses.
const CHOICES: [(&str, &str, char, ThemePreference); 3] = [
    (
        "System",
        "theme.system",
        fa::DESKTOP,
        ThemePreference::System,
    ),
    ("Light", "theme.light", fa::SUN_O, ThemePreference::Light),
    ("Dark", "theme.dark", fa::MOON_O, ThemePreference::Dark),
];

/// The theme button and its menu (see the module header).
pub struct ThemeMenuButton {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    base: WidgetBase,
    state: AppState,
    menu: PopupMenu,
    /// Set by the button's click; the next layout opens the menu.
    open_request: Rc<Cell<bool>>,
}

impl ThemeMenuButton {
    /// Wrap `button` (an icon button with no click action of its own).
    pub fn new(state: &AppState, button: Button) -> ThemeMenuButton {
        let open_request = Rc::new(Cell::new(false));
        let request = Rc::clone(&open_request);
        let button = button.on_click(move || {
            request.set(true);
            agg_gui::animation::request_draw();
        });
        ThemeMenuButton {
            bounds: Rect::default(),
            children: vec![Box::new(button)],
            base: WidgetBase::new(),
            state: state.clone(),
            menu: PopupMenu::new(Vec::new()),
            open_request,
        }
    }

    pub fn with_name(mut self, name: &str) -> ThemeMenuButton {
        self.base.name = Some(name.to_owned());
        self
    }

    pub fn is_open(&self) -> bool {
        self.menu.is_open()
    }

    /// Where the row labelled `label` ("System", "Light", "Dark") is drawn while the menu is
    /// open, in this widget's local space.
    pub fn row_rect(&self, label: &str) -> Option<Rect> {
        let mut out = Vec::new();
        self.menu
            .named_row_targets(&row_name(label), current_viewport(), &mut out);
        out.first().map(|t| t.rect_local)
    }

    fn open(&mut self) {
        let current = self.state.theme_preference();
        let items = CHOICES
            .iter()
            .map(|(label, id, icon, pref)| -> MenuEntry {
                MenuItem::action(*label, *id)
                    .icon(*icon)
                    .checked(*pref == current)
                    .into()
            })
            .collect();
        self.menu.replace_items(items);
        self.menu.open_at_local(Point::new(0.0, 0.0));
    }

    fn run(&self, action: &str) {
        if let Some((_, _, _, pref)) = CHOICES.iter().find(|(_, id, _, _)| *id == action) {
            self.state.set_theme_preference(*pref);
        }
    }
}

/// The automation name agg-gui gives the menu row labelled `label`.
fn row_name(label: &str) -> String {
    menu_row_name(&MenuItem::action(label, ""))
}

impl Widget for ThemeMenuButton {
    crate::widget_common!("ThemeMenuButton");

    fn layout(&mut self, available: Size) -> Size {
        if self.open_request.take() {
            self.open();
        }
        let size = match self.children.first_mut() {
            Some(button) => {
                let size = button.layout(available);
                button.set_bounds(Rect::new(0.0, 0.0, size.width, size.height));
                size
            }
            None => Size::new(0.0, 0.0),
        };
        self.bounds.width = size.width;
        self.bounds.height = size.height;
        size
    }

    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        self.menu.sync_root_origin(ctx);
    }

    fn on_event(&mut self, event: &Event) -> EventResult {
        if !self.menu.is_open() {
            return EventResult::Ignored;
        }
        if matches!(event, Event::MouseUp { .. }) && self.menu.take_suppress_mouse_up() {
            return EventResult::Consumed;
        }
        let (result, response) = self.menu.handle_local_event(event, current_viewport());
        match response {
            MenuResponse::Action(action) => {
                self.menu.close();
                self.run(&action);
                EventResult::Consumed
            }
            MenuResponse::Closed => EventResult::Consumed,
            MenuResponse::None => result,
        }
    }

    fn has_active_modal(&self) -> bool {
        self.menu.is_open()
    }

    fn hit_test_global_overlay(&self, _local_pos: Point) -> bool {
        self.menu.is_open()
    }

    fn keeps_focus_on_press(&self) -> bool {
        true
    }

    fn paint_global_overlay(&mut self, ctx: &mut dyn DrawCtx) {
        if self.menu.is_open() {
            let font = Arc::clone(&self.state.fonts().ui);
            self.menu
                .paint_local(ctx, font, FONT_SIZE, current_viewport());
        }
    }

    fn find_named_targets(&self, name: &str, out: &mut Vec<NamedTarget>) {
        self.menu.named_row_targets(name, current_viewport(), out);
    }
}

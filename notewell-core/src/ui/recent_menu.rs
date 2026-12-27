//! Recent files: the toolbar's Open button doubles as their menu, and the `AppState` actions
//! behind it (open a recent file, clear the list, reopen the last closed tab).
//!
//! The toolbar has no room for another button at the narrowest window, so the Recent menu
//! hangs off Open: a click opens files as before, a right-click (or a long press on touch,
//! which agg-gui delivers as a right-click) opens the menu. The tooltip says so.
//! [`OpenMenuButton`] wraps the ordinary icon `Button` and hosts agg-gui's `PopupMenu` the
//! way the theme button does (`theme_menu.rs`): the right press asks for the menu, the next
//! layout opens it hanging from the button, events reach it while it is open, and it paints
//! from the global overlay.
//!
//! The menu lists the recent files (`recent.rs`), most recent first: the file name, with its
//! folder as dim text under it and the full path as the row's tooltip. A file that no longer
//! exists is listed greyed out (it cannot be opened); "Remove Missing Files" drops those, and
//! "Clear Recent" empties the list. A file that vanishes between the menu opening and the
//! click is removed from the list with a status-bar notice.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use agg_gui::widgets::menu::{menu_row_name, MenuEntry, MenuItem, MenuResponse, PopupMenu};
use agg_gui::{
    current_viewport, Button, DrawCtx, Event, EventResult, MouseButton, NamedTarget, Point, Rect,
    Size, Widget, WidgetBase,
};

use super::state::{changed, AppState};
use crate::fonts::fa;

const FONT_SIZE: f64 = 13.0;
const CLEAR: &str = "recent.clear";
const REMOVE_MISSING: &str = "recent.remove-missing";
const OPEN_PREFIX: &str = "recent.open:";

impl AppState {
    /// Check the chosen folder on demand. Building the File menu should
    /// never enumerate every recently visited folder and archive.
    pub fn open_recent_folder(&self, path: &Path) {
        match self.platform().list_dir(path) {
            Ok(_) => self.set_sidebar_root(path.to_owned()),
            Err(err) => {
                self.set_message(format!("Could not open folder {}: {err}", path.display()))
            }
        }
    }

    pub fn clear_recent_folders(&self) {
        self.workspace().borrow_mut().clear_recent_folders();
        self.set_message("Cleared the recent folders");
    }

    /// The recent files, most recent first.
    pub fn recent_files(&self) -> Vec<PathBuf> {
        self.workspace().borrow().recent_files().to_vec()
    }

    /// Whether `path` still exists (the menu greys it out when not).
    pub fn recent_exists(&self, path: &Path) -> bool {
        self.platform().file_stamp(path).is_some()
    }

    /// Open a recent file; one that no longer opens is dropped from the list with a notice.
    pub fn open_recent(&self, path: &Path) {
        let failures = self
            .workspace()
            .borrow_mut()
            .open_paths(&**self.platform(), &[path.to_path_buf()]);
        if let Some(failure) = failures.first() {
            self.workspace()
                .borrow_mut()
                .forget_recent(&**self.platform(), path);
            self.set_message(format!(
                "Could not open {}: {}; removed it from the recent files",
                path.display(),
                failure.error
            ));
        } else {
            changed();
        }
    }

    /// Empty the recent files.
    pub fn clear_recent(&self) {
        self.workspace().borrow_mut().clear_recent();
        self.set_message("Cleared the recent files");
    }

    /// Drop the recent files that no longer exist.
    pub fn remove_missing_recent(&self) {
        let gone = self
            .workspace()
            .borrow_mut()
            .forget_missing_recent(&**self.platform());
        self.set_message(match gone {
            1 => "Removed 1 missing file from the recent files".to_owned(),
            n => format!("Removed {n} missing files from the recent files"),
        });
    }

    /// Reopen the most recently closed tab (Ctrl+Shift+T).
    pub fn reopen_closed_tab(&self) {
        let result = self
            .workspace()
            .borrow_mut()
            .reopen_closed(&**self.platform());
        match result {
            Ok(Some(_)) => changed(),
            Ok(None) => self.set_message("No closed tab to reopen"),
            Err(failure) => self.set_message(format!(
                "Could not reopen {}: {}",
                failure.path.display(),
                failure.error
            )),
        }
    }
}

/// The folder shown under a recent file's name: its last two folders, `…/` before them when
/// there are more.
pub fn recent_folder_text(path: &Path) -> String {
    let Some(parent) = path.parent() else {
        return String::new();
    };
    let parts: Vec<String> = parent
        .components()
        .filter_map(|c| match c {
            std::path::Component::Normal(p) => Some(p.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    if parts.len() <= 2 {
        return parent.display().to_string();
    }
    format!("…/{}", parts[parts.len() - 2..].join("/"))
}

/// The automation name agg-gui gives the menu row labelled `label`.
pub fn recent_row_name(label: &str) -> String {
    menu_row_name(&MenuItem::action(label, ""))
}

/// The Open button and its Recent menu (see the module header).
pub struct OpenMenuButton {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    base: WidgetBase,
    state: AppState,
    menu: PopupMenu,
    /// Set by a right press; the next layout opens the menu.
    open_request: Rc<Cell<bool>>,
    /// The paths behind the open menu's file rows, by row.
    paths: Vec<PathBuf>,
}

impl OpenMenuButton {
    /// Wrap `button` (the Open button, with its own click action).
    pub fn new(state: &AppState, button: Button) -> OpenMenuButton {
        OpenMenuButton {
            bounds: Rect::default(),
            children: vec![Box::new(button)],
            base: WidgetBase::new(),
            state: state.clone(),
            menu: PopupMenu::new(Vec::new()),
            open_request: Rc::new(Cell::new(false)),
            paths: Vec::new(),
        }
    }

    pub fn with_name(mut self, name: &str) -> OpenMenuButton {
        self.base.name = Some(name.to_owned());
        self
    }

    pub fn is_open(&self) -> bool {
        self.menu.is_open()
    }

    /// Open the menu at the next layout (what a right press does).
    pub fn request_open(&self) {
        self.open_request.set(true);
        changed();
    }

    /// Where the row labelled `label` is drawn while the menu is open, in this widget's local
    /// space.
    pub fn row_rect(&self, label: &str) -> Option<Rect> {
        let mut out = Vec::new();
        self.menu
            .named_row_targets(&recent_row_name(label), current_viewport(), &mut out);
        out.first().map(|t| t.rect_local)
    }

    fn open(&mut self) {
        self.paths = self.state.recent_files();
        let mut items: Vec<MenuEntry> = Vec::new();
        let mut missing = 0;
        for (i, path) in self.paths.iter().enumerate() {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            let mut item = MenuItem::action(name, format!("{OPEN_PREFIX}{i}"))
                .icon(fa::HISTORY)
                .description(recent_folder_text(path))
                .tooltip(path.display().to_string());
            if !self.state.recent_exists(path) {
                item = item.disabled();
                missing += 1;
            }
            items.push(item.into());
        }
        if items.is_empty() {
            items.push(MenuItem::action("No recent files", "").disabled().into());
        } else {
            items.push(MenuEntry::Separator);
            if missing > 0 {
                items.push(MenuItem::action("Remove Missing Files", REMOVE_MISSING).into());
            }
            items.push(
                MenuItem::action("Clear Recent", CLEAR)
                    .icon(fa::TRASH_O)
                    .into(),
            );
        }
        self.menu.replace_items(items);
        self.menu.open_at_local(Point::new(0.0, 0.0));
    }

    fn run(&self, action: &str) {
        if action == CLEAR {
            self.state.clear_recent();
        } else if action == REMOVE_MISSING {
            self.state.remove_missing_recent();
        } else if let Some(i) = action.strip_prefix(OPEN_PREFIX) {
            let path = i.parse::<usize>().ok().and_then(|i| self.paths.get(i));
            if let Some(path) = path {
                self.state.open_recent(path);
            }
        }
    }
}

impl Widget for OpenMenuButton {
    crate::widget_common!("OpenMenuButton");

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
            // The button ignores the right button, so its press bubbles up to here.
            if let Event::MouseDown {
                button: MouseButton::Right,
                ..
            } = event
            {
                self.request_open();
                return EventResult::Consumed;
            }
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

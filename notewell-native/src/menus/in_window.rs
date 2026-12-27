//! Present a shell menu model with agg-gui's in-window widgets.
use agg_gui::text::Font;
use agg_gui::widgets::menu::{MenuBar, MenuEntry, MenuItem, TopMenu};
use agg_gui_shell::menu_bar::{
    children_of, is_enabled, top_level_menus, MenuBarModel, MenuItemModel,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

/// Build a bar with fixed titles and live contents. Supply the platform's
/// menu order and explicit shortcuts (AppKit roles have no effect here).
pub fn in_window(model: MenuBarModel, font: Arc<Font>) -> MenuBar {
    // Keep the actions of the actual rows displayed. A dynamic list can
    // change between opening a menu and picking a row.
    let actions = Rc::new(RefCell::new(Vec::new()));
    let mut menus = Vec::new();
    for top in top_level_menus(&model.menus) {
        let index = menus.len();
        actions.borrow_mut().push(Vec::new());
        let slots = actions.clone();
        menus.push(
            TopMenu::new(top.text.clone(), vec![]).with_items_provider(move || {
                let mut current = Vec::new();
                let rows = if is_enabled(&top) {
                    entries(&top, index, &mut current)
                } else {
                    vec![]
                };
                slots.borrow_mut()[index] = current;
                rows
            }),
        );
    }
    MenuBar::new(font, menus, move |id| {
        let Some((menu, row)) = id.split_once('.') else {
            return;
        };
        let (Ok(menu), Ok(row)) = (menu.parse::<usize>(), row.parse::<usize>()) else {
            return;
        };
        let item = actions.borrow()[menu][row].clone();
        if is_enabled(&item) {
            if let Some(run) = item.action {
                run();
            }
        }
    })
}

fn entries(
    parent: &MenuItemModel,
    menu: usize,
    actions: &mut Vec<MenuItemModel>,
) -> Vec<MenuEntry> {
    children_of(parent)
        .into_iter()
        .map(|item| {
            if item.is_separator {
                return MenuEntry::Separator;
            }
            let mut row = if item.sub_menu_items.is_some() {
                MenuItem::submenu(&item.text, entries(&item, menu, actions))
            } else {
                let id = format!("{menu}.{}", actions.len());
                actions.push(item.clone());
                MenuItem::action(&item.text, id)
            };
            if !is_enabled(&item) {
                row = row.disabled();
            }
            if let Some(check) = item.is_checked {
                row = row.checked(check());
            }
            if let Some(shortcut) = item.shortcut {
                // The app already routes these keys. Only show the label here.
                row.shortcut = Some(shortcut.display_text());
            }
            if let Some(help) = item.tool_tip_text {
                row = row.tooltip(help);
            }
            row.into()
        })
        .collect()
}

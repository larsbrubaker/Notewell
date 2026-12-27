//! Desktop menus share the toolbar and keyboard actions. The shell installs the
//! native macOS menu. Other desktops use the same model in an agg-gui bar.
mod in_window;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use agg_gui::{App, HAnchor, Key, Modifiers, ThemePreference, Widget};
use agg_gui_shell::menu_bar::{
    self, MenuBarModel, MenuItemModel as Item, MenuItemRole, MenuShortcut,
};
use notewell_core::{workspace::APP_NAME, AppState, MarkdownView};

#[derive(Clone)]
pub struct Menus {
    state: AppState,
    native: Cell<bool>,
    modal: Rc<Cell<bool>>,
    markdown_focus: Rc<Cell<bool>>,
    pending: Rc<RefCell<Vec<Request>>>,
}

enum Request {
    Edit(char, bool),
    Quit,
    Message(&'static str, &'static str),
}

impl Menus {
    pub fn new(state: &AppState) -> Self {
        Self {
            native: Cell::new(false),
            state: state.clone(),
            modal: Default::default(),
            markdown_focus: Default::default(),
            pending: Default::default(),
        }
    }

    pub fn install(&self) -> Option<Box<dyn Widget>> {
        if cfg!(target_os = "macos") && menu_bar::install(self.model(true)) {
            self.native.set(true);
            return None;
        }
        Some(self.window_bar())
    }

    fn window_bar(&self) -> Box<dyn Widget> {
        let bar = in_window::in_window(self.model(false), self.state.fonts().ui.clone())
            .with_menu_width(agg_gui::widgets::menu::MenuWidth::FitContent)
            .with_id("menu-bar")
            .with_h_anchor(HAnchor::STRETCH);
        Box::new(bar)
    }

    pub fn update(&self, app: &App) {
        self.markdown_focus
            .set(app.focused_widget_type_name() == Some("RichMarkdownEditWidget"));
        // The in-window bar participates in modal routing and is itself a modal while open.
        self.modal
            .set(self.native.get() && agg_gui::widget::active_modal_path(app.root()).is_some());
    }

    /// Edit commands need the current focus (including search fields).
    /// Run them after the menu has closed and released the widget tree.
    pub fn process(&self, app: &mut App) -> bool {
        self.update(app);
        let requests = self.pending.take();
        for request in requests {
            match request {
                Request::Quit => return true,
                Request::Edit(c, shift) => {
                    let previous = agg_gui::event::current_modifiers();
                    let mac = agg_gui::platform::use_mac_key_bindings();
                    let mods = Modifiers {
                        meta: mac,
                        ctrl: !mac,
                        shift,
                        alt: false,
                    };
                    app.on_key_down(Key::Char(c), mods);
                    app.on_key_up(Key::Char(c), mods);
                    app.on_modifiers_changed(previous);
                }
                Request::Message(title, text) => {
                    rfd::MessageDialog::new()
                        .set_title(title)
                        .set_description(text)
                        .show();
                }
            }
        }
        false
    }

    fn action(
        &self,
        title: impl Into<String>,
        keys: &str,
        run: impl Fn(&AppState) + 'static,
    ) -> Item {
        let state = self.state.clone();
        let modal = self.modal.clone();
        let mut item = Item::new(title);
        if !keys.is_empty() {
            item.shortcut = Some(MenuShortcut::parse(keys).expect("valid menu shortcut"));
        }
        item.is_enabled = Some(Rc::new(move || !modal.get()));
        item.action = Some(Rc::new(move || run(&state)));
        item
    }

    fn request(&self, title: &str, keys: &str, make: impl Fn() -> Request + 'static) -> Item {
        let queue = self.pending.clone();
        self.action(title, keys, move |_| queue.borrow_mut().push(make()))
    }

    fn model(&self, mac: bool) -> MenuBarModel {
        let mut menus = Vec::new();
        let mut about = self.request("About Notewell", "", || {
            Request::Message(
                "About Notewell",
                concat!(
                    "Notewell ",
                    env!("CARGO_PKG_VERSION"),
                    "\nA tabbed text and Markdown editor."
                ),
            )
        });
        about.role = MenuItemRole::About;
        let mut quit = self.request(if mac { "Quit Notewell" } else { "Exit" }, "", || {
            Request::Quit
        });
        quit.role = MenuItemRole::Quit;
        if mac {
            menus.push(group(
                APP_NAME,
                vec![about.clone(), Item::separator(), quit.clone()],
            ));
        }

        let a = |label, keys, f: fn(&AppState)| self.action(label, keys, f);
        let text = |s: &AppState| {
            s.workspace()
                .borrow()
                .active_document()
                .is_some_and(|d| !d.is_viewer_only())
        };
        let multiple = |s: &AppState| s.workspace().borrow().len() > 1;
        let s = &self.state;
        let recent = self.clone();
        let folders = self.clone();
        let mut file = vec![
            a("New Tab", "Ctrl+N", AppState::new_tab),
            a("Open…", "Ctrl+O", AppState::open_files_dialog),
            a("Open Folder…", "Ctrl+Shift+O", AppState::open_folder_dialog),
            Item {
                sub_menu_items: Some(Rc::new(move || recent.recent_files())),
                ..Item::new("Recent Files")
            },
            Item {
                sub_menu_items: Some(Rc::new(move || folders.recent_folders())),
                ..Item::new("Recent Folders")
            },
            gated(
                a(
                    "Reopen Closed Tab",
                    "Ctrl+Shift+T",
                    AppState::reopen_closed_tab,
                ),
                s,
                |s| s.workspace().borrow().has_closed_tabs(),
            ),
            Item::separator(),
            gated(a("Save", "Ctrl+S", AppState::save_active), s, text),
            gated(
                a("Save As…", "Ctrl+Shift+S", AppState::save_active_as),
                s,
                text,
            ),
            gated(a("Save All", "Ctrl+Alt+S", AppState::save_all), s, |s| {
                s.workspace()
                    .borrow()
                    .documents()
                    .iter()
                    .any(|d| d.is_dirty())
            }),
            Item::separator(),
            gated(a("Close Tab", "Ctrl+W", AppState::close_active), s, |s| {
                !s.workspace().borrow().is_empty()
            }),
        ];
        if !mac {
            file.extend([Item::separator(), quit]);
        }
        menus.push(group("File", file));

        let edit =
            |title, keys, c, shift| self.request(title, keys, move || Request::Edit(c, shift));
        menus.push(group(
            "Edit",
            vec![
                edit("Undo", "Ctrl+Z", 'z', false),
                edit("Redo", "Ctrl+Shift+Z", 'z', true),
                Item::separator(),
                edit("Cut", "Ctrl+X", 'x', false),
                edit("Copy", "Ctrl+C", 'c', false),
                edit("Paste", "Ctrl+V", 'v', false),
                edit("Select All", "Ctrl+A", 'a', false),
                Item::separator(),
                gated(a("Find…", "Ctrl+F", |s| s.open_find(false)), s, text),
                gated(
                    a(
                        "Replace…",
                        if mac { "Ctrl+Alt+F" } else { "Ctrl+H" },
                        |s| s.open_find(true),
                    ),
                    s,
                    text,
                ),
                gated(a("Find Next", "F3", |s| s.find_again(false)), s, text),
                gated(
                    a("Find Previous", "Shift+F3", |s| s.find_again(true)),
                    s,
                    text,
                ),
                a(
                    "Find in Files…",
                    "Ctrl+Shift+F",
                    AppState::open_folder_search,
                ),
                gated(a("Go to Line…", "Ctrl+G", AppState::open_goto), s, text),
            ],
        ));

        menus.push(self.view_menu());
        // Command-B falls through to the sidebar outside the rendered editor.
        let format = |label, keys, letter| {
            let focused = self.markdown_focus.clone();
            gated(edit(label, keys, letter, false), s, move |_| focused.get())
        };
        menus.push(group(
            "Format",
            vec![
                format("Bold", "Ctrl+B", 'b'),
                format("Italic", "Ctrl+I", 'i'),
                format("Insert Link…", "Ctrl+K", 'k'),
            ],
        ));
        menus.push(group(
            "Window",
            vec![
                gated(
                    a("Next Tab", "Ctrl+PageDown", AppState::next_tab),
                    s,
                    multiple,
                ),
                gated(
                    a("Previous Tab", "Ctrl+PageUp", AppState::prev_tab),
                    s,
                    multiple,
                ),
            ],
        ));
        let mut help = vec![self.request("Keyboard Shortcuts", "", || {
            Request::Message(
                "Keyboard Shortcuts",
                concat!(
                    "Ctrl+Tab / Ctrl+Shift+Tab — Switch tabs\n",
                    "F6 / Shift+F6 — Switch panes\n",
                    "Escape — Close Find\n",
                    "Ctrl+scroll — Zoom\n\n",
                    "See the menus for file, editing and formatting shortcuts."
                ),
            )
        })];
        if !mac {
            help.extend([Item::separator(), about]);
        }
        menus.push(group("Help", help));
        MenuBarModel { menus }
    }

    fn view_menu(&self) -> Item {
        let s = &self.state;
        let a = |label, keys, f: fn(&AppState)| self.action(label, keys, f);
        let views = [
            ("Source", MarkdownView::Source),
            ("Rendered", MarkdownView::Rendered),
            ("Split", MarkdownView::Split),
        ]
        .into_iter()
        .map(|(label, view)| {
            checked(
                self.action(label, "", move |s| s.set_markdown_view(view)),
                s,
                move |s| {
                    s.workspace()
                        .borrow()
                        .active_document()
                        .is_some_and(|d| d.markdown_view == view)
                },
            )
        })
        .collect();
        let themes = [
            ("System", ThemePreference::System),
            ("Light", ThemePreference::Light),
            ("Dark", ThemePreference::Dark),
        ]
        .into_iter()
        .map(|(label, theme)| {
            checked(
                self.action(label, "", move |s| s.set_theme_preference(theme)),
                s,
                move |s| s.theme_preference() == theme,
            )
        })
        .collect();
        group(
            "View",
            vec![
                gated(
                    checked(a("Sidebar", "", AppState::toggle_sidebar), s, |s| {
                        s.workspace().borrow().sidebar_visible()
                    }),
                    s,
                    |s| s.workspace().borrow().sidebar_root().is_some(),
                ),
                checked(a("Word Wrap", "", AppState::toggle_word_wrap), s, |s| {
                    s.workspace().borrow().word_wrap()
                }),
                gated(group("Markdown", views), s, |s| {
                    s.workspace()
                        .borrow()
                        .active_document()
                        .is_some_and(|d| d.language().is_markdown())
                }),
                group("Theme", themes),
                Item::separator(),
                a("Zoom In", "Ctrl+=", AppState::zoom_in),
                a("Zoom Out", "Ctrl+-", AppState::zoom_out),
                a("Reset Zoom", "Ctrl+0", AppState::zoom_reset),
            ],
        )
    }

    fn recent_folders(&self) -> Vec<Item> {
        let mut rows = Vec::new();
        for path in self.state.workspace().borrow().recent_folders() {
            let target = path.clone();
            rows.push(self.action(path.display().to_string(), "", move |s| {
                s.open_recent_folder(&target)
            }));
        }
        if !rows.is_empty() {
            rows.push(Item::separator());
        }
        rows.push(gated(
            self.action("Clear Recent Folders", "", AppState::clear_recent_folders),
            &self.state,
            |s| !s.workspace().borrow().recent_folders().is_empty(),
        ));
        rows
    }

    fn recent_files(&self) -> Vec<Item> {
        let mut rows = Vec::new();
        for path in self.state.recent_files() {
            let target = path.clone();
            rows.push(gated(
                self.action(path.display().to_string(), "", move |s| {
                    s.open_recent(&target)
                }),
                &self.state,
                move |s| s.recent_exists(&path),
            ));
        }
        if !rows.is_empty() {
            rows.push(Item::separator());
        }
        rows.push(gated(
            self.action("Clear Recent Files", "", AppState::clear_recent),
            &self.state,
            |s| !s.recent_files().is_empty(),
        ));
        rows
    }
}

fn group(title: &str, items: Vec<Item>) -> Item {
    Item {
        sub_menu_items: Some(Rc::new(move || items.clone())),
        ..Item::new(title)
    }
}

fn gated(mut item: Item, state: &AppState, enabled: impl Fn(&AppState) -> bool + 'static) -> Item {
    let state = state.clone();
    let base = item.is_enabled.take();
    item.is_enabled = Some(Rc::new(move || {
        base.as_ref().is_none_or(|gate| gate()) && enabled(&state)
    }));
    item
}

fn checked(mut item: Item, state: &AppState, check: impl Fn(&AppState) -> bool + 'static) -> Item {
    let state = state.clone();
    item.is_checked = Some(Rc::new(move || check(&state)));
    item
}

#[cfg(test)]
mod tests {
    use super::*;
    use agg_gui::{MouseButton, Size};
    use menu_bar::{children_of, is_enabled};
    use notewell_core::{install_theme_and_fonts, Workspace};

    fn menus() -> Menus {
        let fonts = install_theme_and_fonts(1.0).unwrap();
        let state = AppState::new(
            Workspace::new(),
            Rc::new(notewell_core::MemoryPlatform::new()),
            fonts,
        );
        Menus::new(&state)
    }

    fn row(menu: &Item, name: &str) -> Item {
        children_of(menu)
            .into_iter()
            .find(|i| i.text == name)
            .unwrap()
    }

    #[test]
    fn native_roles_and_live_state() {
        let menus = menus();
        let model = menus.model(true);
        assert_eq!(
            model
                .menus
                .iter()
                .map(|m| m.text.as_str())
                .collect::<Vec<_>>(),
            ["Notewell", "File", "Edit", "View", "Format", "Window", "Help"]
        );
        assert_eq!(
            row(&model.menus[0], "Quit Notewell").role,
            MenuItemRole::Quit
        );
        let next = row(&model.menus[5], "Next Tab");
        assert!(!is_enabled(&next));
        for _ in 0..2 {
            row(&model.menus[1], "New Tab").action.unwrap()();
        }
        assert!(is_enabled(&next));
        let wrap = row(&model.menus[3], "Word Wrap");
        let checked = wrap.is_checked.unwrap();
        let before = checked();
        wrap.action.unwrap()();
        assert_ne!(checked(), before);
        menus.modal.set(true);
        assert!(!is_enabled(&next));
    }

    #[test]
    fn recent_items_follow_the_workspace_after_installation() {
        let platform = Rc::new(notewell_core::MemoryPlatform::new());
        let state = AppState::new(
            Workspace::new(),
            platform.clone(),
            install_theme_and_fonts(1.).unwrap(),
        );
        let menus = Menus::new(&state);
        let recent = row(&menus.model(true).menus[1], "Recent Files");
        assert!(!is_enabled(&row(&recent, "Clear Recent Files")));
        let path = std::path::Path::new("/notes/test.txt");
        platform.insert_file(path, "hello");
        state.workspace().borrow_mut().note_recent(&*platform, path);
        let file = row(&recent, &path.display().to_string());
        assert!(is_enabled(&file));
        file.action.unwrap()();
        assert_eq!(
            state.workspace().borrow().active_document().unwrap().text(),
            "hello"
        );
        row(&recent, "Clear Recent Files").action.unwrap()();
        assert_eq!(children_of(&recent).len(), 1);
    }

    #[test]
    fn both_menu_layouts_reopen_a_zip_and_its_tga() {
        use std::io::Write;
        let path = std::env::temp_dir().join(format!("notewell-menu-{}.zip", std::process::id()));
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        zip.start_file("Bat/Fly.tga", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(&[
            0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 0, 32, 40, 3, 2, 1, 128,
        ])
        .unwrap();
        zip.finish().unwrap();
        let member = path.join("Bat/Fly.tga");
        for mac in [false, true] {
            let state = AppState::new(
                Workspace::new(),
                Rc::new(crate::platform::NativePlatform::new()),
                install_theme_and_fonts(1.).unwrap(),
            );
            let menus = Menus::new(&state);
            let file = &menus.model(mac).menus[usize::from(mac)];
            let folders = row(file, "Recent Folders");
            let files = row(file, "Recent Files");
            assert!(!is_enabled(&row(&folders, "Clear Recent Folders")));
            assert!(state.open_paths(&[path.clone(), member.clone()]));
            state.workspace().borrow_mut().force_close(0);
            state.set_sidebar_root(std::env::temp_dir());
            row(&folders, &path.display().to_string()).action.unwrap()();
            assert_eq!(
                state.workspace().borrow().sidebar_root(),
                Some(path.as_path())
            );
            let entry = row(&files, &member.display().to_string());
            assert!(is_enabled(&entry));
            entry.action.unwrap()();
            let picture = state
                .workspace()
                .borrow()
                .active_document()
                .unwrap()
                .shown_picture()
                .unwrap()
                .unwrap();
            assert_eq!(*picture.rgba, [1, 2, 3, 128]);
            row(&folders, "Clear Recent Folders").action.unwrap()();
            assert_eq!(children_of(&folders).len(), 1);
            assert_eq!(state.recent_files(), std::slice::from_ref(&member));
        }
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn window_bar_runs_new_tab_and_keeps_shortcuts_single() {
        let _platform = agg_gui::platform::override_platform_for_thread(agg_gui::Platform::Windows);
        let menus = menus();
        let state = &menus.state;
        let mut app =
            notewell_core::ui::build_desktop_app(state.clone(), vec![], Some(menus.window_bar()));
        let size = Size::new(1000., 700.);
        app.layout(size);
        let count = state.workspace().borrow().len();
        for name in ["Edit Menu", "File Menu"] {
            let p = agg_gui::widget::find_widget_screen_rect(app.root(), name)
                .unwrap()
                .center();
            app.on_mouse_move(p.x, size.height - p.y);
            if name == "Edit Menu" {
                app.on_mouse_down(
                    p.x,
                    size.height - p.y,
                    MouseButton::Left,
                    Modifiers::default(),
                );
                app.on_mouse_up(
                    p.x,
                    size.height - p.y,
                    MouseButton::Left,
                    Modifiers::default(),
                );
            }
            app.layout(size);
            menus.update(&app);
        }
        let bar = agg_gui::widget::find_widget_by_id(app.root(), "menu-bar").unwrap();
        let bounds = agg_gui::widget::find_widget_screen_rect(app.root(), "menu-bar").unwrap();
        let mut targets = vec![];
        bar.find_named_targets("New Tab Menu Item", &mut targets);
        assert_eq!(
            targets.len(),
            1,
            "bar {bounds:?} modal {:?}",
            agg_gui::widget::active_modal_path(app.root())
        );
        let p = targets[0].rect_local.center();
        app.on_mouse_move(bounds.x + p.x, size.height - bounds.y - p.y);
        app.on_mouse_down(
            bounds.x + p.x,
            size.height - bounds.y - p.y,
            MouseButton::Left,
            Modifiers::default(),
        );
        app.on_mouse_up(
            bounds.x + p.x,
            size.height - bounds.y - p.y,
            MouseButton::Left,
            Modifiers::default(),
        );
        assert_eq!(state.workspace().borrow().len(), count + 1);
        app.on_key_down(
            Key::Char('n'),
            Modifiers {
                ctrl: true,
                ..Default::default()
            },
        );
        assert_eq!(state.workspace().borrow().len(), count + 2);
    }

    #[test]
    fn bold_is_only_available_in_the_rendered_editor() {
        let menus = menus();
        let state = &menus.state;
        let bold = row(&menus.model(true).menus[4], "Bold");
        assert!(!is_enabled(&bold));
        state.new_tab();
        {
            let mut workspace = state.workspace().borrow_mut();
            let doc = workspace.active_document_mut().unwrap();
            doc.set_language(notewell_core::language::Language::Markdown);
            doc.set_text("word".into());
        }
        state.set_markdown_view(MarkdownView::Rendered);
        let mut app = notewell_core::build_app(state.clone());
        let size = Size::new(1000., 700.);
        app.layout(size);
        app.on_mouse_down(500., 220., MouseButton::Left, Modifiers::default());
        app.on_mouse_up(500., 220., MouseButton::Left, Modifiers::default());
        menus.update(&app);
        assert!(is_enabled(&bold), "{:?}", app.focused_widget_type_name());
        row(&menus.model(true).menus[2], "Select All")
            .action
            .unwrap()();
        bold.action.unwrap()();
        menus.process(&mut app);
        app.layout(size);
        assert!(state
            .workspace()
            .borrow()
            .active_document()
            .unwrap()
            .text()
            .contains("**word**"));
    }

    #[test]
    fn menu_select_all_targets_the_editor() {
        let menus = menus();
        let state = &menus.state;
        state.new_tab();
        state
            .workspace()
            .borrow_mut()
            .active_document_mut()
            .unwrap()
            .set_text("original".into());
        let mut app = notewell_core::build_app(state.clone());
        app.layout(Size::new(1000., 700.));
        row(&menus.model(true).menus[2], "Select All")
            .action
            .unwrap()();
        assert!(!menus.process(&mut app));
        app.on_key_down(Key::Backspace, Modifiers::default());
        assert_eq!(
            state.workspace().borrow().active_document().unwrap().text(),
            ""
        );
    }
}

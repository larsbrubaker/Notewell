//! # WebAssembly shell for Notewell
//!
//! `agg-gui-web-shell` owns the canvas (`#notewell-canvas` in `web/index.html`), the GPU
//! surface, the frame loop and DOM input. This crate supplies the browser half of
//! `notewell_core::Platform` as [`WebPlatform`]:
//!
//! - **files** — Notewell's own sources, compiled in (`notewell_core::samples`), in a
//!   `MemoryPlatform` under `/notewell`; saving writes there, so edits last until the page
//!   reloads (the session keeps unsaved text across reloads);
//! - **pictures** — the sample folder's pictures are not compiled in; the deployed site (and
//!   `bun run dev`) serves them beside the page (`notewell_core::samples::published_sample_url`),
//!   so [`Platform::published_url`] names that url and a Markdown file's picture is fetched
//!   from there by the browser. Pictures anywhere else, and web pictures a document links to,
//!   are not fetched;
//! - **dialogs** — the browser has no file system to pick from: Open files picks nothing,
//!   Open folder goes back to `/notewell`, and Save As picks nothing;
//! - **session** — `localStorage` under [`SESSION_KEY`];
//! - **title** — `document.title`.
//!
//! A first visit (no saved session) shows the sample folder with `README.md` open. The
//! session is saved when the page is hidden or closed (`visibilitychange` / `pagehide`) and
//! every few seconds while it changes. While the theme is System it follows the browser's
//! `prefers-color-scheme` (agg-gui's `detect_system_theme`), checked from the idle hook, which
//! also runs the disk watcher (`AppState::poll_disk`; nothing else writes the memory files,
//! so it only ever finds Notewell's own saves, which it ignores). The zoom shortcuts
//! (Ctrl+= / Ctrl+- / Ctrl+0) are claimed so they zoom the editor rather than the page;
//! Ctrl+Shift+T is not claimable (the browser keeps it to reopen its own tabs).
//! Ctrl+PageUp / PageDown (with or without Shift) are claimed for Notewell's own tabs; a
//! browser that reserves them still switches its own tabs, and every browser keeps Ctrl+Tab,
//! so a click on a tab is the way that always works there.
//!
//! On native targets the crate is empty (a workspace member only so fmt and clippy cover it).

#![cfg(target_arch = "wasm32")]

use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use agg_gui_web_shell::agg_gui::{App, Key};
use agg_gui_web_shell::{
    start, LocalStorageSettings, RedrawPolicy, SettingsStore, WebShellConfig, WebShellControl,
    WebShellError, WebShellHost,
};
use notewell_core::samples::{demo_path, demo_platform, published_sample_url, DEMO_ROOT};
use notewell_core::workspace::APP_NAME;
use notewell_core::{
    build_app, install_theme_and_fonts, AppState, DirEntry, FileStamp, MemoryPlatform, Platform,
    Workspace,
};
use wasm_bindgen::prelude::*;
use web_time::{Duration, Instant};

/// `id` of the canvas in `web/index.html`.
const CANVAS_ID: &str = "notewell-canvas";

/// The `localStorage` key of the saved session.
pub const SESSION_KEY: &str = "notewell.session.v1";

/// How often a changed session is saved while the page is in use.
const AUTOSAVE_EVERY: Duration = Duration::from_secs(5);

/// The browser platform (see the module header).
pub struct WebPlatform {
    files: MemoryPlatform,
    storage: LocalStorageSettings,
}

impl Platform for WebPlatform {
    fn read_file(&self, path: &Path) -> io::Result<Vec<u8>> {
        self.files.read_file(path)
    }

    fn write_file(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        self.files.write_file(path, bytes)
    }

    fn file_stamp(&self, path: &Path) -> Option<FileStamp> {
        self.files.file_stamp(path)
    }

    fn list_dir(&self, path: &Path) -> io::Result<Vec<DirEntry>> {
        self.files.list_dir(path)
    }

    fn pick_open_files(&self) -> Vec<PathBuf> {
        Vec::new()
    }

    fn pick_folder(&self) -> Option<PathBuf> {
        Some(PathBuf::from(DEMO_ROOT))
    }

    fn pick_save_path(&self, _suggested_name: &str, _start_dir: Option<&Path>) -> Option<PathBuf> {
        None
    }

    fn load_session(&self) -> Option<String> {
        self.storage.load()
    }

    fn save_session(&self, json: &str) {
        if let Err(err) = self.storage.save(json) {
            web_sys_log(&format!("notewell: could not save the session: {err}"));
        }
    }

    fn published_url(&self, path: &Path) -> Option<String> {
        published_sample_url(path)
    }

    fn set_window_title(&self, title: &str) {
        if let Some(document) = agg_gui_web_shell::web_sys::window().and_then(|w| w.document()) {
            document.set_title(title);
        }
    }
}

fn web_sys_log(text: &str) {
    agg_gui_web_shell::web_sys::console::warn_1(&JsValue::from_str(text));
}

#[wasm_bindgen(start)]
pub fn main() -> Result<(), JsValue> {
    let config = WebShellConfig::new(CANVAS_ID)
        .with_app_name(APP_NAME)
        .with_device_label("notewell-web")
        .with_redraw_policy(RedrawPolicy::Reactive)
        .with_claimed_shortcut('s')
        .with_claimed_shortcut('o')
        .with_claimed_shortcut('b')
        .with_claimed_shortcut('n')
        .with_claimed_shortcut('w')
        .with_claimed_shortcut('=')
        .with_claimed_shortcut('+')
        .with_claimed_shortcut('-')
        .with_claimed_shortcut('0')
        .with_claimed_key_chord(Key::PageDown)
        .with_claimed_key_chord(Key::PageUp);
    start(config, |init| {
        let fonts = install_theme_and_fonts(init.device_scale()).map_err(WebShellError::app)?;
        let platform = Rc::new(WebPlatform {
            files: demo_platform(),
            storage: LocalStorageSettings::new(SESSION_KEY),
        });
        let first_visit = platform.load_session().is_none();
        let workspace = Workspace::load_session(&*platform);
        let state = AppState::new(workspace, platform, fonts);
        if first_visit {
            state.open_paths(&[PathBuf::from(DEMO_ROOT), demo_path("README.md")]);
        }
        let saved = state.session_json();
        Ok((
            build_app(state.clone()),
            Host {
                state,
                last_check: Instant::now(),
                saved,
            },
        ))
    })
    .map_err(|err| JsValue::from_str(&err.to_string()))
}

/// The app side of the frame loop: session saving, and following the browser's light / dark
/// setting while the theme is System.
struct Host {
    state: AppState,
    last_check: Instant,
    saved: String,
}

impl Host {
    fn save_if_changed(&mut self) {
        let json = self.state.session_json();
        if json != self.saved {
            self.state.platform().save_session(&json);
            self.saved = json;
        }
    }
}

impl WebShellHost for Host {
    fn on_idle(&mut self, _app: &mut App, control: &mut WebShellControl<'_>) {
        // Follow the page's `prefers-color-scheme` while on System (throttled inside).
        self.state.poll_system_theme();
        self.state.poll_disk();
        if self.last_check.elapsed() >= AUTOSAVE_EVERY && control.pointer_idle() {
            self.last_check = Instant::now();
            self.save_if_changed();
        }
    }

    fn on_page_hide(&mut self, _app: &mut App) {
        self.save_if_changed();
    }
}

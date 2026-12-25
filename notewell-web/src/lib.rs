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
//! - **dialogs** — the browser has no file system to pick from: Open files shows the
//!   browser's file picker and opens what it chooses as a drop would ([`picker`], files up
//!   to 256 MB), Open folder
//!   goes back to `/notewell` (or the served docs), and Save As picks nothing;
//! - **dropped and picked files** — a page sees their names and bytes, never a path, so
//!   [`Platform::import_file`] keeps each in the memory tree under `/dropped`, from where it
//!   opens like any other file (a picture in the image viewer), until its last tab closes
//!   ([`Platform::release_imported_files`]);
//! - **served docs** — `?docs=/project/guide/&open=page.md` in the page's url opens a folder of
//!   Markdown docs on the same site, read-only ([`served`] fetches it before the app starts,
//!   `notewell_core::served_docs` has the rules). Its pictures are fetched when a page shows
//!   them, under the same rules as its pages ([`Platform::fetch_picture`]), and its links open its other pages here and web links in a new browser tab;
//! - **session** — `localStorage` under [`SESSION_KEY`]. Every project site of an account shares
//!   that storage, so a page with `docs` in its url neither reads nor writes it, even when the
//!   docs could not be opened: the link never changes a visitor's own tabs or unsaved text, and
//!   does not count as their first visit;
//! - **snippets** — a built-in `markdown.json` and `plaintext.json` (type `curdate` for the
//!   date) and the page's local time from `Date` ([`demo_snippets`]);
//! - **title** — `document.title`.
//!
//! A first visit (no saved session) shows the sample folder with `README.md` open. The
//! session is saved when the page is hidden or closed (`visibilitychange` / `pagehide`) and
//! every few seconds while it changes. While the theme is System it follows the browser's
//! `prefers-color-scheme` (agg-gui's `detect_system_theme`), checked from the idle hook, which
//! also runs the disk watcher (`AppState::poll_disk`; nothing else writes the memory files,
//! so it only ever finds Notewell's own saves, which it ignores). Notewell's shortcuts are
//! claimed from the browser before the keyboard bridge starts
//! (`notewell_core::web_keys::claim_web_keys`, which lists them and the ones left to the
//! browser): Ctrl+F opens only Notewell's find bar, F3 steps its matches, the zoom keys zoom
//! the editor rather than the page. A browser that reserves a chord (Ctrl+N, Ctrl+W, Ctrl+Tab,
//! Ctrl+PageUp / PageDown in a browser tab) still acts on it, so a click on a tab is the way
//! that always works there.
//!
//! On native targets the crate is empty (a workspace member only so fmt and clippy cover it).

#![cfg(target_arch = "wasm32")]
#![forbid(unsafe_code)]

mod demo_snippets;
mod picker;
mod served;

use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use agg_gui_web_shell::agg_gui::App;
use agg_gui_web_shell::{
    start, LocalStorageSettings, RedrawPolicy, SettingsStore, WebShellConfig, WebShellControl,
    WebShellError, WebShellHost,
};
use notewell_core::platform::{LinkTarget, PictureDone};
use notewell_core::samples::{demo_path, demo_platform, published_sample_url, DEMO_ROOT};
use notewell_core::served_docs::DocsStart;
use notewell_core::snippets::LocalDateTime;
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
    /// Shared with the file picker, which keeps the files it reads here (`picker.rs`).
    files: Rc<MemoryPlatform>,
    /// The saved session; `None` while showing served docs, which must not touch it (see the
    /// module header).
    storage: Option<LocalStorageSettings>,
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

    fn create_new_file(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        self.files.create_new_file(path, bytes)
    }

    fn list_dir(&self, path: &Path) -> io::Result<Vec<DirEntry>> {
        self.files.list_dir(path)
    }

    fn pick_open_files(&self) -> Vec<PathBuf> {
        // The picker answers later, through the app's drop handling (see `picker.rs`).
        picker::open_file_picker(Rc::clone(&self.files));
        Vec::new()
    }

    fn import_file(&self, name: &str, bytes: Vec<u8>) -> io::Result<PathBuf> {
        self.files.import_file(name, bytes)
    }

    fn release_imported_files(&self, in_use: &dyn Fn(&Path) -> bool) -> Vec<PathBuf> {
        self.files.release_imported_files(in_use)
    }

    fn pick_folder(&self) -> Option<PathBuf> {
        let docs = self.files.served_docs_root();
        Some(docs.unwrap_or_else(|| PathBuf::from(DEMO_ROOT)))
    }

    fn pick_save_path(&self, _suggested_name: &str, _start_dir: Option<&Path>) -> Option<PathBuf> {
        None
    }

    fn load_session(&self) -> Option<String> {
        self.storage.as_ref()?.load()
    }

    fn save_session(&self, json: &str) {
        let Some(storage) = &self.storage else {
            return;
        };
        if let Err(err) = storage.save(json) {
            web_sys_log(&format!("notewell: could not save the session: {err}"));
        }
    }

    fn published_url(&self, path: &Path) -> Option<String> {
        self.files
            .published_url(path)
            .or_else(|| published_sample_url(path))
    }

    /// A picture of the served docs with the strict request of their pages (`served.rs`); a
    /// sample's as before.
    fn fetch_picture(&self, path: &Path, url: String, cap: u64, done: PictureDone) {
        if self.files.read_only_reason(path).is_some() {
            served::fetch_picture(url, cap, done);
        } else {
            agg_gui_web_shell::agg_gui::fetch_bytes(url, done);
        }
    }

    fn read_only_reason(&self, path: &Path) -> Option<String> {
        self.files.read_only_reason(path)
    }

    fn link_target(&self, path: &Path, url: &str) -> LinkTarget {
        self.files.link_target(path, url)
    }

    fn open_web_link(&self, url: &str) {
        // With `noopener` the browser returns no window, whether or not it opened one.
        if let Some(window) = agg_gui_web_shell::web_sys::window() {
            let _ = window.open_with_url_and_target_and_features(url, "_blank", "noopener");
        }
    }

    fn local_date_time(&self) -> LocalDateTime {
        demo_snippets::local_date_time()
    }

    fn snippet_files(&self) -> Vec<(String, String)> {
        demo_snippets::demo_snippet_files()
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
    // Before `start` installs the keyboard listeners (see the module header).
    notewell_core::web_keys::claim_web_keys();
    let files = Rc::new(demo_platform());
    let Some(request) = served::requested() else {
        return run(files, None);
    };
    // `start` installs the shell's panic report, but only once the docs are here.
    std::panic::set_hook(Box::new(|info| {
        agg_gui_web_shell::web_sys::console::error_1(&JsValue::from_str(&info.to_string()));
    }));
    wasm_bindgen_futures::spawn_local(async move {
        let docs = served::fetch_docs(request, &files).await;
        // The shell has already shown the error in place of the canvas.
        let _ = run(files, Some(docs));
    });
    Ok(())
}

/// Start the app over `files`; `docs` is what became of the docs the page's url asked for, if
/// it did (see the module header).
fn run(files: Rc<MemoryPlatform>, docs: Option<Result<DocsStart, String>>) -> Result<(), JsValue> {
    served::remove_loading_notice();
    let config = WebShellConfig::new(CANVAS_ID)
        .with_app_name(APP_NAME)
        .with_device_label("notewell-web")
        .with_redraw_policy(RedrawPolicy::Reactive);
    start(config, |init| {
        let fonts = install_theme_and_fonts(init.device_scale()).map_err(WebShellError::app)?;
        let platform = Rc::new(WebPlatform {
            files,
            storage: docs
                .is_none()
                .then(|| LocalStorageSettings::new(SESSION_KEY)),
        });
        let first_visit = platform.load_session().is_none();
        let workspace = Workspace::load_session(&*platform);
        let state = AppState::new(workspace, platform, fonts);
        let samples = [PathBuf::from(DEMO_ROOT), demo_path("README.md")];
        match docs {
            Some(docs) => state.open_served_docs(docs, &samples),
            None if first_visit => {
                state.open_paths(&samples);
            }
            None => {}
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

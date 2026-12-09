//! The theme half of `AppState`: choosing System / Light / Dark, and following the OS while on
//! System.
//!
//! The workspace holds the preference and the OS theme last read (`workspace.rs`); this file
//! asks the OS, through a [`ThemeDetector`] (agg-gui's `system_theme_cached` in the app, a
//! fixed or scripted answer in the tests, so they never depend on the host's theme), and
//! installs the matching agg-gui visuals whenever the resolved theme changes.
//!
//! Following the OS is polling: [`AppState::poll_system_theme`] runs from the per-frame sync
//! (`AppState::sync_frame`) and the shells' idle hooks, and asks the OS at most every
//! [`SYSTEM_THEME_POLL`] of agg-gui's UI clock (`agg_gui::clock`, which tests advance). The
//! UI thread never waits for the OS: `system_theme_cached` answers from its last reading and
//! refreshes it on a background thread where a reading is slow (a D-Bus connection or a
//! `dconf` process on Linux), so a switch shows up a poll later there. An idle
//! window polls when the loop next wakes; switching the OS theme sends the window an event on
//! Windows and macOS, which wakes it. When the answer changes the resolved theme, the
//! workspace's version goes up (the rebuild keys hash `Workspace::is_dark`) and the new
//! visuals go in.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use agg_gui::{clock, ThemePreference, Visuals};
use web_time::Instant;

use super::state::{changed, AppState};

/// Asks the OS which theme it is in; answers Dark or Light.
pub type ThemeDetector = Rc<dyn Fn() -> ThemePreference>;

/// How often a System preference asks the OS again.
pub const SYSTEM_THEME_POLL: Duration = Duration::from_secs(2);

/// The detector and when it was last asked.
pub(super) struct ThemeCells {
    detect: ThemeDetector,
    last_poll: Cell<Option<Instant>>,
}

impl ThemeCells {
    pub(super) fn new(detect: ThemeDetector) -> ThemeCells {
        ThemeCells {
            detect,
            last_poll: Cell::new(None),
        }
    }
}

/// The detector the app uses: agg-gui's non-blocking reading of the OS (or the browser)
/// setting.
pub fn os_theme_detector() -> ThemeDetector {
    Rc::new(agg_gui::system_theme_cached)
}

impl AppState {
    /// The theme the user chose.
    pub fn theme_preference(&self) -> ThemePreference {
        self.workspace().borrow().theme()
    }

    /// Whether the theme in effect is dark.
    pub fn is_dark(&self) -> bool {
        self.workspace().borrow().is_dark()
    }

    /// Choose System, Light or Dark (the toolbar's theme menu). Choosing System reads the OS
    /// at once.
    pub fn set_theme_preference(&self, theme: ThemePreference) {
        self.workspace().borrow_mut().set_theme(theme);
        if theme == ThemePreference::System {
            self.read_system_theme();
        }
        self.install_theme();
        changed();
    }

    /// Ask the OS again if the preference is System and [`SYSTEM_THEME_POLL`] has passed since
    /// the last time; re-install the visuals when the resolved theme changed. Returns whether
    /// it did.
    pub fn poll_system_theme(&self) -> bool {
        if self.theme_preference() != ThemePreference::System {
            return false;
        }
        let cells = self.theme_cells();
        if let Some(last) = cells.last_poll.get() {
            if clock::since(last) < SYSTEM_THEME_POLL {
                return false;
            }
        }
        let was_dark = self.is_dark();
        self.read_system_theme();
        if self.is_dark() == was_dark {
            return false;
        }
        self.install_theme();
        changed();
        true
    }

    /// Read the OS theme into the workspace now.
    pub(super) fn read_system_theme(&self) {
        let cells = self.theme_cells();
        let os = (cells.detect)();
        cells.last_poll.set(Some(clock::now()));
        self.workspace().borrow_mut().set_system_theme(os);
    }

    /// Install the visuals of the resolved theme.
    pub(super) fn install_theme(&self) {
        let resolved = self.workspace().borrow().resolved_theme();
        agg_gui::set_visuals(Visuals::for_preference(resolved));
    }
}

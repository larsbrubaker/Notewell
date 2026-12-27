//! The recently opened files, sidebar folders and recently closed tabs, as part of the [`Workspace`].
//!
//! - **Recent files**: up to [`RECENT_LIMIT`] paths, most recent first, updated when a file
//!   is opened as an ordinary tab (the Open dialog, the command line, a drop, a double click in
//!   the sidebar; a single-click preview is browsing and does not count) and when a document
//!   is saved under a new name. A path that names a file already in the list (however it is
//!   spelt, [`same_file_path`] over [`Platform::canonical_path`]) moves to the front instead of
//!   appearing twice. The list is kept in the session. A file that no longer exists stays
//!   listed (the menu greys it) until the user removes it or tries to open it.
//! - **Closed tabs**: the files of the last [`CLOSED_LIMIT`] tabs closed (untitled tabs have
//!   none), for Ctrl+Shift+T. Only for this run, not saved in the session.

use std::path::{Path, PathBuf};

use crate::document::Document;
use crate::platform::{same_file_path, Platform};
use crate::workspace::{OpenFailure, Workspace};

/// How many recent files the list keeps.
pub const RECENT_LIMIT: usize = 15;
/// How many closed tabs Ctrl+Shift+T can bring back.
pub const CLOSED_LIMIT: usize = 30;

impl Workspace {
    /// Sidebar roots, including archives, most recent first. Expanding a row
    /// leaves the current location unchanged.
    pub fn recent_folders(&self) -> &[PathBuf] {
        &self.recent_folders
    }

    pub(crate) fn note_folder(&mut self, path: &Path) {
        if path.as_os_str().is_empty() {
            return;
        }
        self.recent_folders.retain(|p| !same_file_path(p, path));
        self.recent_folders.insert(0, path.to_owned());
        self.recent_folders.truncate(RECENT_LIMIT);
    }

    pub fn clear_recent_folders(&mut self) {
        self.recent_folders.clear();
    }

    /// The recently opened files, most recent first.
    pub fn recent_files(&self) -> &[PathBuf] {
        &self.recent
    }

    /// Put `path` at the front of the recent files (moving it there when already listed) and
    /// drop the oldest past [`RECENT_LIMIT`].
    pub fn note_recent(&mut self, platform: &dyn Platform, path: &Path) {
        self.forget_recent(platform, path);
        self.recent.insert(0, path.to_path_buf());
        self.recent.truncate(RECENT_LIMIT);
    }

    /// Remove `path` from the recent files; returns whether it was listed.
    pub fn forget_recent(&mut self, platform: &dyn Platform, path: &Path) -> bool {
        let wanted = platform.canonical_path(path);
        let before = self.recent.len();
        self.recent
            .retain(|p| !same_file_path(&platform.canonical_path(p), &wanted));
        self.recent.len() != before
    }

    /// Empty the recent files.
    pub fn clear_recent(&mut self) {
        self.recent.clear();
    }

    /// Remove every recent file that no longer exists; returns how many went.
    pub fn forget_missing_recent(&mut self, platform: &dyn Platform) -> usize {
        let before = self.recent.len();
        self.recent.retain(|p| platform.file_stamp(p).is_some());
        before - self.recent.len()
    }

    /// Restore the recent files from the session (deduplicated, capped), keeping the first
    /// (most recent) spelling of a file listed twice. Each path is canonicalised once, since
    /// on the native shell that is a file-system call.
    pub(crate) fn set_recent(&mut self, platform: &dyn Platform, paths: Vec<PathBuf>) {
        self.recent.clear();
        let mut seen: Vec<PathBuf> = Vec::new();
        for path in paths {
            if self.recent.len() == RECENT_LIMIT {
                break;
            }
            let canonical = platform.canonical_path(&path);
            if seen.iter().any(|s| same_file_path(s, &canonical)) {
                continue;
            }
            seen.push(canonical);
            self.recent.push(path);
        }
    }

    /// Remember a tab that is being closed, for [`Workspace::reopen_closed`].
    pub(crate) fn note_closed(&mut self, doc: &Document) {
        if let Some(path) = doc.path() {
            self.closed.push(path.to_path_buf());
            if self.closed.len() > CLOSED_LIMIT {
                self.closed.remove(0);
            }
        }
    }

    /// Whether a closed tab can be reopened.
    pub fn has_closed_tabs(&self) -> bool {
        !self.closed.is_empty()
    }

    /// Reopen the most recently closed tab (Ctrl+Shift+T): the file of the last tab closed,
    /// skipping files that are already open again. `Ok(None)` when there is nothing to reopen;
    /// a file that cannot be opened any more is dropped and reported.
    pub fn reopen_closed(
        &mut self,
        platform: &dyn Platform,
    ) -> Result<Option<PathBuf>, OpenFailure> {
        while let Some(path) = self.closed.pop() {
            if self.find(platform, &path).is_some() {
                continue;
            }
            let failures = self.open_paths(platform, std::slice::from_ref(&path));
            return match failures.into_iter().next() {
                Some(failure) => Err(failure),
                None => Ok(Some(path)),
            };
        }
        Ok(None)
    }
}

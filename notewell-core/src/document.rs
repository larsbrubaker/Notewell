//! One open document: its file, its text buffer, and how to write it back without damage.
//!
//! The text lives in an `Rc<RefCell<TextEditState>>`, the buffer `agg_gui::TextArea` edits
//! (step B binds it with `TextArea::with_edit_state`), so the document and the editor share it
//! without copying, and beside it a `TextAreaHistory` (`with_history`) with the editor's undo
//! steps and scroll position, so both survive a tab switch. Alongside them the document keeps what saving needs (CLAUDE.md, "Never lose
//! or rewrite a user's file"):
//!
//! - the encoding and line ending detected by `encoding::decode`, so an unedited save writes
//!   the same bytes;
//! - for a file with mixed line endings, the original bytes, written back unchanged while the
//!   text still equals what was loaded (an edited save normalises to the majority ending);
//! - a read-only flag and reason for bytes that did not decode (or a file that could not be
//!   read), which refuses every save to the original file; save-as to a *different* file is
//!   allowed and writes UTF-8 without a BOM, after which the document is an ordinary one;
//! - the [`Fingerprint`] of the bytes last loaded or saved, which the session stores beside
//!   unsaved text so a restore can tell whether the file changed underneath it.
//!
//! - the [`FileStamp`] of the file as of that load or save, and where the document stands
//!   with the file on disk ([`DiskState`]), which the disk watcher (`disk_watch.rs`) keeps up
//!   to date. A plain save over a change the user has not resolved is refused with
//!   [`SaveError::ChangedOnDisk`], so the UI can ask before overwriting; so is a save over a
//!   change the watcher has not seen yet, since every save looks at the file first.
//!
//! Dirtiness compares the buffer with the last saved text, cached by the buffer's content
//! epoch (agg-gui bumps it on every edit) so the per-frame check is cheap.

use std::cell::{Cell, RefCell};
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use agg_gui::{TextAreaHistory, TextEditState};

use crate::encoding::{self, LineEnding, TextEncoding};
use crate::fingerprint::Fingerprint;
use crate::language::Language;
use crate::platform::{same_file_path, FileStamp, Platform};

/// How a Markdown document is shown.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum MarkdownView {
    /// The rendered (WYSIWYG) view.
    #[default]
    Rendered,
    /// The highlighted source.
    Source,
    /// Source and rendered side by side.
    Split,
}

/// Where an open document stands with its file on disk (see `disk_watch.rs`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DiskState {
    /// The file is the one the text was loaded from or saved to, or the user chose to keep
    /// their version over a change ("Keep mine").
    #[default]
    InSync,
    /// The file changed on disk while the document had unsaved edits, and the user has not
    /// chosen yet: the banner asks Reload or Keep mine, and a plain save asks first.
    Changed,
    /// The file was deleted on disk, and the user has not chosen yet: the banner asks Keep
    /// open or Close.
    Deleted,
    /// The file is gone and the user kept the tab open: no banner, the tab shows the file is
    /// missing, and saving recreates it.
    DeletedKept,
}

impl DiskState {
    /// The file is not on disk (whether or not the user has answered).
    pub fn is_missing(self) -> bool {
        matches!(self, DiskState::Deleted | DiskState::DeletedKept)
    }

    /// The banner shows: something happened on disk the user has not answered yet.
    pub fn needs_answer(self) -> bool {
        matches!(self, DiskState::Changed | DiskState::Deleted)
    }
}

/// Why a save did not happen.
#[derive(Debug)]
pub enum SaveError {
    /// The document is read-only (its bytes did not decode); the reason is attached.
    ReadOnly(String),
    /// The document has never been saved, so there is no path; use save-as.
    NoPath,
    /// Save-as chose a file that another tab has open with unsaved changes (its path).
    OpenInAnotherTab(PathBuf),
    /// The file changed on disk since the document was loaded or saved, and the user has not
    /// said whether to keep their version: ask before overwriting.
    ChangedOnDisk,
    /// The platform failed to write.
    Io(io::Error),
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SaveError::ReadOnly(reason) => write!(f, "cannot save: {reason}"),
            SaveError::NoPath => write!(f, "the document has no file name yet"),
            SaveError::OpenInAnotherTab(path) => write!(
                f,
                "{} is open in another tab with unsaved changes; save or close that tab first",
                path.display()
            ),
            SaveError::ChangedOnDisk => {
                write!(f, "the file changed on disk since you opened it")
            }
            SaveError::Io(err) => write!(f, "could not write the file: {err}"),
        }
    }
}

impl std::error::Error for SaveError {}

impl From<io::Error> for SaveError {
    fn from(err: io::Error) -> SaveError {
        SaveError::Io(err)
    }
}

/// The next [`Document::id`]: ids count up for the life of the process and are never reused.
static NEXT_DOCUMENT_ID: AtomicU64 = AtomicU64::new(1);

/// One open document (a tab).
pub struct Document {
    /// Identity while open (see [`id`](Self::id)).
    id: u64,
    path: Option<PathBuf>,
    name: String,
    edit: Rc<RefCell<TextEditState>>,
    /// The editor's undo steps and scroll position, bound to `edit`.
    history: TextAreaHistory,
    saved_text: String,
    encoding: TextEncoding,
    line_ending: LineEnding,
    mixed_endings: bool,
    /// The bytes as loaded, kept only for mixed-ending files (see the module header).
    original_bytes: Option<Vec<u8>>,
    read_only: bool,
    read_only_reason: Option<String>,
    /// The fingerprint of the bytes last read from or written to `path`.
    base: Option<Fingerprint>,
    /// The file's stamp as of the last load, save or confirmed look (`None`: no file there).
    disk_stamp: Option<FileStamp>,
    /// Where the document stands with the file on disk.
    disk: DiskState,
    /// The stamp of a change on disk already asked about (`Changed`) or dismissed without
    /// taking it (the banner's Dismiss): the watcher does not ask about it again, while
    /// `disk_stamp` and the base stay those of the text shown, so a later save still sees the
    /// file differs and asks before overwriting.
    seen_stamp: Option<FileStamp>,
    /// Bumped by every reload from disk.
    reloads: u64,
    /// Bumped by every write to the text that does not come from the rendered Markdown view
    /// (a reload, Replace, Replace All, [`set_text`](Self::set_text)), so that view, which
    /// holds its own copy of the text, rebuilds instead of showing (and writing back) stale
    /// text.
    outside_edits: u64,
    language: Language,
    /// Set when something other than the text needs saving: a changed line ending or
    /// encoding, or unsaved text restored for a file that no longer exists.
    format_changed: bool,
    /// `(epoch, dirty)` of the last text comparison.
    dirty_cache: Cell<Option<(u64, bool)>>,
    /// How a Markdown document is shown.
    pub markdown_view: MarkdownView,
    /// A preview tab: replaced by the next preview open; editing or pinning clears it.
    pub preview: bool,
}

impl Document {
    /// Open the file at `path`, detecting encoding and line endings. A file with no line breaks
    /// takes the platform's default ending for new lines.
    pub fn open(platform: &dyn Platform, path: &Path) -> io::Result<Document> {
        Document::open_with_default_ending(platform, path, LineEnding::platform_default())
    }

    /// [`open`](Self::open) with an explicit default ending (deterministic tests).
    pub fn open_with_default_ending(
        platform: &dyn Platform,
        path: &Path,
        default_ending: LineEnding,
    ) -> io::Result<Document> {
        // The stamp first: a write between the look and the read shows up as a changed stamp
        // at the next check, which then reads the file again.
        let stamp = platform.file_stamp(path);
        let bytes = platform.read_file(path)?;
        let mut doc = Document::from_bytes(path.to_path_buf(), bytes, default_ending);
        doc.disk_stamp = stamp;
        Ok(doc)
    }

    /// A document for `path` with the file's `bytes` already read.
    pub fn from_bytes(path: PathBuf, bytes: Vec<u8>, default_ending: LineEnding) -> Document {
        let decoded = encoding::decode(&bytes, default_ending);
        let language = Language::from_path(&path);
        let name = file_name_of(&path);
        let mut doc = Document::blank(Some(path), name, decoded.text, language);
        doc.base = Some(Fingerprint::of(&bytes));
        doc.encoding = decoded.encoding;
        doc.line_ending = decoded.line_ending;
        doc.mixed_endings = decoded.mixed_endings;
        doc.original_bytes = decoded.mixed_endings.then_some(bytes);
        doc.read_only = decoded.read_only;
        doc.read_only_reason = decoded.read_only_reason;
        doc
    }

    /// A new empty document called `Untitled-{n}`.
    pub fn new_untitled(n: u32) -> Document {
        Document::new_untitled_with_ending(n, LineEnding::platform_default())
    }

    /// [`new_untitled`](Self::new_untitled) whose new lines are saved with `ending`.
    pub fn new_untitled_with_ending(n: u32, ending: LineEnding) -> Document {
        let mut doc = Document::blank(
            None,
            format!("Untitled-{n}"),
            String::new(),
            Language::Plain,
        );
        doc.line_ending = ending;
        doc
    }

    /// A document whose file is missing but whose unsaved text survives (session restore):
    /// it keeps its path (or untitled name) and is dirty until saved.
    pub fn with_unsaved_text(
        path: Option<PathBuf>,
        untitled_name: &str,
        text: String,
        encoding: TextEncoding,
        line_ending: LineEnding,
    ) -> Document {
        let name = path
            .as_deref()
            .map_or_else(|| untitled_name.to_owned(), file_name_of);
        let language = path.as_deref().map_or(Language::Plain, Language::from_path);
        let missing_file = path.is_some();
        let mut doc = Document::blank(path, name, String::new(), language);
        doc.encoding = encoding;
        doc.line_ending = line_ending;
        doc.format_changed = missing_file;
        doc.set_text(text);
        doc
    }

    /// A document for a file that exists but could not be read (`error` says why, for the
    /// status bar). It keeps its path so the session remembers it, and is read-only so no
    /// save can overwrite a file Notewell has not seen. `unsaved` is text edited in an earlier
    /// run (the document is then dirty, and save-as to another file keeps it); `None` gives
    /// an empty, clean document.
    pub fn unreadable(
        path: PathBuf,
        error: &io::Error,
        unsaved: Option<String>,
        encoding: TextEncoding,
        line_ending: LineEnding,
    ) -> Document {
        let reason = format!("Could not read the file ({error}); opened read-only");
        let mut doc = match unsaved {
            Some(text) => Document::with_unsaved_text(Some(path), "", text, encoding, line_ending),
            None => {
                let name = file_name_of(&path);
                let language = Language::from_path(&path);
                let mut doc = Document::blank(Some(path), name, String::new(), language);
                doc.encoding = encoding;
                doc.line_ending = line_ending;
                doc
            }
        };
        doc.read_only = true;
        doc.read_only_reason = Some(reason);
        doc
    }

    fn blank(path: Option<PathBuf>, name: String, text: String, language: Language) -> Document {
        let edit = TextEditState {
            text: text.clone(),
            cursor: 0,
            anchor: 0,
            epoch: 0,
        };
        let edit = Rc::new(RefCell::new(edit));
        Document {
            id: NEXT_DOCUMENT_ID.fetch_add(1, Ordering::Relaxed),
            path,
            name,
            history: TextAreaHistory::new(Rc::clone(&edit)),
            edit,
            saved_text: text,
            encoding: TextEncoding::Utf8,
            line_ending: LineEnding::platform_default(),
            mixed_endings: false,
            original_bytes: None,
            read_only: false,
            read_only_reason: None,
            base: None,
            disk_stamp: None,
            disk: DiskState::InSync,
            seen_stamp: None,
            reloads: 0,
            outside_edits: 0,
            language,
            format_changed: false,
            dirty_cache: Cell::new(None),
            markdown_view: MarkdownView::default(),
            preview: false,
        }
    }

    /// This document's identity: unique among every document made in this process, so it
    /// survives the tab moving and is never handed to another document after this one closes.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// The file this document saves to (`None` until an untitled document is saved).
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// The file name, or `Untitled-n`.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The shared editing buffer (for `TextArea::with_edit_state`).
    pub fn edit_state(&self) -> Rc<RefCell<TextEditState>> {
        Rc::clone(&self.edit)
    }

    /// The editor's undo history and scroll position (for `TextArea::with_history`).
    pub fn history(&self) -> TextAreaHistory {
        self.history.clone()
    }

    /// A copy of the current text.
    pub fn text(&self) -> String {
        self.edit.borrow().text.clone()
    }

    /// Replace the whole text (caret to the start), bumping the buffer's epoch. Counts as an
    /// outside edit ([`outside_edit_count`](Self::outside_edit_count)).
    pub fn set_text(&mut self, text: String) {
        self.replace_text(text);
        self.note_outside_edit();
    }

    /// [`set_text`](Self::set_text) for the rendered Markdown view writing back an edit made
    /// in it: the view already shows this text, so it does not count as an outside edit.
    /// Refused while the document is read-only (that view never edits one, `editor.rs`).
    pub fn set_text_from_rendered_view(&mut self, text: String) {
        if self.read_only {
            return;
        }
        self.replace_text(text);
    }

    fn replace_text(&mut self, text: String) {
        let mut st = self.edit.borrow_mut();
        st.text = text;
        st.cursor = 0;
        st.anchor = 0;
        st.note_text_change();
    }

    /// How many times the text was written from outside the rendered Markdown view (see
    /// the field); part of that view's rebuild key.
    pub fn outside_edit_count(&self) -> u64 {
        self.outside_edits
    }

    /// Record a write to the shared buffer made directly (not through
    /// [`set_text`](Self::set_text)) by something other than the rendered Markdown view.
    pub fn note_outside_edit(&mut self) {
        self.outside_edits = self.outside_edits.wrapping_add(1);
    }

    /// Move the caret (and collapse the selection) to byte `offset`, clamped to the text and
    /// to a char boundary.
    pub fn set_cursor(&mut self, offset: usize) {
        let mut st = self.edit.borrow_mut();
        let mut at = offset.min(st.text.len());
        while !st.text.is_char_boundary(at) {
            at -= 1;
        }
        st.cursor = at;
        st.anchor = at;
    }

    /// The caret's byte offset.
    pub fn cursor(&self) -> usize {
        self.edit.borrow().cursor
    }

    pub fn encoding(&self) -> TextEncoding {
        self.encoding
    }

    pub fn line_ending(&self) -> LineEnding {
        self.line_ending
    }

    /// True when the file was loaded with mixed line endings (and not normalised since).
    pub fn has_mixed_endings(&self) -> bool {
        self.mixed_endings
    }

    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Why the document is read-only, for the status bar.
    pub fn read_only_reason(&self) -> Option<&str> {
        self.read_only_reason.as_deref()
    }

    /// The fingerprint of the bytes last read from or written to the document's file (`None`
    /// for untitled documents and for text restored without one).
    pub fn base_fingerprint(&self) -> Option<Fingerprint> {
        self.base
    }

    /// Record which file bytes the document's text is based on (session restore).
    pub(crate) fn set_base_fingerprint(&mut self, base: Option<Fingerprint>) {
        self.base = base;
    }

    pub fn language(&self) -> Language {
        self.language
    }

    /// Where the document stands with its file on disk.
    pub fn disk_state(&self) -> DiskState {
        self.disk
    }

    pub(crate) fn set_disk_state(&mut self, state: DiskState) {
        self.disk = state;
    }

    /// The file's stamp as of the last load, save or check (`None`: no file there).
    pub fn disk_stamp(&self) -> Option<FileStamp> {
        self.disk_stamp
    }

    pub(crate) fn set_disk_stamp(&mut self, stamp: Option<FileStamp>) {
        self.disk_stamp = stamp;
        self.seen_stamp = None;
    }

    /// The stamp of a change on disk already asked about or dismissed (see the field).
    pub fn seen_stamp(&self) -> Option<FileStamp> {
        self.seen_stamp
    }

    /// The file changed on disk (now as of `stamp`) and the user is to be asked: the document
    /// is [`DiskState::Changed`], its own stamp and base untouched.
    pub(crate) fn note_change(&mut self, stamp: Option<FileStamp>) {
        self.seen_stamp = stamp;
        self.disk = DiskState::Changed;
    }

    /// "Dismiss" over a change on disk: the document keeps its text, stays as clean or dirty
    /// as it is, and the change (the file as of `stamp`) counts as seen, so only a further
    /// change asks again. Its base and stamp are left alone, so a save still notices the file
    /// differs ([`check_own_file`](Self::check_own_file)).
    pub(crate) fn dismiss_change(&mut self, stamp: Option<FileStamp>) {
        self.seen_stamp = stamp;
        self.disk = DiskState::InSync;
    }

    /// How many times the document was reloaded from disk.
    pub fn reload_count(&self) -> u64 {
        self.reloads
    }

    /// Replace the document with the file's new `bytes` (a reload from disk), the way opening
    /// reads them: encoding, line endings and read-only state are detected afresh, unsaved
    /// edits and their undo steps are dropped, and the document is clean and in sync. The edit
    /// buffer stays the same one (so the editor showing it keeps its scroll position), with the
    /// caret and selection clamped into the new text. The language, Markdown view and preview
    /// mark are kept.
    pub fn reload_from_bytes(
        &mut self,
        bytes: Vec<u8>,
        stamp: Option<FileStamp>,
        default_ending: LineEnding,
    ) {
        let Some(path) = self.path.clone() else {
            return;
        };
        let fresh = Document::from_bytes(path, bytes, default_ending);
        {
            let mut st = self.edit.borrow_mut();
            let (cursor, anchor) = (st.cursor, st.anchor);
            st.text = fresh.saved_text.clone();
            st.cursor = clamp_to_char(&st.text, cursor);
            st.anchor = clamp_to_char(&st.text, anchor);
            st.note_text_change();
        }
        // Undo must not lead back into the text the reload replaced.
        self.history.clear();
        self.saved_text = fresh.saved_text;
        self.encoding = fresh.encoding;
        self.line_ending = fresh.line_ending;
        self.mixed_endings = fresh.mixed_endings;
        self.original_bytes = fresh.original_bytes;
        self.read_only = fresh.read_only;
        self.read_only_reason = fresh.read_only_reason;
        self.base = fresh.base;
        self.disk_stamp = stamp;
        self.seen_stamp = None;
        self.disk = DiskState::InSync;
        self.format_changed = false;
        self.dirty_cache.set(None);
        self.reloads = self.reloads.wrapping_add(1);
        self.note_outside_edit();
    }

    /// "Keep mine" over a change on disk: the document's text is now what the file should
    /// hold, so it is based on the file as it is (`disk`, its fingerprint and stamp) and needs
    /// saving even if its text matches what was loaded.
    pub(crate) fn keep_mine(&mut self, disk: Option<Fingerprint>, stamp: Option<FileStamp>) {
        if disk.is_some() {
            self.base = disk;
        }
        self.disk_stamp = stamp;
        self.seen_stamp = None;
        self.disk = DiskState::InSync;
        self.format_changed = true;
    }

    /// "Keep open" for a file deleted on disk: the tab stays, needing a save (which recreates
    /// the file), and shows the file is missing.
    pub(crate) fn keep_open(&mut self) {
        self.disk = DiskState::DeletedKept;
        self.format_changed = true;
    }

    /// Override the detected language (status-bar language menu).
    pub fn set_language(&mut self, language: Language) {
        self.language = language;
    }

    /// True for a document never saved to a file.
    pub fn is_untitled(&self) -> bool {
        self.path.is_none()
    }

    /// True when saving would change the file: the text differs from the last save, or the
    /// line ending or encoding was changed.
    pub fn is_dirty(&self) -> bool {
        if self.format_changed {
            return true;
        }
        let st = self.edit.borrow();
        if let Some((epoch, dirty)) = self.dirty_cache.get() {
            if epoch == st.epoch {
                return dirty;
            }
        }
        let dirty = st.text != self.saved_text;
        self.dirty_cache.set(Some((st.epoch, dirty)));
        dirty
    }

    /// Change the line ending used on save. Marks the document dirty and drops the
    /// mixed-ending original bytes: the user asked for a uniform file.
    pub fn set_line_ending(&mut self, ending: LineEnding) {
        if ending != self.line_ending || self.mixed_endings {
            self.line_ending = ending;
            self.mixed_endings = false;
            self.original_bytes = None;
            self.format_changed = true;
        }
    }

    /// Change the encoding used on save (marks the document dirty).
    pub fn set_encoding(&mut self, encoding: TextEncoding) {
        if encoding != self.encoding {
            self.encoding = encoding;
            self.original_bytes = None;
            self.mixed_endings = false;
            self.format_changed = true;
        }
    }

    /// The bytes a save would write now.
    pub fn bytes_to_save(&self) -> Vec<u8> {
        let st = self.edit.borrow();
        match &self.original_bytes {
            Some(original) if st.text == self.saved_text && !self.format_changed => {
                original.clone()
            }
            _ => encoding::encode(&st.text, self.encoding, self.line_ending),
        }
    }

    /// Save to the document's own file.
    ///
    /// Refused with [`SaveError::ChangedOnDisk`] while a change on disk is unanswered
    /// ([`DiskState::Changed`]), and when the file changed since the last look even though
    /// the disk watcher has not polled yet ([`check_own_file`](Self::check_own_file)); a
    /// deleted file is simply recreated.
    pub fn save(&mut self, platform: &dyn Platform) -> Result<(), SaveError> {
        let path = self.path.clone().ok_or(SaveError::NoPath)?;
        self.check_own_file(platform, &path)?;
        self.write_to(platform, &path)
    }

    /// Before writing over the document's own file: refuse while a change on disk is
    /// unanswered, and look at the file now rather than trusting the last poll, so another
    /// program's write in the seconds since is never overwritten unasked. A different stamp is
    /// only a hint, confirmed by comparing the bytes' fingerprint with the base (a touch is not
    /// a change). A real change marks the document [`DiskState::Changed`] and refuses; a file
    /// that is gone is recreated, as a save over a deleted file always is; a file that cannot be
    /// read now is left to the write, which reports the failure if it is locked.
    fn check_own_file(&mut self, platform: &dyn Platform, path: &Path) -> Result<(), SaveError> {
        if self.disk == DiskState::Changed {
            return Err(SaveError::ChangedOnDisk);
        }
        if self.read_only {
            // Refused by the write anyway; no need to read the file.
            return Ok(());
        }
        let stamp = platform.file_stamp(path);
        if stamp == self.disk_stamp {
            return Ok(());
        }
        match platform.read_file(path) {
            Ok(bytes) if self.base == Some(Fingerprint::of(&bytes)) => {
                self.disk_stamp = stamp;
                Ok(())
            }
            Ok(_) => {
                self.note_change(stamp);
                Err(SaveError::ChangedOnDisk)
            }
            Err(_) => Ok(()),
        }
    }

    /// Save to `path` and make it the document's file (the name and language follow it).
    ///
    /// A read-only document may be saved to a file other than its own: the (lossy) text is
    /// written as UTF-8 without a BOM with the document's line ending, and the document then
    /// becomes an ordinary UTF-8 document of the new file. Its own file stays refused.
    pub fn save_as(&mut self, platform: &dyn Platform, path: &Path) -> Result<(), SaveError> {
        let own_file = self.path.as_deref().is_some_and(|own| {
            same_file_path(
                &platform.canonical_path(own),
                &platform.canonical_path(path),
            )
        });
        if own_file {
            if let Some(own) = self.path.clone() {
                self.check_own_file(platform, &own)?;
            }
        }
        if self.read_only {
            if own_file {
                return Err(self.read_only_error());
            }
            let text = self.text();
            let bytes = encoding::encode(&text, TextEncoding::Utf8, self.line_ending);
            platform.write_file(path, &bytes)?;
            self.read_only = false;
            self.read_only_reason = None;
            self.encoding = TextEncoding::Utf8;
            self.original_bytes = None;
            self.mixed_endings = false;
            self.saved_text = text;
            self.format_changed = false;
            self.dirty_cache.set(None);
            self.base = Some(Fingerprint::of(&bytes));
            self.disk_stamp = platform.file_stamp(path);
            self.seen_stamp = None;
            self.disk = DiskState::InSync;
        } else {
            self.write_to(platform, path)?;
        }
        self.path = Some(path.to_path_buf());
        self.name = file_name_of(path);
        self.language = Language::from_path(path);
        Ok(())
    }

    fn write_to(&mut self, platform: &dyn Platform, path: &Path) -> Result<(), SaveError> {
        if self.read_only {
            return Err(self.read_only_error());
        }
        let bytes = self.bytes_to_save();
        platform.write_file(path, &bytes)?;
        self.base = Some(Fingerprint::of(&bytes));
        // Our own write: remember the file as it is now, so the watcher does not take it for
        // someone else's change.
        self.disk_stamp = platform.file_stamp(path);
        self.seen_stamp = None;
        self.disk = DiskState::InSync;
        let text = self.text();
        if text != self.saved_text || self.format_changed {
            // The file now holds the encoded text: uniform endings, no original to keep.
            self.original_bytes = None;
            self.mixed_endings = false;
        }
        self.saved_text = text;
        self.format_changed = false;
        self.dirty_cache.set(None);
        Ok(())
    }

    fn read_only_error(&self) -> SaveError {
        let reason = self
            .read_only_reason
            .clone()
            .unwrap_or_else(|| "the document is read-only".to_owned());
        SaveError::ReadOnly(reason)
    }

    /// The caret's 1-based line and column; the column counts chars, not bytes.
    pub fn cursor_line_col(&self) -> (usize, usize) {
        let st = self.edit.borrow();
        let mut at = st.cursor.min(st.text.len());
        while !st.text.is_char_boundary(at) {
            at -= 1;
        }
        let before = &st.text[..at];
        let line = before.matches('\n').count() + 1;
        let line_start = before.rfind('\n').map_or(0, |p| p + 1);
        let col = before[line_start..].chars().count() + 1;
        (line, col)
    }
}

/// `offset` clamped to `text` and moved back to a char boundary.
fn clamp_to_char(text: &str, offset: usize) -> usize {
    let mut at = offset.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// The last component of `path`, or the whole path when it has none.
fn file_name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::MemoryPlatform;

    #[test]
    fn cursor_line_col_counts_chars() {
        let mut doc = Document::new_untitled(1);
        doc.set_text("ab\nçé🙂x".to_owned());
        doc.set_cursor("ab\nçé🙂".len());
        assert_eq!(doc.cursor_line_col(), (2, 4));
        doc.set_cursor(0);
        assert_eq!(doc.cursor_line_col(), (1, 1));
    }

    #[test]
    fn dirty_follows_text_and_line_ending() {
        let p = MemoryPlatform::new().with_file("/d/a.txt", "one\n");
        let mut doc = Document::open_with_default_ending(&p, Path::new("/d/a.txt"), LineEnding::Lf)
            .expect("open");
        assert!(!doc.is_dirty());
        doc.set_text("two\n".to_owned());
        assert!(doc.is_dirty());
        doc.set_text("one\n".to_owned());
        assert!(!doc.is_dirty());
        doc.set_line_ending(LineEnding::CrLf);
        assert!(doc.is_dirty());
        doc.save(&p).expect("save");
        assert!(!doc.is_dirty());
        assert_eq!(p.file("/d/a.txt").expect("file"), b"one\r\n");
    }

    #[test]
    fn untitled_needs_a_path() {
        let p = MemoryPlatform::new();
        let mut doc = Document::new_untitled(3);
        assert_eq!(doc.name(), "Untitled-3");
        assert!(matches!(doc.save(&p), Err(SaveError::NoPath)));
    }
}

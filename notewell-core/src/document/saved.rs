//! Whether a [`Document`] needs saving, without a copy of the text it was loaded or saved with.
//! Split out of `document.rs` (800-line cap); the fields it reads live there.
//!
//! The document keeps the saved text's [`Fingerprint`] (its length and hash, taken in the pass
//! that loaded or wrote it, `encoding/load.rs` and `encoding/stream.rs`) and the revisions of
//! the editor's undo history (`TextAreaHistory::revision`) known to hold that text. Undo and
//! redo bring a revision back with its text, so undoing back to the save shows the document
//! clean again, and a frame or a keystroke never compares or hashes the whole text:
//!
//! - a revision known to be the saved text: clean;
//! - a text of another length: dirty;
//! - any other revision: dirty, even when the text happens to match again (a letter typed and
//!   deleted), as other editors mark it;
//! - no revision (text written from outside the editor that the history has not recorded yet,
//!   such as the rendered Markdown view writing back, or an input method's composition): the
//!   text is fingerprinted and compared, once per content epoch;
//! - another revision, when the text was saved while the history had no revision for it (the
//!   rendered view's write-back saved before the history recorded it): the history's revision
//!   for that text comes only later, when it catches up, and may first be seen only when undo
//!   brings it back, so until the next load or save a revision of the saved length is
//!   fingerprinted and compared, once per revision, and a match is remembered as saved text.
//!
//! The document's own whole-text writes ([`Document::set_text`], restored session text) cost a
//! pass over the text anyway; when one leaves text of the saved length it is fingerprinted
//! then, and a match remembers its revision as saved text too, so writing the saved text back
//! leaves the document clean.
//!
//! A save passes over the whole text anyway, so it asks more exactly
//! ([`Document::text_equals_saved`]): a revision not known to be the saved text, of the saved
//! length, is fingerprinted and compared, so a mixed-ending file typed into and back is written
//! back byte for byte rather than normalised.

use std::cell::RefCell;

use super::Document;
use crate::fingerprint::Fingerprint;

/// What a cached answer of [`Document::text_is_saved`] depended on: the buffer's content epoch
/// and the history's revision.
pub(super) type CheckKey = (u64, Option<u64>);

/// Revisions [`SavedText`] remembers at most (the oldest go first).
const MAX_REVISIONS: usize = 8;

/// The text a document was last loaded or saved with (see the module header).
#[derive(Clone, Debug)]
pub(super) struct SavedText {
    /// Its fingerprint.
    fingerprint: Fingerprint,
    /// Revisions of the document's history whose text it is, newest last. Found ones are
    /// added by a check (`&self`), hence the cell.
    revisions: RefCell<Vec<u64>>,
    /// Saved while the history had no revision for the text (see the module header).
    unrecorded: bool,
}

impl SavedText {
    /// The saved text has `fingerprint` and is the history's text at `revision`, if any.
    pub(super) fn new(fingerprint: Fingerprint, revision: Option<u64>) -> SavedText {
        SavedText {
            fingerprint,
            revisions: RefCell::new(revision.into_iter().collect()),
            unrecorded: revision.is_none(),
        }
    }

    fn holds(&self, revision: u64) -> bool {
        self.revisions.borrow().contains(&revision)
    }

    /// `revision` holds the saved text.
    fn remember(&self, revision: u64) {
        let mut revisions = self.revisions.borrow_mut();
        if revisions.contains(&revision) {
            return;
        }
        if revisions.len() == MAX_REVISIONS {
            revisions.remove(0);
        }
        revisions.push(revision);
    }
}

impl Document {
    /// True when saving would change the file: the text differs from the last save (see the
    /// module header), or the line ending or encoding was changed.
    pub fn is_dirty(&self) -> bool {
        self.format_changed || !self.text_is_saved()
    }

    /// Whether the text is the text last loaded or saved (see the module header), kept until
    /// the buffer's content epoch or the history's revision moves.
    pub(super) fn text_is_saved(&self) -> bool {
        let revision = self.history.revision();
        let st = self.edit.borrow();
        let key = (st.epoch, revision);
        if let Some((cached, same)) = self.dirty_cache.get() {
            if cached == key {
                return same;
            }
        }
        let same = match revision {
            Some(r) if self.saved.holds(r) => true,
            _ if st.text.len() as u64 != self.saved.fingerprint.len => false,
            Some(_) if !self.saved.unrecorded => false,
            Some(r) => {
                let same = Fingerprint::of(st.text.as_bytes()) == self.saved.fingerprint;
                if same {
                    self.saved.remember(r);
                }
                same
            }
            None => Fingerprint::of(st.text.as_bytes()) == self.saved.fingerprint,
        };
        self.dirty_cache.set(Some((key, same)));
        same
    }

    /// Whether the text is the text last loaded or saved, for a save, which passes over the
    /// text anyway: [`text_is_saved`](Self::text_is_saved), or, when that says no for a text
    /// of the saved length (another revision of the same text, as a letter typed and deleted
    /// again), the text's fingerprint compared with the saved one. A mixed-ending file whose
    /// text is back to what was loaded is then written back byte for byte, not normalised.
    pub(super) fn text_equals_saved(&self) -> bool {
        if self.text_is_saved() {
            return true;
        }
        let st = self.edit.borrow();
        st.text.len() as u64 == self.saved.fingerprint.len
            && Fingerprint::of(st.text.as_bytes()) == self.saved.fingerprint
    }

    /// The fingerprint of the text last loaded or saved.
    pub(super) fn saved_text_fingerprint(&self) -> Fingerprint {
        self.saved.fingerprint
    }

    /// The text now is the saved text, whose fingerprint is `text_fingerprint` (a load or a
    /// save, which took it in its pass over the text).
    pub(super) fn mark_text_saved(&mut self, text_fingerprint: Fingerprint) {
        self.saved = SavedText::new(text_fingerprint, self.history.revision());
        self.dirty_cache.set(None);
    }

    /// After the document wrote the whole text itself: when the text is the saved text, its
    /// revision is remembered as one that is (see the module header).
    pub(super) fn note_whole_text_written(&mut self) {
        let Some(revision) = self.history.revision() else {
            return;
        };
        let same = {
            let st = self.edit.borrow();
            st.text.len() as u64 == self.saved.fingerprint.len
                && Fingerprint::of(st.text.as_bytes()) == self.saved.fingerprint
        };
        if same {
            self.saved.remember(revision);
            self.dirty_cache.set(None);
        }
    }
}

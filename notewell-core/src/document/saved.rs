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
//!   text is fingerprinted and compared, once per content epoch.
//!
//! The document's own whole-text writes ([`Document::set_text`], restored session text) cost a
//! pass over the text anyway; when one leaves text of the saved length it is fingerprinted
//! then, and a match remembers its revision as saved text too, so writing the saved text back
//! leaves the document clean.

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
    /// Revisions of the document's history whose text it is, newest last.
    revisions: Vec<u64>,
}

impl SavedText {
    /// The saved text has `fingerprint` and is the history's text at `revision`, if any.
    pub(super) fn new(fingerprint: Fingerprint, revision: Option<u64>) -> SavedText {
        SavedText {
            fingerprint,
            revisions: revision.into_iter().collect(),
        }
    }

    fn remember(&mut self, revision: u64) {
        if self.revisions.contains(&revision) {
            return;
        }
        if self.revisions.len() == MAX_REVISIONS {
            self.revisions.remove(0);
        }
        self.revisions.push(revision);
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
            Some(r) if self.saved.revisions.contains(&r) => true,
            _ if st.text.len() as u64 != self.saved.fingerprint.len => false,
            Some(_) => false,
            None => Fingerprint::of(st.text.as_bytes()) == self.saved.fingerprint,
        };
        self.dirty_cache.set(Some((key, same)));
        same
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

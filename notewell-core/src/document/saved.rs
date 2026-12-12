//! Whether a [`Document`] needs saving, without a copy of the text it was loaded or saved with.
//! Split out of `document.rs` (800-line cap); the fields it reads live there.
//!
//! The document keeps the saved text's [`TextDigest`] (its length and keyed 128-bit hash, taken
//! in the pass that loaded or wrote it, `encoding/load.rs` and `encoding/stream.rs`) and the
//! revisions of the editor's undo history (`TextAreaHistory::revision`) known to hold that
//! text. Undo and redo bring a revision back with its text, so undoing back to the save shows
//! the document clean again, and a frame or a keystroke never compares or hashes the whole
//! text:
//!
//! - a revision known to be the saved text: clean;
//! - a text of another length: dirty;
//! - any other revision: dirty, even when the text happens to match again (a letter typed and
//!   deleted), as other editors mark it;
//! - no revision (text written from outside the editor that the history has not recorded yet,
//!   such as the rendered Markdown view writing back, or an input method's composition): the
//!   text is compared with the saved text (below), once per content epoch;
//! - another revision, when the text was saved while the history had no revision for it (the
//!   rendered view's write-back saved before the history recorded it): the history's revision
//!   for that text comes only later, when it catches up, and may first be seen only when undo
//!   brings it back, so until the next load or save a revision of the saved length is
//!   compared with the saved text, once per revision, and a match is remembered as saved text.
//!
//! The document's own whole-text writes ([`Document::set_text`], restored session text) cost a
//! pass over the text anyway; when one leaves text of the saved length it is compared then,
//! and a match remembers its revision as saved text too, so writing the saved text back
//! leaves the document clean.
//!
//! Comparing with the saved text ([`Document::text_matches_saved`]) is exact for a mixed-ending
//! file, whose original bytes the document keeps and whose saved text is always what they
//! decode to (a save that writes anything else, and a change of line ending or encoding, drop
//! them): the text is compared with them as they decode (`encoding::decodes_to`). Any other
//! document keeps no copy, by design, and compares digests. The digest is keyed per process
//! (`text_digest.rs`), so no text can be made to collide with the saved one, as it could with
//! the stable FNV fingerprint the session stores, which the dirty mark never trusts. A revision
//! is remembered as saved text only after one of these two comparisons.
//!
//! A save of a mixed-ending file passes over the whole text anyway, and writes the file's
//! original bytes back only when the text is exactly what they decode to
//! ([`Document::writes_original_bytes`], `encoding::decodes_to`): never by revision or
//! fingerprint, since writing the old bytes over an edit that only looks the same loses the
//! edit. A mixed-ending file typed into and back is so written back byte for byte rather than
//! normalised. Any other save writes the text encoded, whatever its revision, and asks nothing.

use std::cell::RefCell;

use super::Document;
use crate::encoding;
use crate::text_digest::TextDigest;

/// What a cached answer of [`Document::text_is_saved`] depended on: the buffer's content epoch
/// and the history's revision.
pub(super) type CheckKey = (u64, Option<u64>);

/// Revisions [`SavedText`] remembers at most (the oldest go first).
const MAX_REVISIONS: usize = 8;

/// The text a document was last loaded or saved with (see the module header).
#[derive(Clone, Debug)]
pub(super) struct SavedText {
    /// Its digest.
    digest: TextDigest,
    /// Revisions of the document's history whose text it is, newest last. Found ones are
    /// added by a check (`&self`), hence the cell.
    revisions: RefCell<Vec<u64>>,
    /// Saved while the history had no revision for the text (see the module header).
    unrecorded: bool,
}

impl SavedText {
    /// The saved text has `digest` and is the history's text at `revision`, if any.
    pub(super) fn new(digest: TextDigest, revision: Option<u64>) -> SavedText {
        SavedText {
            digest,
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
            _ if st.text.len() as u64 != self.saved.digest.len => false,
            Some(_) if !self.saved.unrecorded => false,
            Some(r) => {
                let same = self.text_matches_saved(&st.text);
                if same {
                    self.saved.remember(r);
                }
                same
            }
            None => self.text_matches_saved(&st.text),
        };
        self.dirty_cache.set(Some((key, same)));
        same
    }

    /// Whether a save writes the original bytes of a mixed-ending file back unchanged: the
    /// format is as loaded and the text is exactly what those bytes decode to, compared as it
    /// goes without a copy (`encoding::decodes_to`). False, and nothing compared, for a document
    /// with no original bytes, whose save writes the text encoded whatever the answer.
    pub(super) fn writes_original_bytes(&self) -> bool {
        if self.format_changed {
            return false;
        }
        let Some(original) = self.original_bytes.as_deref() else {
            return false;
        };
        encoding::decodes_to(original, &self.edit.borrow().text)
    }

    /// Whether `text` (the buffer's) is the text last loaded or saved, by its bytes: exactly,
    /// against the original bytes when the document keeps them, otherwise by the keyed digest
    /// (see the module header).
    fn text_matches_saved(&self, text: &str) -> bool {
        match self.original_bytes.as_deref() {
            Some(original) => encoding::decodes_to(original, text),
            None => TextDigest::of(text.as_bytes()) == self.saved.digest,
        }
    }

    /// The digest of the text last loaded or saved.
    pub(super) fn saved_text_digest(&self) -> TextDigest {
        self.saved.digest
    }

    /// The text now is the saved text, whose digest is `text_digest` (a load or a save, which
    /// took it in its pass over the text).
    pub(super) fn mark_text_saved(&mut self, text_digest: TextDigest) {
        self.saved = SavedText::new(text_digest, self.history.revision());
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
            st.text.len() as u64 == self.saved.digest.len && self.text_matches_saved(&st.text)
        };
        if same {
            self.saved.remember(revision);
            self.dirty_cache.set(None);
        }
    }
}

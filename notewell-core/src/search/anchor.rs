//! Find Next and Find Previous from a place ([`Search::find_from`], [`Search::find_before`] and
//! their anchored forms), giving exactly the matches [`find_all`](super::find_all) gives, the
//! next or the previous one of them, without walking from the start of a large text.
//!
//! The matches are the leftmost, non-overlapping walk from the start of the text
//! ([`MatchIter`](super::MatchIter)), so a walk started at another place can find other
//! ranges: "aa" in "aaaaa" from byte 1 finds 1..3, which is not one of the walk from 0 (0..2,
//! 2..4), and Replace would then refuse the selection. A walk finds the same matches as the walk
//! from the start once it starts at a *sync place*: a char boundary not strictly inside one of
//! that walk's matches (0, the start or end of a match, a place between matches). From the last
//! place the walk from the start stood at before such a place, it found a match starting at or
//! after it (one starting before it and ending after it would contain it, and one turned down
//! moves the walk on by a character only), so no match starts between the two places, and a
//! search from either finds that match, the leftmost one and, for its start, the same end.
//!
//! A search near the end of a large file looks for a sync place near it, two ways:
//!
//! - the caller's anchor: a function giving a sync place at or before a place, such as the
//!   find bar's count, which keeps the start of every 1024th match (`ui/find_state/count.rs`);
//!   0 without one;
//! - for a plain query, a proof: a literal match spans at most `literal_max_len` bytes, so a
//!   place after the anchor is a sync place when no match of the query starting in those bytes
//!   before it reaches past it (a match of the walk from the start that contains it would be
//!   one; one starting before the anchor ends at or before it), which a search of those bytes
//!   alone shows. A match that does reach past it moves the candidate back to that match's
//!   start, so a run of overlapping matches ("aa" in a run of `a`s) goes back to where the run
//!   starts, or to the anchor.
//!
//! A regex can match any length of text, so for one the anchor is the sync place.

use std::ops::Range;

use super::{next_char_boundary, Search};

/// The first window [`Search::find_before_anchored`] searches, in bytes before the place.
const FIRST_WINDOW: usize = 4096;

impl Search {
    /// The first match of [`find_all`](super::find_all) starting at or after byte `from`.
    pub fn find_from(&self, text: &str, from: usize) -> Option<Range<usize>> {
        self.find_from_anchored(text, from, &|_| 0)
    }

    /// The last match of [`find_all`](super::find_all) starting before byte `before`.
    pub fn find_before(&self, text: &str, before: usize) -> Option<Range<usize>> {
        self.find_before_anchored(text, before, &|_| 0)
    }

    /// [`find_from`](Self::find_from), with `anchor(at)` a sync place at or before `at` (see
    /// the module header) for the walk to start from.
    pub fn find_from_anchored(
        &self,
        text: &str,
        from: usize,
        anchor: &dyn Fn(usize) -> usize,
    ) -> Option<Range<usize>> {
        if from > text.len() {
            return None;
        }
        let mut from = from;
        while !text.is_char_boundary(from) {
            from += 1;
        }
        let start = self.sync_at_or_before(text, from, anchor);
        self.matches_from(text, start).find(|m| m.start >= from)
    }

    /// [`find_before`](Self::find_before), with `anchor` as for
    /// [`find_from_anchored`](Self::find_from_anchored). The walk starts at a sync place in a
    /// window of the text before `before`, each window twice as long as the last, so a match
    /// close before costs little.
    pub fn find_before_anchored(
        &self,
        text: &str,
        before: usize,
        anchor: &dyn Fn(usize) -> usize,
    ) -> Option<Range<usize>> {
        let before = before.min(text.len());
        let mut window = FIRST_WINDOW;
        loop {
            let mut at = before.saturating_sub(window);
            while !text.is_char_boundary(at) {
                at -= 1;
            }
            let start = self.sync_at_or_before(text, at, anchor);
            let last = self
                .matches_from(text, start)
                .take_while(|m| m.start < before)
                .last();
            if last.is_some() || start == 0 {
                return last;
            }
            // The next window starts before this walk did.
            window = 2 * window.max(before - start);
        }
    }

    /// A sync place at or before the char boundary `at`, no earlier than `anchor(at)` (see the
    /// module header).
    fn sync_at_or_before(&self, text: &str, at: usize, anchor: &dyn Fn(usize) -> usize) -> usize {
        let floor = anchor(at).min(at);
        let Some(max_len) = self.literal_max_len else {
            return floor;
        };
        let mut place = at;
        'candidates: while place > floor {
            // Only the bytes a match crossing `place` can span are searched, so a search with
            // no match near does not run on to the end of the text.
            let mut limit = (place + max_len).min(text.len());
            while !text.is_char_boundary(limit) {
                limit += 1;
            }
            let near = &text[..limit];
            let mut from = place.saturating_sub(max_len);
            while !text.is_char_boundary(from) {
                from -= 1;
            }
            let mut from = from.max(floor);
            while let Some(m) = self.re.find_at(near, from) {
                if m.start() >= place {
                    break;
                }
                if m.end() > place {
                    place = m.start();
                    continue 'candidates;
                }
                from = next_char_boundary(text, m.start());
            }
            return place;
        }
        floor
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::SearchOptions;

    fn search(query: &str, regex: bool) -> Search {
        let opts = SearchOptions {
            match_case: true,
            regex,
            ..SearchOptions::default()
        };
        Search::new(query, opts).expect("valid").expect("not empty")
    }

    #[test]
    fn a_plain_query_syncs_where_no_match_crosses() {
        let text = "a".repeat(100_000);
        assert_eq!(
            search("x", false).sync_at_or_before(&text, 99_000, &|_| 0),
            99_000
        );
        // A run of overlapping matches goes back to where the run starts.
        let text = format!("{}{}", "b".repeat(50), "a".repeat(50));
        assert_eq!(search("aa", false).sync_at_or_before(&text, 80, &|_| 0), 50);
        // ... or to the anchor, when that is later.
        assert_eq!(
            search("aa", false).sync_at_or_before(&text, 80, &|_| 60),
            60
        );
    }

    #[test]
    fn a_regex_syncs_at_the_anchor() {
        let text = "a".repeat(1000);
        assert_eq!(search("x", true).sync_at_or_before(&text, 900, &|_| 0), 0);
        assert_eq!(
            search("x", true).sync_at_or_before(&text, 900, &|_| 640),
            640
        );
    }
}

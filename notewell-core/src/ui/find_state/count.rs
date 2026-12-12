//! The find bar's count of the matches ("2 of 5"), made a piece at a time so a large file never
//! stops a frame for it (`ui/find_state.rs`, whose module header says how the bar uses it), and
//! the compiled query the find actions share.
//!
//! A [`Count`] walks the matches in text order from the start of the text, at most
//! [`STEP_MATCHES`] matches or [`STEP_BYTES`] bytes per [`Count::step`], and keeps the start of
//! every [`CHECKPOINT`]th match with its number. The number of the selected match is then found
//! by walking from the checkpoint before it, at most a checkpoint's worth of matches, instead of
//! from the start of the text. The count belongs to one compiled query, document and content
//! epoch ([`CountKey`]); any other starts a new one.
//!
//! The checkpoints and the place the count has walked to are places the walk of the matches
//! from the start passes, so Find next, Find previous and Replace start their walks from them
//! ([`Count::sync_at_or_before`], `search/anchor.rs`), not from the start of the text.

use std::ops::Range;
use std::rc::Rc;

use crate::search::{Search, SearchError, SearchOptions};
use crate::ui::state::DocId;

/// Matches counted at most per step.
pub const STEP_MATCHES: usize = 20_000;

/// Bytes walked past at most per step (a step stops at the first match past them).
pub const STEP_BYTES: usize = 8 << 20;

/// Every this many matches, the count keeps where the match starts.
pub const CHECKPOINT: usize = 1024;

/// A query compiled with its options, kept while neither changes.
pub(super) struct Compiled {
    query: String,
    options: SearchOptions,
    search: Result<Option<Search>, SearchError>,
}

impl Compiled {
    pub(super) fn new(query: &str, options: SearchOptions) -> Compiled {
        Compiled {
            query: query.to_owned(),
            options,
            search: Search::new(query, options),
        }
    }

    /// Whether this is `query` compiled with `options`.
    pub(super) fn is_for(&self, query: &str, options: SearchOptions) -> bool {
        self.query == query && self.options == options
    }

    /// The search, `None` for an empty query, or why the query does not compile.
    pub(super) fn result(&self) -> Result<Option<&Search>, &SearchError> {
        self.search.as_ref().map(Option::as_ref)
    }

    /// The search, when the query is one that can match.
    pub(super) fn search(&self) -> Option<&Search> {
        self.result().ok().flatten()
    }
}

/// What a [`Count`] counts: one compiled query in one document at one content epoch.
pub(super) struct CountKey {
    pub(super) compiled: Rc<Compiled>,
    pub(super) doc: DocId,
    pub(super) epoch: u64,
}

impl CountKey {
    fn same_as(&self, other: &CountKey) -> bool {
        Rc::ptr_eq(&self.compiled, &other.compiled)
            && self.doc == other.doc
            && self.epoch == other.epoch
    }
}

/// The matches counted so far (see the module header).
pub(super) struct Count {
    key: CountKey,
    /// Where the walk goes on from.
    pos: usize,
    counted: usize,
    done: bool,
    /// `(start, number)` of every [`CHECKPOINT`]th match, the first included.
    checkpoints: Vec<(usize, usize)>,
}

impl Count {
    pub(super) fn new(key: CountKey) -> Count {
        Count {
            key,
            pos: 0,
            counted: 0,
            done: false,
            checkpoints: Vec::new(),
        }
    }

    /// Whether this count is for `key`.
    pub(super) fn is_for(&self, key: &CountKey) -> bool {
        self.key.same_as(key)
    }

    pub(super) fn is_done(&self) -> bool {
        self.done
    }

    /// The matches counted so far (all of them once [`is_done`](Self::is_done)).
    pub(super) fn counted(&self) -> usize {
        self.counted
    }

    /// Count the next piece of the matches of `search` in `text` (the text of the key).
    pub(super) fn step(&mut self, search: &Search, text: &str) {
        let start = self.pos;
        let mut matches = search.matches_from(text, start);
        let mut this_step = 0;
        loop {
            let Some(m) = matches.next() else {
                self.done = true;
                break;
            };
            if self.counted.is_multiple_of(CHECKPOINT) {
                self.checkpoints.push((m.start, self.counted));
            }
            self.counted += 1;
            this_step += 1;
            if this_step >= STEP_MATCHES || matches.pos() - start >= STEP_BYTES {
                break;
            }
        }
        self.pos = matches.pos();
    }

    /// A place at or before `at` that the walk of the matches from the start passes: the start
    /// of the last checkpoint at or before it, or the place the count has walked to when that
    /// is at or before it; 0 when neither is.
    pub(super) fn sync_at_or_before(&self, at: usize) -> usize {
        if self.pos <= at {
            return self.pos;
        }
        let i = self.checkpoints.partition_point(|&(start, _)| start <= at);
        match i {
            0 => 0,
            _ => self.checkpoints[i - 1].0,
        }
    }

    /// The number (from 0) of `selection` among the matches, when it is one and the count has
    /// reached it; `None` otherwise.
    pub(super) fn index_of(
        &self,
        search: &Search,
        text: &str,
        selection: Range<usize>,
    ) -> Option<usize> {
        if selection.is_empty() || !(self.done || self.pos > selection.start) {
            return None;
        }
        let at = self
            .checkpoints
            .partition_point(|&(start, _)| start <= selection.start);
        let (from, mut index) = match at {
            0 => (0, 0),
            _ => self.checkpoints[at - 1],
        };
        for m in search.matches_from(text, from) {
            if m.start >= selection.start {
                return (m == selection).then_some(index);
            }
            index += 1;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count_all(search: &Search, text: &str) -> (Count, usize) {
        let compiled = Rc::new(Compiled::new("x", SearchOptions::default()));
        let mut count = Count::new(CountKey {
            compiled,
            doc: 0,
            epoch: 0,
        });
        let mut steps = 0;
        while !count.is_done() {
            count.step(search, text);
            steps += 1;
        }
        (count, steps)
    }

    #[test]
    fn a_large_count_takes_steps_and_numbers_every_match() {
        let text = "ab ".repeat(3 * STEP_MATCHES);
        let search = Search::new("ab", SearchOptions::default())
            .expect("compiles")
            .expect("not empty");
        let (count, steps) = count_all(&search, &text);
        assert_eq!(count.counted(), 3 * STEP_MATCHES);
        assert!(steps >= 3, "{steps} steps");
        for n in [
            0,
            1,
            CHECKPOINT - 1,
            CHECKPOINT,
            5 * CHECKPOINT + 7,
            3 * STEP_MATCHES - 1,
        ] {
            let at = 3 * n;
            assert_eq!(
                count.index_of(&search, &text, at..at + 2),
                Some(n),
                "match {n}"
            );
        }
        assert_eq!(count.index_of(&search, &text, 1..3), None, "not a match");
        assert_eq!(count.index_of(&search, &text, 3..3), None, "no selection");
    }

    #[test]
    fn the_sync_places_are_places_the_walk_from_the_start_passes() {
        // "aa" in a run of `a`s: a walk from any other place finds other ranges.
        let text = "a".repeat(5 * STEP_MATCHES + 1);
        let search = Search::new("aa", SearchOptions::default())
            .expect("compiles")
            .expect("not empty");
        let compiled = Rc::new(Compiled::new("aa", SearchOptions::default()));
        let mut count = Count::new(CountKey {
            compiled,
            doc: 0,
            epoch: 0,
        });
        count.step(&search, &text);
        assert!(!count.is_done());
        let walked = count.pos;
        for at in [
            0,
            1,
            2 * CHECKPOINT + 1,
            walked - 1,
            walked,
            walked + 3,
            text.len(),
        ] {
            let sync = count.sync_at_or_before(at);
            assert!(sync <= at, "{sync} after {at}");
            assert_eq!(sync % 2, 0, "{sync} is a match boundary of the walk from 0");
            assert!(at < walked || sync == walked, "{at}: the place walked to");
        }
    }

    #[test]
    fn a_selection_past_the_count_so_far_has_no_number_yet() {
        let text = "ab ".repeat(2 * STEP_MATCHES);
        let search = Search::new("ab", SearchOptions::default())
            .expect("compiles")
            .expect("not empty");
        let compiled = Rc::new(Compiled::new("ab", SearchOptions::default()));
        let mut count = Count::new(CountKey {
            compiled,
            doc: 0,
            epoch: 0,
        });
        count.step(&search, &text);
        assert!(!count.is_done());
        let last = text.len() - 3;
        assert_eq!(count.index_of(&search, &text, last..last + 2), None);
        assert_eq!(count.index_of(&search, &text, 3..5), Some(1));
    }
}

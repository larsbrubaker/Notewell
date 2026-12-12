//! Property tests for the find bar's searches from a place (`search.rs`): Find Next from the
//! caret ([`Search::find_from`]) and Find Previous ([`Search::find_before`]) must select a match
//! of [`find_all`], the leftmost, non-overlapping walk from the start of the text, and the next
//! or previous one of them; so must their anchored forms, given any place that walk passes.
//!
//! The texts are random strings over small alphabets, so needles overlap themselves ("aa" in a
//! run of `a`s), variable-length regexes cross the 4096-byte window [`Search::find_before`]
//! starts with, multibyte characters put char boundaries between bytes, and the case-insensitive
//! and whole-word modes reject or fold some matches. A small xorshift generator with fixed seeds
//! keeps every run the same.

use std::ops::Range;

use notewell_core::search::{find_all, Search, SearchOptions};

/// A xorshift64 generator: deterministic, no dependency.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())]
    }
}

/// A random text of about `len` bytes from `alphabet`, in runs so needles overlap.
fn text_of(rng: &mut Rng, alphabet: &[&str], len: usize) -> String {
    let mut s = String::with_capacity(len + 16);
    while s.len() < len {
        let piece = rng.pick(alphabet);
        let longest = if rng.below(4) == 0 { 400 } else { 6 };
        let run = 1 + rng.below(longest);
        for _ in 0..run {
            s.push_str(piece);
        }
    }
    s
}

/// The char boundary at or before `at`.
fn floor_boundary(text: &str, mut at: usize) -> usize {
    at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// Check `find_from` and `find_before` at `positions` against `find_all`, plain and with an
/// anchor taken from the matches (their starts and ends are places the walk passes).
fn check(text: &str, query: &str, opts: SearchOptions, positions: &[usize], seed: u64) {
    let Some(search) = Search::new(query, opts).expect("valid query") else {
        return;
    };
    let all = find_all(text, query, opts).expect("valid query");
    // Places the walk from the start passes: 0, every match start and every match end.
    let mut anchors: Vec<usize> = vec![0];
    anchors.extend(all.iter().flat_map(|m| [m.start, m.end]));
    anchors.sort_unstable();
    anchors.dedup();
    let mut rng = Rng(seed | 1);
    for &at in positions {
        let next: Option<Range<usize>> = all.iter().find(|m| m.start >= at).cloned();
        let prev: Option<Range<usize>> = all.iter().rev().find(|m| m.start < at).cloned();
        let what = format!("{query:?} {opts:?} at {at} of {}", text.len());
        if text.is_char_boundary(at.min(text.len())) {
            assert_eq!(search.find_from(text, at), next, "find_from {what}");
        }
        assert_eq!(search.find_before(text, at), prev, "find_before {what}");
        // An anchor: some place the walk passes at or before `at`.
        let below = anchors.partition_point(|&a| a <= at);
        let pick = if below == 0 {
            0
        } else {
            anchors[rng.below(below)]
        };
        let anchor = |p: usize| if pick <= p { pick } else { 0 };
        if text.is_char_boundary(at.min(text.len())) {
            assert_eq!(
                search.find_from_anchored(text, at, &anchor),
                next,
                "find_from_anchored from {pick}: {what}"
            );
        }
        assert_eq!(
            search.find_before_anchored(text, at, &anchor),
            prev,
            "find_before_anchored from {pick}: {what}"
        );
    }
}

/// Random positions in `text` (some off char boundaries), its ends and the window edges.
fn positions(rng: &mut Rng, text: &str, n: usize) -> Vec<usize> {
    let len = text.len();
    let mut out = vec![0, len, len.saturating_sub(1), len.saturating_sub(4096)];
    out.extend((0..n).map(|_| rng.below(len + 1)));
    out.push(floor_boundary(text, len.saturating_sub(4097)));
    out
}

const PLAIN: SearchOptions = SearchOptions {
    match_case: true,
    whole_word: false,
    regex: false,
};

fn modes() -> Vec<SearchOptions> {
    let mut out = Vec::new();
    for match_case in [true, false] {
        for whole_word in [false, true] {
            for regex in [false, true] {
                out.push(SearchOptions {
                    match_case,
                    whole_word,
                    regex,
                });
            }
        }
    }
    out
}

#[test]
fn the_probes_from_the_review_give_real_matches() {
    let aa = "a".repeat(5001);
    let search = Search::new("aa", PLAIN).expect("valid").expect("not empty");
    assert_eq!(search.find_before(&aa, aa.len()), Some(4998..5000));
    let a = "a".repeat(10_000);
    let regex = SearchOptions {
        regex: true,
        ..PLAIN
    };
    let search = Search::new("a+", regex).expect("valid").expect("not empty");
    assert_eq!(search.find_before(&a, a.len()), Some(0..10_000));
    let abab = format!("{}x", "ab".repeat(4000));
    let search = Search::new("abab", PLAIN)
        .expect("valid")
        .expect("not empty");
    assert_eq!(search.find_before(&abab, abab.len()), Some(7996..8000));
    assert_eq!(search.find_from(&abab, 1), Some(4..8));
}

#[test]
fn self_overlapping_needles_match_the_walk_from_the_start() {
    let mut rng = Rng(0x5eed_0001);
    for round in 0..40 {
        let len = 3000 + rng.below(9000);
        let text = text_of(&mut rng, &["a", "b", "ab", "aab", "x"], len);
        let query = rng.pick(&["aa", "aaa", "abab", "aba", "aab", "ba", "bab", "a"]);
        let at = positions(&mut rng, &text, 25);
        for opts in modes() {
            check(&text, query, opts, &at, round);
        }
    }
}

#[test]
fn variable_length_regexes_across_the_window_edge_match_the_walk() {
    let mut rng = Rng(0x5eed_0002);
    let regex = SearchOptions {
        regex: true,
        ..PLAIN
    };
    for round in 0..30 {
        let len = 4000 + rng.below(9000);
        let text = text_of(&mut rng, &["a", "b", " ", "\n", "ab"], len);
        let query = rng.pick(&[
            "a+", "a+b", "(ab)+", "a|aa", "aa|a", "\\w+", "[^\\n]+", "a.*?b", "b?a{2,5}", "^a+",
            "a+$", "\\ba+\\b",
        ]);
        let at = positions(&mut rng, &text, 25);
        for opts in [
            regex,
            SearchOptions {
                match_case: false,
                ..regex
            },
            SearchOptions {
                whole_word: true,
                ..regex
            },
        ] {
            check(&text, query, opts, &at, round);
        }
    }
}

#[test]
fn multibyte_text_matches_the_walk() {
    let mut rng = Rng(0x5eed_0003);
    for round in 0..30 {
        let len = 3000 + rng.below(9000);
        let text = text_of(
            &mut rng,
            &["é", "日", "a", "É", "\u{212a}", "k", "🙂", " ", "ß"],
            len,
        );
        let query = rng.pick(&["éé", "é", "日日", "k", "kk", "ß", "🙂🙂", "aé", "Éa"]);
        let at = positions(&mut rng, &text, 25);
        for opts in modes() {
            check(&text, query, opts, &at, round);
        }
    }
}

#[test]
fn case_insensitive_and_whole_word_modes_match_the_walk() {
    let mut rng = Rng(0x5eed_0004);
    for round in 0..40 {
        let len = 3000 + rng.below(9000);
        let text = text_of(
            &mut rng,
            &["cat", "Cat", "CAT", " ", "_", "s", "concat", "\n"],
            len,
        );
        let query = rng.pick(&["cat", "CAT", "catcat", "cat cat", "at", "t c", "s"]);
        let at = positions(&mut rng, &text, 25);
        for opts in modes() {
            check(&text, query, opts, &at, round);
        }
    }
}

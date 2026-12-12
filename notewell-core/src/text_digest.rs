//! A digest of a document's text that cannot be steered into a collision, so the unsaved-changes
//! mark never takes an edited text for the saved one (`document/saved.rs`).
//!
//! The document keeps no copy of the text it last loaded or saved (a 100 MB file would double),
//! only this digest of it, and compares a later text's digest with it when the undo history
//! cannot tell. The stable FNV-1a [`Fingerprint`](crate::fingerprint::Fingerprint) is not fit
//! for that: anyone can compute collisions of a fixed 64-bit function ("VAGvImv8qwO" and
//! "1fITXphKU1B" share one), and a file that collides with its edit would show clean, so
//! closing its tab would not ask. A [`TextDigest`] is SipHash-1-3 with a 128-bit output under a
//! 128-bit key drawn once per process: without the key no text can be chosen to collide, and a
//! chance collision is one in 2^128. The digest is never stored or compared across processes;
//! the session keeps the file's FNV fingerprint, which must stay stable (`session.rs`).
//!
//! The key comes from `std`'s `RandomState` (the operating system's random source), mixed with
//! the wall-clock time: on `wasm32-unknown-unknown` `std` has no random source and gives every
//! process the same keys, and the time when the process started is then what an attacker would
//! have to guess.
//!
//! Opening and saving go over every byte of the text once, so they take the digest as they go:
//! [`TextDigestBuilder`] takes the bytes in pieces of any size and gives what
//! [`TextDigest::of`] gives for them all at once (SipHash keeps a partial word between pieces).

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::sync::OnceLock;

use siphasher::sip128::{Hasher128, SipHasher13};

/// The length and keyed 128-bit hash of a text's bytes (see the module header).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextDigest {
    /// The byte count.
    pub len: u64,
    /// SipHash-1-3-128 of the bytes under the process's key.
    hash: u128,
}

impl TextDigest {
    /// The digest of `bytes`.
    pub fn of(bytes: &[u8]) -> TextDigest {
        let mut builder = TextDigestBuilder::new();
        builder.write(bytes);
        builder.finish()
    }
}

/// A [`TextDigest`] of bytes given in pieces, in order (see the module header).
#[derive(Clone, Debug)]
pub struct TextDigestBuilder {
    len: u64,
    hasher: SipHasher13,
}

impl Default for TextDigestBuilder {
    fn default() -> TextDigestBuilder {
        TextDigestBuilder::new()
    }
}

impl TextDigestBuilder {
    /// The digest of no bytes so far.
    pub fn new() -> TextDigestBuilder {
        let (k0, k1) = process_key();
        TextDigestBuilder {
            len: 0,
            hasher: SipHasher13::new_with_keys(k0, k1),
        }
    }

    /// Take `bytes` in, after every byte taken so far. Pieces of thousands of bytes keep the
    /// hash at its full speed; a byte at a time is correct but slow.
    pub fn write(&mut self, bytes: &[u8]) {
        self.hasher.write(bytes);
        self.len += bytes.len() as u64;
    }

    /// The digest of every byte taken.
    pub fn finish(&self) -> TextDigest {
        TextDigest {
            len: self.len,
            hash: self.hasher.finish128().as_u128(),
        }
    }
}

/// The key of every digest this process makes, drawn at the first (see the module header).
fn process_key() -> (u64, u64) {
    static KEY: OnceLock<(u64, u64)> = OnceLock::new();
    *KEY.get_or_init(|| {
        let random = RandomState::new();
        let now = web_time::SystemTime::now()
            .duration_since(web_time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        (random.hash_one((0u8, now)), random.hash_one((1u8, now)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fingerprint::Fingerprint;

    #[test]
    fn pieces_digest_as_the_whole() {
        let whole: Vec<u8> = (0..300u32).map(|i| (i * 7 % 251) as u8).collect();
        for split in 0..=whole.len() {
            let mut b = TextDigestBuilder::new();
            b.write(&whole[..split]);
            for piece in whole[split..].chunks(3) {
                b.write(piece);
            }
            assert_eq!(b.finish(), TextDigest::of(&whole), "split at {split}");
        }
        assert_eq!(TextDigestBuilder::new().finish(), TextDigest::of(b""));
        assert_eq!(TextDigest::of(&whole).len, 300);
    }

    #[test]
    fn a_fixed_hash_collision_is_not_one() {
        // A real FNV-1a-64 collision of the same length.
        let (a, b) = (b"VAGvImv8qwO", b"1fITXphKU1B");
        assert_eq!(Fingerprint::of(a), Fingerprint::of(b));
        assert_ne!(TextDigest::of(a), TextDigest::of(b));
        assert_eq!(TextDigest::of(a), TextDigest::of(a));
    }

    #[test]
    fn the_key_is_drawn_once() {
        assert_eq!(process_key(), process_key());
        assert_ne!(process_key(), (0, 0));
    }
}

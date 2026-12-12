//! A cheap identity for a file's bytes, so a restored session can tell whether the file on
//! disk is still the one its unsaved edits were made against (`session.rs`).
//!
//! The fingerprint is the byte length plus a 64-bit FNV-1a hash. It is stored in the session
//! JSON, so it must be stable across Notewell versions and platforms: FNV-1a is a fixed,
//! documented function (unlike `std`'s `DefaultHasher`, whose output may change between Rust
//! releases), and it needs no dependency. It is not a cryptographic hash; it only has to notice
//! that a file was edited elsewhere.
//!
//! The document fingerprints the bytes it last read from or wrote to its file (its base, which
//! the disk watcher and the session compare with the file). It does not use a fingerprint to
//! tell whether its text is the text last saved: anyone can find two texts with the same fixed
//! FNV hash, so the unsaved-changes mark uses a keyed digest instead (`text_digest.rs`).
//! Opening and saving go over every byte once, so they fingerprint as they go:
//! [`FingerprintBuilder`] takes the bytes in pieces and gives what [`Fingerprint::of`] gives
//! for them all at once.

use serde::{Deserialize, Serialize};

const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// The length and FNV-1a hash of a file's bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Fingerprint {
    /// The byte count.
    pub len: u64,
    /// The 64-bit FNV-1a hash of the bytes.
    pub hash: u64,
}

impl Fingerprint {
    /// The fingerprint of `bytes`.
    pub fn of(bytes: &[u8]) -> Fingerprint {
        let mut builder = FingerprintBuilder::new();
        builder.write(bytes);
        builder.finish()
    }
}

/// A [`Fingerprint`] of bytes given in pieces, in order (see the module header).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FingerprintBuilder {
    len: u64,
    hash: u64,
}

impl Default for FingerprintBuilder {
    fn default() -> FingerprintBuilder {
        FingerprintBuilder::new()
    }
}

impl FingerprintBuilder {
    /// The fingerprint of no bytes so far.
    pub fn new() -> FingerprintBuilder {
        FingerprintBuilder {
            len: 0,
            hash: FNV_OFFSET_BASIS,
        }
    }

    /// Take `bytes` in, after every byte taken so far.
    pub fn write(&mut self, bytes: &[u8]) {
        self.hash = bytes.iter().fold(self.hash, |h, &b| fnv_step(h, b));
        self.len += bytes.len() as u64;
    }

    /// Take one byte in: for a loop that looks at every byte anyway, so the hash costs no
    /// second pass.
    #[inline]
    pub fn push(&mut self, byte: u8) {
        self.hash = fnv_step(self.hash, byte);
        self.len += 1;
    }

    /// The fingerprint of every byte taken.
    pub fn finish(&self) -> Fingerprint {
        Fingerprint {
            len: self.len,
            hash: self.hash,
        }
    }
}

#[inline]
fn fnv_step(hash: u64, byte: u8) -> u64 {
    (hash ^ u64::from(byte)).wrapping_mul(FNV_PRIME)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_published_fnv1a_vectors() {
        // Reference values for 64-bit FNV-1a; they pin the function across versions.
        assert_eq!(Fingerprint::of(b"").hash, 0xcbf2_9ce4_8422_2325);
        assert_eq!(Fingerprint::of(b"a").hash, 0xaf63_dc4c_8601_ec8c);
        assert_eq!(Fingerprint::of(b"foobar").hash, 0x8594_4171_f739_67e8);
        assert_eq!(Fingerprint::of(b"foobar").len, 6);
    }

    #[test]
    fn pieces_fingerprint_as_the_whole() {
        let whole = b"one\r\ntwo\nthree";
        for split in 0..=whole.len() {
            let mut b = FingerprintBuilder::new();
            b.write(&whole[..split]);
            for &byte in &whole[split..] {
                b.push(byte);
            }
            assert_eq!(b.finish(), Fingerprint::of(whole), "split at {split}");
        }
        assert_eq!(FingerprintBuilder::new().finish(), Fingerprint::of(b""));
    }

    #[test]
    fn differs_when_the_bytes_do() {
        assert_ne!(Fingerprint::of(b"one\n"), Fingerprint::of(b"one\r\n"));
        assert_ne!(Fingerprint::of(b"ab"), Fingerprint::of(b"ba"));
        assert_eq!(Fingerprint::of(b"same"), Fingerprint::of(b"same"));
    }
}

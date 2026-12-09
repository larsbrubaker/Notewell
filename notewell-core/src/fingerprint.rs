//! A cheap identity for a file's bytes, so a restored session can tell whether the file on
//! disk is still the one its unsaved edits were made against (`session.rs`).
//!
//! The fingerprint is the byte length plus a 64-bit FNV-1a hash. It is stored in the session
//! JSON, so it must be stable across Notewell versions and platforms: FNV-1a is a fixed,
//! documented function (unlike `std`'s `DefaultHasher`, whose output may change between Rust
//! releases), and it needs no dependency. It is not a cryptographic hash; it only has to notice
//! that a file was edited elsewhere.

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
        let hash = bytes.iter().fold(FNV_OFFSET_BASIS, |h, &b| {
            (h ^ u64::from(b)).wrapping_mul(FNV_PRIME)
        });
        Fingerprint {
            len: bytes.len() as u64,
            hash,
        }
    }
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
    fn differs_when_the_bytes_do() {
        assert_ne!(Fingerprint::of(b"one\n"), Fingerprint::of(b"one\r\n"));
        assert_ne!(Fingerprint::of(b"ab"), Fingerprint::of(b"ba"));
        assert_eq!(Fingerprint::of(b"same"), Fingerprint::of(b"same"));
    }
}

//! Keeping the bytes of served docs as they arrive (`served_docs.rs`), within their limits.
//! `notewell-web` reads several responses at once, a piece at a time, and hands each piece over
//! here; an error means to stop reading that response. The pieces are what the browser hands to
//! the page, after any decompression, so a small compressed response cannot unpack past a limit.

use super::{Manifest, MAX_PAGE_BYTES, MAX_TOTAL_BYTES};

/// Why a file is not kept when it was still arriving at the deadline, worded to follow its name.
pub const TOO_LATE: &str = "took too long to load";
/// Why a file over a limit is not kept, worded to follow its name.
pub const TOO_LARGE: &str = "is too large";

/// One file's bytes as they arrive, at most `limit` of them.
#[derive(Debug)]
pub struct LimitedBody {
    bytes: Vec<u8>,
    limit: usize,
}

impl LimitedBody {
    pub fn new(limit: usize) -> LimitedBody {
        LimitedBody {
            bytes: Vec::new(),
            limit,
        }
    }

    /// Keep `piece`; refused without keeping it when it would pass the limit.
    pub fn push(&mut self, piece: &[u8]) -> Result<(), String> {
        if piece.len() > self.limit - self.bytes.len() {
            return Err(TOO_LARGE.to_owned());
        }
        self.bytes.extend_from_slice(piece);
        Ok(())
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

/// How far one page has come.
#[derive(Debug)]
enum Arrival {
    Arriving(LimitedBody),
    Complete(Vec<u8>),
    /// Not kept, and why.
    Failed(String),
}

/// The pages of a manifest as they arrive, in any order: each at most [`MAX_PAGE_BYTES`], and
/// all that are kept at any moment at most [`MAX_TOTAL_BYTES`]. A page that fails gives its
/// share back. Pages are named by their place in [`Manifest::pages`].
#[derive(Debug, Default)]
pub struct PageIntake {
    pages: Vec<(String, Arrival)>,
    /// The bytes kept for all pages.
    held: usize,
}

impl PageIntake {
    /// Every page of `manifest`, with nothing arrived yet.
    pub fn new(manifest: &Manifest) -> PageIntake {
        let arriving = || Arrival::Arriving(LimitedBody::new(MAX_PAGE_BYTES));
        PageIntake {
            pages: manifest
                .pages()
                .iter()
                .map(|path| (path.clone(), arriving()))
                .collect(),
            held: 0,
        }
    }

    /// Keep the next `piece` of `page`. Over a limit the page fails, and so does every later
    /// piece of it.
    pub fn push(&mut self, page: usize, piece: &[u8]) -> Result<(), String> {
        let fits = piece.len() <= MAX_TOTAL_BYTES - self.held;
        let kept = match self.pages.get_mut(page) {
            Some((_, Arrival::Arriving(body))) if fits => body.push(piece),
            _ => Err(TOO_LARGE.to_owned()),
        };
        match &kept {
            Ok(()) => self.held += piece.len(),
            Err(why) => self.fail(page, why.clone()),
        }
        kept
    }

    /// All of `page` has arrived.
    pub fn finish(&mut self, page: usize) {
        if let Some((_, arrival)) = self.pages.get_mut(page) {
            if let Arrival::Arriving(body) = arrival {
                let bytes = std::mem::take(&mut body.bytes);
                *arrival = Arrival::Complete(bytes);
            }
        }
    }

    /// `page` will not arrive, for the reason `why`; what came of it is let go. A page that is
    /// complete or has failed already stays as it is.
    pub fn fail(&mut self, page: usize, why: String) {
        if let Some((_, arrival)) = self.pages.get_mut(page) {
            if let Arrival::Arriving(body) = arrival {
                self.held -= body.bytes.len();
                *arrival = Arrival::Failed(why);
            }
        }
    }

    /// Each page's path and its bytes, or why there are none; one still arriving is
    /// [`TOO_LATE`].
    pub fn into_results(self) -> Vec<(String, Result<Vec<u8>, String>)> {
        self.pages
            .into_iter()
            .map(|(path, arrival)| {
                let result = match arrival {
                    Arrival::Complete(bytes) => Ok(bytes),
                    Arrival::Failed(why) => Err(why),
                    Arrival::Arriving(_) => Err(TOO_LATE.to_owned()),
                };
                (path, result)
            })
            .collect()
    }
}

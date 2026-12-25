//! The served docs of a [`MemoryPlatform`] (`served_docs.rs`): the hooks that make their files
//! read-only, fetch their pictures from the site and follow their links, by asking the
//! [`ServedDocs`] the web demo loaded. Without any, every answer is the trait's default.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use super::{memory_key, MemoryPlatform};
use crate::served_docs::ServedDocs;

/// Where a click on a link in a rendered document goes (`Platform::link_target`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    /// Links in this document are not followed.
    Nothing,
    /// The document at `path`, scrolled to `heading` (its anchor) if there is one.
    Page {
        path: PathBuf,
        heading: Option<String>,
    },
    /// An http(s) address, for a browser tab of its own.
    Web(String),
    /// Nowhere; the text says why, for the status bar.
    Refused(String),
}

/// Takes the bytes of a fetched picture, or why there are none (`Platform::fetch_picture`). It
/// may be called on another thread.
pub type PictureDone = Box<dyn FnOnce(Result<Vec<u8>, String>) + Send>;

/// What a [`MemoryPlatform`] keeps for its served docs.
#[derive(Debug, Default)]
pub(super) struct Served {
    docs: Option<ServedDocs>,
    /// The web links opened, oldest first, for the tests: a shell in a browser opens them.
    web_links: Vec<String>,
    /// The pictures the tests put on the site, by url.
    pictures: BTreeMap<String, Vec<u8>>,
    /// The url of every picture asked for, oldest first.
    picture_requests: Vec<String>,
}

impl MemoryPlatform {
    /// Hold `docs`, whose pages are already in the tree, read-only from now on.
    pub(crate) fn set_served_docs(&self, docs: ServedDocs) {
        self.served.borrow_mut().docs = Some(docs);
    }

    /// The folder of the served docs, if any were loaded.
    pub fn served_docs_root(&self) -> Option<PathBuf> {
        self.served.borrow().docs.as_ref().map(ServedDocs::root)
    }

    /// Every web link opened, oldest first.
    pub fn opened_web_links(&self) -> Vec<String> {
        self.served.borrow().web_links.clone()
    }

    /// Put a picture at `url` on the site, for `Platform::fetch_picture`.
    pub fn publish_picture(&self, url: &str, bytes: Vec<u8>) {
        let mut served = self.served.borrow_mut();
        served.pictures.insert(url.to_owned(), bytes);
    }

    /// The url of every picture asked for, oldest first.
    pub fn picture_requests(&self) -> Vec<String> {
        self.served.borrow().picture_requests.clone()
    }

    pub(super) fn picture_answer(&self, url: String) -> Result<Vec<u8>, String> {
        let mut served = self.served.borrow_mut();
        let answer = served.pictures.get(&url).cloned();
        served.picture_requests.push(url);
        answer.ok_or_else(|| "nothing there".to_owned())
    }

    pub(super) fn record_web_link(&self, url: &str) {
        self.served.borrow_mut().web_links.push(url.to_owned());
    }

    pub(super) fn served_reason(&self, path: &Path) -> Option<String> {
        let served = self.served.borrow();
        served.docs.as_ref()?.read_only_reason(&memory_key(path))
    }

    pub(super) fn served_picture_url(&self, path: &Path) -> Option<String> {
        let served = self.served.borrow();
        served.docs.as_ref()?.picture_url(&memory_key(path))
    }

    pub(super) fn served_link(&self, path: &Path, url: &str) -> LinkTarget {
        match &self.served.borrow().docs {
            Some(docs) => docs.link_target(&memory_key(path), url),
            None => LinkTarget::Nothing,
        }
    }

    /// An error when `path` is in the served docs, which nothing may write.
    pub(super) fn refuse_served(&self, path: &Path) -> io::Result<()> {
        match self.served_reason(path) {
            Some(reason) => Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("{} cannot be written: {reason}", path.display()),
            )),
            None => Ok(()),
        }
    }
}

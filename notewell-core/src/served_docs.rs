//! A folder of Markdown docs served over HTTP beside the web demo, opened read-only from the
//! page's url: `/Notewell/?docs=/agg-gui/guide/&open=getting-started.md`.
//!
//! `docs` is the folder, a path on the same site, and `open` the page to show (without it, the
//! first one). The folder holds a `manifest.json` listing its pages:
//!
//! ```json
//! {"title": "agg-gui guide", "pages": [{"path": "index.md", "title": "Overview"}]}
//! ```
//!
//! This module is everything but the fetching, which `notewell-web` does before the app starts:
//! reading the request from the query string ([`DocsRequest::from_query`]), the manifest
//! ([`Manifest::parse`]), keeping the pages within the limits as they arrive ([`PageIntake`]),
//! and putting them in the [`MemoryPlatform`] under [`SERVED_ROOT`] ([`load`]). The platform then asks the [`ServedDocs`] it keeps which of its
//! files are read-only, where a page's pictures are fetched from, and where a link goes
//! (`platform/served.rs`).
//!
//! Anyone can write such a url, so nothing in it, in the manifest or in a page may lead off the
//! site: every path passes the allow list in `paths.rs`, and a link opens only a loaded page, or
//! an http(s) address in a tab of its own. The limits below cap what is kept of the manifest and
//! the pages. A failure is a sentence for the status bar.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::platform::{LinkTarget, MemoryPlatform};
use crate::samples::PICTURE_EXTENSIONS;

mod intake;
mod paths;

pub use intake::{LimitedBody, PageIntake, TOO_LARGE, TOO_LATE};
use paths::{is_relative_file, is_site_folder, percent_decode, segment_ok};

/// The folder of the memory tree that holds the served docs, in a folder named for their title.
pub const SERVED_ROOT: &str = "/docs";
/// The largest `manifest.json` accepted, in bytes.
pub const MAX_MANIFEST_BYTES: usize = 256 * 1024;
/// The largest page kept, in bytes.
pub const MAX_PAGE_BYTES: usize = 2 * 1024 * 1024;
/// The most kept of all pages together, in bytes.
pub const MAX_TOTAL_BYTES: usize = 16 * 1024 * 1024;
/// The most pages a manifest may list.
pub const MAX_PAGES: usize = 200;
/// The longest folder name made from a title, in characters.
const MAX_NAME_CHARS: usize = 60;
/// The longest link followed, in bytes.
const MAX_LINK_BYTES: usize = 2048;

/// What the page's url asks for: a folder on this site and the page to open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocsRequest {
    /// The folder, starting and ending in `/`.
    folder: String,
    open: Open,
}

/// The page a url asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Open {
    /// None named: the first page.
    First,
    Page(String),
    /// Something that cannot name a page; the first page is shown and the user told.
    Invalid,
}

impl DocsRequest {
    /// The request in `query` (`location.search`, with or without its `?`): `None` without a
    /// `docs` parameter, an error for the status bar when `docs` is not a folder on this site.
    /// The first of a repeated parameter counts.
    pub fn from_query(query: &str) -> Option<Result<DocsRequest, String>> {
        let query = query.strip_prefix('?').unwrap_or(query);
        let value = |name: &str| {
            query
                .split('&')
                .map(|pair| pair.split_once('=').unwrap_or((pair, "")))
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value)
        };
        let docs = value("docs")?;
        let Some(folder) = percent_decode(docs).filter(|path| is_site_folder(path)) else {
            return Some(Err(
                "Could not open the docs in this link: the folder must be a path on this site, \
                 such as /project/guide/"
                    .to_owned(),
            ));
        };
        let open = match value("open") {
            None | Some("") => Open::First,
            Some(page) => percent_decode(page)
                .filter(|path| is_relative_file(path))
                .map_or(Open::Invalid, Open::Page),
        };
        Some(Ok(DocsRequest { folder, open }))
    }

    /// The url of the folder's manifest, on this site.
    pub fn manifest_url(&self) -> String {
        format!("{}manifest.json", self.folder)
    }

    /// The url of the page `path` (one of [`Manifest::pages`]), on this site.
    pub fn page_url(&self, path: &str) -> String {
        format!("{}{path}", self.folder)
    }
}

/// `manifest.json` as written; fields not named here are ignored.
#[derive(Deserialize)]
struct ManifestFile {
    #[serde(default)]
    title: String,
    pages: Vec<ManifestPage>,
}

#[derive(Deserialize)]
struct ManifestPage {
    path: String,
}

/// A checked manifest: every page is a path below the folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    title: String,
    pages: Vec<String>,
    /// How many entries were left out because their path was not one below the folder.
    refused: usize,
}

impl Manifest {
    /// Read `manifest.json`. An entry whose path is refused is left out (and mentioned by
    /// [`load`]) and a repeated one is listed once; a manifest that is not one, lists no usable
    /// page or is over a limit is an error for the status bar.
    pub fn parse(bytes: &[u8]) -> Result<Manifest, String> {
        if bytes.len() > MAX_MANIFEST_BYTES {
            return Err("Could not open the docs: their manifest is too large".to_owned());
        }
        let file: ManifestFile = serde_json::from_slice(bytes)
            .map_err(|_| "Could not open the docs: their manifest is not valid".to_owned())?;
        if file.pages.len() > MAX_PAGES {
            return Err(format!(
                "Could not open the docs: they list more than {MAX_PAGES} pages"
            ));
        }
        let mut pages: Vec<String> = Vec::new();
        let mut refused = 0;
        for page in file.pages {
            if !is_relative_file(&page.path) {
                refused += 1;
            } else if !pages.contains(&page.path) {
                pages.push(page.path);
            }
        }
        if pages.is_empty() {
            return Err("Could not open the docs: their manifest lists no pages".to_owned());
        }
        Ok(Manifest {
            title: file.title,
            pages,
            refused,
        })
    }

    /// The paths of the pages below the folder, in the manifest's order.
    pub fn pages(&self) -> &[String] {
        &self.pages
    }
}

/// What to open once the docs are loaded, and what to tell the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocsStart {
    /// The docs' folder (for the sidebar), then the page to show.
    pub open: Vec<PathBuf>,
    /// What did not go as the link asked, for the status bar; empty when all did.
    pub notice: String,
}

/// Put the pages `intake` holds in `platform` as read-only served docs. A page that did not
/// arrive is left out and mentioned; only when no page is left is that an error.
pub fn load(
    platform: &MemoryPlatform,
    request: &DocsRequest,
    manifest: &Manifest,
    intake: PageIntake,
) -> Result<DocsStart, String> {
    let mut docs = ServedDocs {
        folder: request.folder.clone(),
        name: folder_name(&manifest.title, &request.folder),
        pages: BTreeSet::new(),
    };
    let mut failures: Vec<(String, String)> = Vec::new();
    for (path, result) in intake.into_results() {
        match result {
            Ok(bytes) => {
                platform.insert_file(docs.path_of(&path), bytes);
                docs.pages.insert(path);
            }
            Err(reason) => failures.push((path, reason)),
        }
    }
    let Some(first) = manifest.pages.iter().find(|p| docs.pages.contains(*p)) else {
        let reason = failures
            .first()
            .map_or_else(String::new, |(path, why)| format!(": {path} {why}"));
        return Err(format!(
            "Could not open the docs: none of their pages could be loaded{reason}"
        ));
    };
    let mut notices = Vec::new();
    let page = match &request.open {
        Open::Page(page) if docs.pages.contains(page) => page,
        Open::First => first,
        Open::Page(page) if manifest.pages.contains(page) => {
            notices.push(format!("{page} could not be loaded, showing {first}"));
            first
        }
        Open::Page(page) => {
            notices.push(format!("{page} is not one of these docs, showing {first}"));
            first
        }
        Open::Invalid => {
            notices.push(format!("The link names no valid page, showing {first}"));
            first
        }
    };
    if let Some((path, reason)) = failures.first() {
        notices.push(match failures.len() {
            1 => format!("Page left out: {path} {reason}"),
            n => format!("{n} pages left out, the first: {path} {reason}"),
        });
    }
    if manifest.refused > 0 {
        let n = manifest.refused;
        let s = if n == 1 { "" } else { "s" };
        notices.push(format!("Left out {n} page{s} whose path is not allowed"));
    }
    let start = DocsStart {
        open: vec![docs.root(), docs.path_of(page)],
        notice: notices.join("; "),
    };
    platform.set_served_docs(docs);
    Ok(start)
}

/// The docs a [`MemoryPlatform`] holds: where they came from and which pages were loaded. Paths
/// here are the platform's tree keys (`/docs/agg-gui guide/index.md`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServedDocs {
    /// The folder on the site, starting and ending in `/`.
    folder: String,
    /// The name of their folder in the memory tree.
    name: String,
    /// The loaded pages, below the folder.
    pages: BTreeSet<String>,
}

impl ServedDocs {
    /// Their folder in the memory tree.
    pub fn root(&self) -> PathBuf {
        PathBuf::from(format!("{SERVED_ROOT}/{}", self.name))
    }

    fn path_of(&self, page: &str) -> PathBuf {
        PathBuf::from(format!("{SERVED_ROOT}/{}/{page}", self.name))
    }

    /// `key` below the docs' folder; `None` when it is elsewhere.
    fn below<'a>(&self, key: &'a str) -> Option<&'a str> {
        key.strip_prefix(SERVED_ROOT)?
            .strip_prefix('/')?
            .strip_prefix(self.name.as_str())?
            .strip_prefix('/')
    }

    /// Why the file at `key` may only be read, whether or not it exists; `None` outside the
    /// docs. It is shown after "Read-only: " and after "cannot save: ".
    pub fn read_only_reason(&self, key: &str) -> Option<String> {
        self.below(key).map(|_| {
            format!(
                "this file is part of the \"{}\" docs on this site",
                self.name
            )
        })
    }

    /// The url, on this site, of the picture at `key`; `None` outside the docs, for a file that
    /// is not a picture by its extension, and for a path the allow list refuses.
    pub fn picture_url(&self, key: &str) -> Option<String> {
        let path = self.below(key)?;
        let extension = Path::new(path).extension()?.to_str()?.to_ascii_lowercase();
        (PICTURE_EXTENSIONS.contains(&extension.as_str()) && is_relative_file(path))
            .then(|| format!("{}{path}", self.folder))
    }

    /// Where a click on `url` in the page at `key` goes: another loaded page (with the heading
    /// after `#`), an http(s) address, or nowhere, with the reason. A file outside the docs is
    /// not theirs to link from, so its links do nothing.
    pub fn link_target(&self, key: &str, url: &str) -> LinkTarget {
        let Some(from) = self.below(key) else {
            return LinkTarget::Nothing;
        };
        let refused = |why: &str| LinkTarget::Refused(format!("Link not opened: {why}"));
        let url = url.trim();
        if url.len() > MAX_LINK_BYTES || url.contains(|c: char| c.is_control() || c == '\\') {
            return refused("its address is not valid");
        }
        if let Some(scheme_end) = url
            .find([':', '/', '?', '#'])
            .filter(|&at| url[at..].starts_with(':'))
        {
            let scheme = &url[..scheme_end];
            let web = scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https");
            if !web {
                return refused("only web links and pages of these docs open here");
            }
            let host = url[scheme_end..].strip_prefix("://").unwrap_or("");
            if host.is_empty() || host.starts_with('/') || url.contains(char::is_whitespace) {
                return refused("its address is not valid");
            }
            return LinkTarget::Web(url.to_owned());
        }
        let (path, heading) = url.split_once('#').unwrap_or((url, ""));
        let path = path.split_once('?').map_or(path, |(path, _)| path);
        if path.starts_with('/') {
            return refused("it leads outside these docs");
        }
        let page = if path.is_empty() {
            from.to_owned()
        } else {
            match resolve(from, path) {
                Ok(page) => page,
                Err(why) => return refused(why),
            }
        };
        if !self.pages.contains(&page) {
            return refused("it is not one of these pages");
        }
        let heading = percent_decode(heading).unwrap_or_else(|| heading.to_owned());
        LinkTarget::Page {
            path: self.path_of(&page),
            heading: (!heading.is_empty()).then_some(heading),
        }
    }
}

/// The page the relative link `path` names, written in the page `from`, or why it names none.
/// `..` is allowed here, as long as it stays inside the docs.
fn resolve(from: &str, path: &str) -> Result<String, &'static str> {
    let mut segments: Vec<String> = from.split('/').map(str::to_owned).collect();
    segments.pop();
    for part in path.split('/') {
        // Decoded after the split, so an escaped slash cannot make a segment of its own.
        let part = percent_decode(part).ok_or("its address is not valid")?;
        match part.as_str() {
            "." => {}
            ".." => {
                segments.pop().ok_or("it leads outside these docs")?;
            }
            _ if segment_ok(&part) => segments.push(part),
            _ => return Err("its address is not valid"),
        }
    }
    Ok(segments.join("/"))
}

/// A folder name for docs titled `title`: its letters, digits, spaces and a few marks, anything
/// else as `-`. Without a usable title, the last part of `folder`, or `docs`.
fn folder_name(title: &str, folder: &str) -> String {
    let kept: String = title
        .trim()
        .chars()
        .take(MAX_NAME_CHARS)
        .map(|c| match c {
            ' ' | '-' | '_' | '.' | ',' | '(' | ')' | '\'' | '&' | '+' => c,
            c if c.is_alphanumeric() => c,
            _ => '-',
        })
        .collect();
    // No dot at either end: not `..`, and not a hidden name.
    let name = kept.trim_matches([' ', '.']);
    if name.contains(char::is_alphanumeric) {
        return name.to_owned();
    }
    let last = folder.trim_matches('/').rsplit('/').next().unwrap_or("");
    if last.is_empty() {
        "docs".to_owned()
    } else {
        last.to_owned()
    }
}

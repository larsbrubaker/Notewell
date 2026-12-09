//! Which local file a picture in a Markdown document names: the path rules behind
//! `doc_images.rs`, with no I/O.
//!
//! [`image_path`] resolves the url written in the Markdown:
//!
//! - a relative path (`img/a.png`, `./a.png`, `../x.svg`) against the folder of the
//!   document's own path; an unsaved document has no folder, so its relative pictures name
//!   nothing;
//! - an absolute path, or a `file://` url whose host is empty or `localhost`, as it stands.
//!   On Windows a rooted path without a drive (`\pics\a.png`) goes on the document's drive,
//!   and a drive-relative one (`C:pic.png`), which depends on a per-drive working folder, names
//!   nothing;
//! - a `?query` or `#fragment` is dropped first (`img/a.png?raw=true`), and `%XX` escapes are
//!   decoded (a Markdown path with a space is usually written `%20`).
//!
//! It names nothing for anything that would leave the machine or is not a plain picture file:
//!
//! - **Web pictures** (http, https), any other scheme (`data:`, `ftp:`) and `//host`: a
//!   notepad does not phone home, or tell a server that a file was opened, because the file
//!   names a picture on the web.
//! - **Network and device paths.** On Windows `\\host\share`, and every spelling the path
//!   parser turns into it (`//host`, `/\host`, `\/host`, `%5C%5Chost`, `file:////host`), opens
//!   an SMB or WebDAV connection, which can hand the user's NTLM credentials to the host;
//!   `\\?\` and `\\.\` reach devices and named pipes. So any spelling that starts with two
//!   separators is refused as text (before the platform's path parser sees it, which also
//!   makes the rule testable off Windows), and the resolved path is refused unless its prefix,
//!   if it has one, is a plain drive (`C:`). A document on a share therefore shows none of its
//!   pictures.
//! - **Automounter folders.** On macOS `/net/<host>` and `/Network`, and on Linux an autofs
//!   `/net`, mount a network share the moment a path below them is touched; they are refused
//!   like a share.
//! - **Files that are not pictures by their extension** (`samples::PICTURE_EXTENSIONS`), so a
//!   document cannot make Notewell read `/etc/passwd` or a device as a picture.

use std::path::{Component, Path, PathBuf, Prefix};

use crate::platform::lexical_normalize;
use crate::samples::PICTURE_EXTENSIONS;

/// The prefix of a `file://` url.
pub const FILE_PREFIX: &str = "file://";

/// The url a picture written as `url` in the document at `doc_path` loads from: `file://`
/// followed by the local path as the platform spells it (Notewell's own form, read back only
/// by `doc_images.rs`), or empty (nothing loads) when [`image_path`] names no file.
pub fn image_load_url(doc_path: Option<&Path>, url: &str) -> String {
    match image_path(doc_path, url) {
        Some(path) => format!("{FILE_PREFIX}{}", path.to_string_lossy()),
        None => String::new(),
    }
}

/// The path a load url from [`image_load_url`] names; `None` for any other url.
pub fn path_of_load_url(url: &str) -> Option<&Path> {
    url.strip_prefix(FILE_PREFIX).map(Path::new)
}

/// The local picture file `url`, written in the document at `doc_path`, names (see the module
/// header).
pub fn image_path(doc_path: Option<&Path>, url: &str) -> Option<PathBuf> {
    let url = strip_query_and_fragment(url.trim());
    if url.is_empty() || starts_with_two_separators(url) {
        return None;
    }
    let (written, from_file_url) = match strip_prefix_ignore_case(url, FILE_PREFIX) {
        Some(rest) => (
            file_url_path(&percent_decode(file_url_local_part(rest)?)),
            true,
        ),
        None if has_scheme(url) => return None,
        None => (percent_decode(url), false),
    };
    if written.is_empty() || starts_with_two_separators(&written) {
        return None;
    }
    let written = PathBuf::from(written);
    if from_file_url && !written.has_root() {
        return None;
    }
    let resolved = lexical_normalize(&resolve(doc_path, &written)?);
    (is_local(&resolved) && is_picture(&resolved)).then_some(resolved)
}

/// `written` made absolute against the document at `doc_path` (see the module header).
fn resolve(doc_path: Option<&Path>, written: &Path) -> Option<PathBuf> {
    match written.components().next()? {
        Component::Prefix(_) => written.has_root().then(|| written.to_path_buf()),
        Component::RootDir => match doc_path.and_then(drive_of) {
            Some(drive) => Some(drive.join(written)),
            // No drive to put it on: on Windows the answer would depend on the current drive.
            None if cfg!(windows) && doc_path.is_none_or(|d| !d.has_root()) => None,
            None => Some(written.to_path_buf()),
        },
        _ => Some(doc_path?.parent()?.join(written)),
    }
}

/// The drive prefix (`C:`) of `path`, if it starts with one.
fn drive_of(path: &Path) -> Option<PathBuf> {
    match path.components().next()? {
        Component::Prefix(prefix) => Some(PathBuf::from(prefix.as_os_str())),
        _ => None,
    }
}

/// The folders whose first touch mounts a network share: macOS's automounter (`/net/<host>`,
/// `/Network`) and the usual Linux autofs `/net`.
const AUTOMOUNT_ROOTS: &[&str] = &["/net", "/Network"];

/// True unless `path` starts with a prefix other than a plain drive (a share, a verbatim
/// path, a device), or, without a prefix, in an automounter folder. Off Windows paths have
/// no prefix; the automounter rule applies on every platform so the tests cover it, and a
/// Windows path always has its drive by now, so it is never caught there.
fn is_local(path: &Path) -> bool {
    match path.components().next() {
        Some(Component::Prefix(prefix)) => matches!(prefix.kind(), Prefix::Disk(_)),
        _ => !AUTOMOUNT_ROOTS.iter().any(|root| path.starts_with(root)),
    }
}

/// True when `path`'s extension is a picture's.
fn is_picture(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| PICTURE_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// True when the first two characters are both path separators (`//`, `\\`, `/\`, `\/`).
fn starts_with_two_separators(s: &str) -> bool {
    let mut chars = s.chars();
    let sep = |c: Option<char>| matches!(c, Some('/' | '\\'));
    sep(chars.next()) && sep(chars.next())
}

/// `url` up to its first `?` or `#`.
fn strip_query_and_fragment(url: &str) -> &str {
    url.find(['?', '#']).map_or(url, |end| &url[..end])
}

/// The path part of a `file://` url (`rest` is what follows `file://`): the host must be empty
/// or `localhost` (any case); anything else names another machine.
fn file_url_local_part(rest: &str) -> Option<&str> {
    if rest.starts_with('/') {
        return Some(rest);
    }
    let host_len = rest.find('/')?;
    rest[..host_len]
        .eq_ignore_ascii_case("localhost")
        .then(|| &rest[host_len..])
}

/// A decoded `file://` path: on Windows `/C:/x.png` loses its leading slash, so it is a
/// drive path.
fn file_url_path(path: &str) -> String {
    let bytes = path.as_bytes();
    let drive = cfg!(windows)
        && bytes.len() >= 3
        && bytes[0] == b'/'
        && bytes[1].is_ascii_alphabetic()
        && bytes[2] == b':';
    if drive {
        path[1..].to_owned()
    } else {
        path.to_owned()
    }
}

/// `s` without `prefix`, compared ASCII case-insensitively.
fn strip_prefix_ignore_case<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &s[prefix.len()..])
}

/// True when `url` starts with a url scheme (`https:`, `data:`): letters, digits, `+`, `-`
/// or `.` before a colon, at least two of them so a Windows drive (`C:`) is not one.
fn has_scheme(url: &str) -> bool {
    let Some((scheme, _)) = url.split_once(':') else {
        return false;
    };
    scheme.len() >= 2
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

/// `%XX` escapes decoded; the text as written when an escape is malformed or the result is
/// not UTF-8.
fn percent_decode(s: &str) -> String {
    if !s.contains('%') {
        return s.to_owned();
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = s
                .get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok());
            match hex {
                Some(byte) => {
                    out.push(byte);
                    i += 3;
                    continue;
                }
                None => return s.to_owned(),
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> Option<&'static Path> {
        Some(Path::new("/notes/sub/doc.md"))
    }

    #[test]
    fn relative_paths_resolve_against_the_documents_folder() {
        let p = |url| image_path(doc(), url);
        assert_eq!(p("a.png"), Some(PathBuf::from("/notes/sub/a.png")));
        assert_eq!(
            p("./img/a.png"),
            Some(PathBuf::from("/notes/sub/img/a.png"))
        );
        assert_eq!(p("../x.svg"), Some(PathBuf::from("/notes/x.svg")));
        assert_eq!(
            p("my%20pic.png"),
            Some(PathBuf::from("/notes/sub/my pic.png"))
        );
        assert_eq!(p(" a.png "), Some(PathBuf::from("/notes/sub/a.png")));
    }

    #[test]
    fn absolute_paths_and_file_urls_stand_as_written() {
        let p = |url| image_path(doc(), url);
        assert_eq!(p("/pics/a.png"), Some(PathBuf::from("/pics/a.png")));
        assert_eq!(p("file:///pics/a.png"), Some(PathBuf::from("/pics/a.png")));
        assert_eq!(p("FILE:///pics/a.png"), Some(PathBuf::from("/pics/a.png")));
        assert_eq!(
            p("file://localhost/pics/a%20b.png"),
            Some(PathBuf::from("/pics/a b.png"))
        );
        // On Windows the drive letter of a `file:` url is a drive; elsewhere a folder name.
        let drive = if cfg!(windows) {
            "C:/pics/a.png"
        } else {
            "/C:/pics/a.png"
        };
        assert_eq!(p("file:///C:/pics/a.png"), Some(PathBuf::from(drive)));
        if cfg!(windows) {
            assert_eq!(p("C:\\pics\\a.png"), Some(PathBuf::from("C:\\pics\\a.png")));
            assert_eq!(p("C:/pics/a.png"), Some(PathBuf::from("C:/pics/a.png")));
        }
        // An absolute path needs no document folder, except that on Windows a path without
        // a drive needs the document's drive.
        assert_eq!(
            image_path(None, "/pics/a.png"),
            (!cfg!(windows)).then(|| PathBuf::from("/pics/a.png"))
        );
    }

    #[test]
    fn web_pictures_and_other_schemes_load_from_nowhere() {
        for url in [
            "https://example.com/a.png",
            "http://example.com/a.png",
            "HTTPS://example.com/a.png",
            "//example.com/a.png",
            "data:image/png;base64,AAAA",
            "ftp://example.com/a.png",
            "",
            "   ",
        ] {
            assert_eq!(image_path(doc(), url), None, "{url}");
            assert_eq!(image_load_url(doc(), url), "", "{url}");
        }
    }

    #[test]
    fn an_unsaved_document_resolves_no_relative_picture() {
        assert_eq!(image_path(None, "a.png"), None);
        assert_eq!(image_load_url(None, "img/a.png"), "");
    }

    #[test]
    fn load_urls_round_trip_to_the_path() {
        let url = image_load_url(doc(), "img/a.png");
        assert!(url.starts_with(FILE_PREFIX));
        assert_eq!(
            PathBuf::from(&url[FILE_PREFIX.len()..]),
            PathBuf::from("/notes/sub/img/a.png")
        );
    }

    #[test]
    fn malformed_escapes_are_kept_as_written() {
        assert_eq!(percent_decode("a%2"), "a%2");
        assert_eq!(percent_decode("a%zz.png"), "a%zz.png");
        assert_eq!(percent_decode("a%ff.png"), "a%ff.png");
        assert_eq!(percent_decode("a%41.png"), "aA.png");
    }

    #[test]
    fn network_paths_are_refused_in_every_spelling() {
        for url in [
            "//host/share/a.png",
            r"\\host\share\a.png",
            r"/\host\share\a.png",
            r"\/host/share/a.png",
            "%5C%5Chost%5Cshare%5Ca.png",
            "%2F%2Fhost/share/a.png",
            "/%5Chost%5Cshare%5Ca.png",
            "file:////host/share/a.png",
            "file://///host/share/a.png",
            "file://%5C%5Chost/share/a.png",
            "file:///%5C%5Chost/share/a.png",
            r"file:///\\host\share\a.png",
            r"\\?\C:\pics\a.png",
            r"\\?\UNC\host\share\a.png",
            r"\\.\pipe\a.png",
            r"/\.\pipe\a.png",
        ] {
            assert_eq!(image_path(doc(), url), None, "{url}");
        }
        // A document on a share resolves its relative pictures onto the share: refused too.
        if cfg!(windows) {
            let on_share = Some(Path::new(r"\\host\share\doc.md"));
            assert_eq!(image_path(on_share, "a.png"), None);
        }
    }

    #[test]
    fn file_urls_name_no_host_but_localhost() {
        let p = |url| image_path(doc(), url);
        assert_eq!(p("file://host/share/a.png"), None);
        assert_eq!(p("file://localhostfoo/a.png"), None);
        assert_eq!(p("file://localhost"), None, "no path");
        assert_eq!(
            p("file://LocalHost/pics/a.png"),
            Some(PathBuf::from("/pics/a.png"))
        );
        assert_eq!(p("file:///pics/a.png"), Some(PathBuf::from("/pics/a.png")));
    }

    #[test]
    fn query_and_fragment_are_dropped() {
        let p = |url| image_path(doc(), url);
        assert_eq!(
            p("img/a.png?raw=true"),
            Some(PathBuf::from("/notes/sub/img/a.png"))
        );
        assert_eq!(p("a.png#top"), Some(PathBuf::from("/notes/sub/a.png")));
        assert_eq!(
            p("file:///pics/a.png?x=1#y"),
            Some(PathBuf::from("/pics/a.png"))
        );
    }

    #[test]
    fn only_picture_files_are_named() {
        let p = |url| image_path(doc(), url);
        assert_eq!(p("notes.txt"), None);
        assert_eq!(p("noext"), None);
        assert_eq!(p("/etc/passwd"), None);
        assert_eq!(p("A.PNG"), Some(PathBuf::from("/notes/sub/A.PNG")));
        for ext in ["png", "jpg", "jpeg", "gif", "svg", "webp", "bmp"] {
            let url = format!("a.{ext}");
            assert!(image_path(doc(), &url).is_some(), "{ext}");
        }
    }

    #[test]
    fn windows_drive_relative_and_rooted_paths() {
        if !cfg!(windows) {
            return;
        }
        let on_d = Some(Path::new(r"D:\docs\doc.md"));
        assert_eq!(image_path(on_d, "C:pic.png"), None, "drive-relative");
        assert_eq!(
            image_path(on_d, r"\pics\a.png"),
            Some(PathBuf::from(r"D:\pics\a.png")),
            "rooted: on the document's drive"
        );
        assert_eq!(
            image_path(on_d, "/pics/a.png"),
            Some(PathBuf::from(r"D:\pics\a.png"))
        );
        assert_eq!(
            image_path(None, r"\pics\a.png"),
            None,
            "no drive to put it on"
        );
    }

    #[test]
    fn automounter_folders_are_refused() {
        // /net/<host> (macOS's automounter, Linux autofs) and /Network mount network shares
        // on first touch; a document cannot make Notewell touch them.
        let p = |url| image_path(doc(), url);
        assert_eq!(p("/net/host/share/a.png"), None);
        assert_eq!(p("/Network/Servers/host/a.png"), None);
        assert_eq!(p("file:///net/host/a.png"), None);
        assert_eq!(p("../../net/host/a.png"), None, "reached through ..");
        assert_eq!(
            p("/netty/a.png"),
            Some(PathBuf::from("/netty/a.png")),
            "only the whole folder name"
        );
    }
}

//! A ZIP is a virtual folder. Only its directory is indexed, and only the
//! selected member is decompressed. Member names are never used for disk IO.
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufReader, Read};
use std::path::{Component, Path, PathBuf};

use notewell_core::platform::{sort_entries, too_large};
use notewell_core::{DirEntry, FileStamp};
use zip::ZipArchive;

const MAX_MEMBER: u64 = 128 * 1024 * 1024;

pub(super) fn is_zip(path: &Path) -> bool {
    path.extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("zip"))
}

/// A real directory ending in .zip still works as an ordinary folder.
pub(super) fn split(path: &Path) -> Option<(&Path, &Path)> {
    let root = path.ancestors().find(|p| is_zip(p) && p.is_file())?;
    Some((root, path.strip_prefix(root).ok()?))
}

type Children = HashMap<String, bool>;

pub(super) struct Archive {
    pub root: PathBuf,
    pub stamp: FileStamp,
    folders: HashMap<PathBuf, Children>,
    files: HashMap<PathBuf, (usize, u64)>,
    zip: ZipArchive<BufReader<File>>,
}

impl Archive {
    pub fn open(root: &Path, stamp: FileStamp) -> io::Result<Self> {
        let zip = ZipArchive::new(BufReader::new(File::open(root)?))?;
        let mut folders = HashMap::from([(PathBuf::new(), Children::new())]);
        let mut files = HashMap::new();
        for i in 0..zip.len() {
            let entry = zip.by_index_data(i)?;
            if entry.is_symlink() {
                continue;
            }
            let Ok(name) = entry.name() else { continue };
            let name = name.replace('\\', "/");
            let path = Path::new(&name);
            // Reject absolute paths, traversal and Windows drive prefixes, even
            // in a child name that the tree will join separately.
            // Bound the number of parent paths built from any one name.
            if path.components().count() > 256
                || name.contains([':', '\0'])
                || path
                    .components()
                    .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
            {
                continue;
            }
            let mut parent = PathBuf::new();
            let mut parts = path
                .components()
                .filter_map(|part| match part {
                    Component::Normal(s) => s.to_str(),
                    _ => None,
                })
                .peekable();
            while let Some(part) = parts.next() {
                let folder = parts.peek().is_some() || entry.is_dir();
                // Some archives omit folder records. A folder wins a collision.
                *folders
                    .entry(parent.clone())
                    .or_default()
                    .entry(part.to_owned())
                    .or_default() |= folder;
                parent.push(part);
                if !folder {
                    files.insert(parent.clone(), (i, entry.size()));
                }
            }
            if entry.is_dir() {
                folders.entry(parent).or_default();
            }
        }
        Ok(Self {
            root: root.to_owned(),
            stamp,
            folders,
            files,
            zip,
        })
    }

    pub fn list(&self, path: &Path) -> io::Result<Vec<DirEntry>> {
        let children = self.folders.get(path).ok_or(io::ErrorKind::NotADirectory)?;
        let mut entries = children
            .iter()
            .map(|(name, &is_dir)| DirEntry {
                name: name.clone(),
                is_dir,
            })
            .collect::<Vec<_>>();
        sort_entries(&mut entries);
        Ok(entries)
    }

    pub fn stamp(&self, path: &Path) -> Option<FileStamp> {
        let &(_, len) = self.files.get(path)?;
        Some(FileStamp {
            len,
            modified: self.stamp.modified,
        })
    }

    pub fn read(&mut self, path: &Path, cap: u64) -> io::Result<Vec<u8>> {
        if self.folders.contains_key(path) {
            return Err(io::ErrorKind::IsADirectory.into());
        }
        let &(index, size) = self.files.get(path).ok_or(io::ErrorKind::NotFound)?;
        let cap = cap.min(MAX_MEMBER);
        if size > cap {
            return Err(too_large(path, cap));
        }
        let mut bytes = Vec::new();
        self.zip
            .by_index(index)?
            .take(cap + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > cap {
            return Err(too_large(path, cap));
        }
        Ok(bytes)
    }
}

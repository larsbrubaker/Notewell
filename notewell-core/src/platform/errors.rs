//! The errors a [`Platform`](super::Platform) answers with that the trait's defaults,
//! `MemoryPlatform` and the native shell share, so they read the same everywhere.

use std::io;
use std::path::Path;

/// The error of [`Platform::read_picture`](super::Platform::read_picture) for a path that is not a regular file.
pub fn not_a_regular_file(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!(
            "{} is not a regular file (a link, folder or device)",
            path.display()
        ),
    )
}

/// The error of [`Platform::read_picture`](super::Platform::read_picture) for a file larger than `cap`.
pub fn too_large(path: &Path, cap: u64) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("{} is larger than {cap} bytes", path.display()),
    )
}

/// The error of handing `path` to a desktop where there is none.
pub(super) fn no_desktop(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        format!("{} has no desktop to go to here", path.display()),
    )
}

/// The error of a path with nothing at it.
pub(super) fn not_found(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::NotFound,
        format!("{} does not exist", path.display()),
    )
}

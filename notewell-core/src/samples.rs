//! The sample folder of the web demo: Notewell's own sources, compiled in.
//!
//! The browser has no disk, so `notewell-web` shows a [`MemoryPlatform`] seeded with a
//! snapshot of this repository (via `include_str!`, so it is always the sources the demo was
//! built from). The sidebar browses it under [`DEMO_ROOT`] and edits stay in memory. The tests
//! use it too, as a realistic tree.

use std::path::PathBuf;

use crate::platform::MemoryPlatform;

/// Where the sample folder sits in the memory tree.
pub const DEMO_ROOT: &str = "/notewell";

/// Every sample file: its path below [`DEMO_ROOT`] and its contents. Add new sources here.
pub const SAMPLE_FILES: &[(&str, &str)] = &[
    ("README.md", include_str!("../../README.md")),
    ("CLAUDE.md", include_str!("../../CLAUDE.md")),
    ("Cargo.toml", include_str!("../../Cargo.toml")),
    (
        ".github/workflows/ci.yml",
        include_str!("../../.github/workflows/ci.yml"),
    ),
    ("web/index.html", include_str!("../../web/index.html")),
    ("web/src/main.ts", include_str!("../../web/src/main.ts")),
    ("notewell-core/Cargo.toml", include_str!("../Cargo.toml")),
    ("notewell-core/src/lib.rs", include_str!("lib.rs")),
    ("notewell-core/src/encoding.rs", include_str!("encoding.rs")),
    (
        "notewell-core/src/fingerprint.rs",
        include_str!("fingerprint.rs"),
    ),
    ("notewell-core/src/language.rs", include_str!("language.rs")),
    ("notewell-core/src/platform.rs", include_str!("platform.rs")),
    ("notewell-core/src/document.rs", include_str!("document.rs")),
    (
        "notewell-core/src/workspace.rs",
        include_str!("workspace.rs"),
    ),
    ("notewell-core/src/session.rs", include_str!("session.rs")),
    ("notewell-core/src/samples.rs", include_str!("samples.rs")),
    ("notewell-core/src/fonts.rs", include_str!("fonts.rs")),
    ("notewell-core/src/search.rs", include_str!("search.rs")),
    ("notewell-core/src/recent.rs", include_str!("recent.rs")),
    (
        "notewell-core/src/disk_watch.rs",
        include_str!("disk_watch.rs"),
    ),
    ("notewell-core/src/ui/mod.rs", include_str!("ui/mod.rs")),
    ("notewell-core/src/ui/state.rs", include_str!("ui/state.rs")),
    ("notewell-core/src/ui/kit.rs", include_str!("ui/kit.rs")),
    (
        "notewell-core/src/ui/toolbar.rs",
        include_str!("ui/toolbar.rs"),
    ),
    (
        "notewell-core/src/ui/doc_tabs.rs",
        include_str!("ui/doc_tabs.rs"),
    ),
    (
        "notewell-core/src/ui/doc_tabs_menu.rs",
        include_str!("ui/doc_tabs_menu.rs"),
    ),
    (
        "notewell-core/src/ui/folder_tree.rs",
        include_str!("ui/folder_tree.rs"),
    ),
    (
        "notewell-core/src/ui/editor.rs",
        include_str!("ui/editor.rs"),
    ),
    (
        "notewell-core/src/ui/gutter.rs",
        include_str!("ui/gutter.rs"),
    ),
    (
        "notewell-core/src/ui/rendered.rs",
        include_str!("ui/rendered.rs"),
    ),
    (
        "notewell-core/src/ui/status_bar.rs",
        include_str!("ui/status_bar.rs"),
    ),
    (
        "notewell-core/src/ui/confirm.rs",
        include_str!("ui/confirm.rs"),
    ),
    (
        "notewell-core/src/ui/find_bar.rs",
        include_str!("ui/find_bar.rs"),
    ),
    (
        "notewell-core/src/ui/find_state.rs",
        include_str!("ui/find_state.rs"),
    ),
    (
        "notewell-core/src/ui/goto_line.rs",
        include_str!("ui/goto_line.rs"),
    ),
    (
        "notewell-core/src/ui/theme_menu.rs",
        include_str!("ui/theme_menu.rs"),
    ),
    (
        "notewell-core/src/ui/theme_state.rs",
        include_str!("ui/theme_state.rs"),
    ),
    (
        "notewell-core/src/ui/disk_state.rs",
        include_str!("ui/disk_state.rs"),
    ),
    (
        "notewell-core/src/ui/disk_banner.rs",
        include_str!("ui/disk_banner.rs"),
    ),
    (
        "notewell-core/src/ui/disk_sheet.rs",
        include_str!("ui/disk_sheet.rs"),
    ),
    (
        "notewell-core/src/ui/recent_menu.rs",
        include_str!("ui/recent_menu.rs"),
    ),
    ("notewell-core/src/ui/zoom.rs", include_str!("ui/zoom.rs")),
    (
        "notewell-core/src/highlight/mod.rs",
        include_str!("highlight/mod.rs"),
    ),
    (
        "notewell-core/src/highlight/clike.rs",
        include_str!("highlight/clike.rs"),
    ),
    (
        "notewell-core/src/highlight/keywords.rs",
        include_str!("highlight/keywords.rs"),
    ),
    (
        "notewell-core/src/highlight/markup.rs",
        include_str!("highlight/markup.rs"),
    ),
    (
        "notewell-core/src/highlight/data.rs",
        include_str!("highlight/data.rs"),
    ),
];

/// A memory platform holding the sample folder at [`DEMO_ROOT`].
pub fn demo_platform() -> MemoryPlatform {
    let platform = MemoryPlatform::new();
    for (relative, contents) in SAMPLE_FILES {
        platform.insert_file(demo_path(relative), contents.as_bytes());
    }
    platform
}

/// The full memory-tree path of a sample file given its path below [`DEMO_ROOT`].
pub fn demo_path(relative: &str) -> PathBuf {
    PathBuf::from(format!("{DEMO_ROOT}/{relative}"))
}

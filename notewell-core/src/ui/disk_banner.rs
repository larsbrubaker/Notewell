//! The banner above the editor (below the find bar) while the active document's file changed
//! or vanished on disk and the user has not answered (`DiskState::needs_answer`):
//!
//! - changed under unsaved edits: "This file changed on disk." with Reload (drops the edits,
//!   after a confirm in `disk_sheet.rs`) and Keep mine;
//! - changed under a clean document (a file too large to reload silently): Reload (at once,
//!   nothing is lost) and Dismiss (keep showing the old text; only a further change asks);
//! - deleted: "This file was deleted on disk." with Keep open (the tab stays, saving
//!   recreates the file) and Close.
//!
//! A clean document under `SILENT_RELOAD_LIMIT` never gets the banner: it is reloaded
//! silently (`disk_watch.rs`). The
//! banner is a `Rebuilder` keyed on what it shows (the document, its disk state, the theme), so
//! it appears and goes as the state changes; the answers are `AppState`'s
//! (`disk_state.rs`) and name the document by its `DocId`.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use agg_gui::{Button, Color, FlexRow, HAnchor, Insets, Label, Rebuilder, Size, VAnchor, Widget};

use super::state::AppState;
use crate::document::DiskState;
use crate::fonts::fa;

/// Height of the banner.
pub const DISK_BANNER_HEIGHT: f64 = 34.0;
const FONT_SIZE: f64 = 13.0;

/// The banner (see the module header): nothing while there is nothing to answer.
pub fn build_disk_banner(state: &AppState) -> Box<dyn Widget> {
    let (key_state, build_state) = (state.clone(), state.clone());
    Box::new(
        Rebuilder::new(
            move || {
                let mut h = DefaultHasher::new();
                key_state.disk_banner().hash(&mut h);
                key_state.is_dark().hash(&mut h);
                h.finish()
            },
            move || build_banner(&build_state),
        )
        .with_h_anchor(HAnchor::STRETCH),
    )
}

/// The banner's tint: a warm yellow, darkened on a dark theme (the read-only banner's).
pub fn banner_tint(dark: bool) -> Color {
    if dark {
        Color::rgb(0.33, 0.26, 0.10)
    } else {
        Color::rgb(1.0, 0.93, 0.75)
    }
}

fn build_banner(state: &AppState) -> Box<dyn Widget> {
    let Some(info) = state.disk_banner() else {
        // An empty row has no height of its own.
        return Box::new(FlexRow::new());
    };
    let font = Arc::clone(&state.fonts().ui);
    let text = match info.state {
        DiskState::Deleted => "This file was deleted on disk.",
        _ => "This file changed on disk.",
    };
    let mut row = FlexRow::new()
        .with_gap(8.0)
        .with_background(banner_tint(state.is_dark()))
        .with_inner_padding(Insets::from_sides(10.0, 8.0, 3.0, 3.0))
        .with_h_anchor(HAnchor::STRETCH)
        .with_min_size(Size::new(0.0, DISK_BANNER_HEIGHT))
        .with_max_size(Size::new(f64::MAX, DISK_BANNER_HEIGHT));
    let label = |text: String| -> Box<dyn Widget> {
        Box::new(
            Label::new(text, Arc::clone(&font))
                .with_font_size(FONT_SIZE)
                .with_v_anchor(VAnchor::CENTER),
        )
    };
    row.push(label(fa::EXCLAMATION_TRIANGLE.to_string()), 0.0);
    row.push(label(text.to_owned()), 0.0);
    // An empty row as the flexible filler (no height of its own).
    row.push(Box::new(FlexRow::new()), 1.0);
    let doc = info.doc;
    let button = |text: &str, name: &str, primary: bool, action: Box<dyn Fn()>| {
        let b = Button::new(text, Arc::clone(&font))
            .with_font_size(FONT_SIZE)
            .with_compact()
            .with_focus_on_click(false)
            .with_v_anchor(VAnchor::CENTER)
            .on_click(action);
        let b = if primary {
            b
        } else {
            b.with_subtle().with_active_fn(|| false)
        };
        Box::new(b.with_name(name)) as Box<dyn Widget>
    };
    let s = state.clone();
    let t = state.clone();
    if info.state == DiskState::Deleted {
        row.push(
            button(
                "Keep open",
                "disk-keep-open",
                true,
                Box::new(move || s.disk_keep_open(doc)),
            ),
            0.0,
        );
        row.push(
            button(
                "Close",
                "disk-close",
                false,
                Box::new(move || t.disk_close(doc)),
            ),
            0.0,
        );
    } else if !info.dirty {
        row.push(
            button(
                "Reload",
                "disk-reload",
                true,
                Box::new(move || s.disk_reload(doc)),
            ),
            0.0,
        );
        row.push(
            button(
                "Dismiss",
                "disk-dismiss",
                false,
                Box::new(move || t.disk_dismiss(doc)),
            ),
            0.0,
        );
    } else {
        row.push(
            button(
                "Reload",
                "disk-reload",
                false,
                Box::new(move || s.disk_reload(doc)),
            ),
            0.0,
        );
        row.push(
            button(
                "Keep mine",
                "disk-keep-mine",
                true,
                Box::new(move || t.disk_keep_mine(doc)),
            ),
            0.0,
        );
    }
    Box::new(row.with_name("disk-banner"))
}

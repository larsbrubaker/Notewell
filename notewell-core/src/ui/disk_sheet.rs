//! The sheet that confirms what a change on disk would cost (`disk_state.rs` asks):
//!
//! - Reload over unsaved edits: "Reload name from disk?", the edits will be lost; Reload or
//!   Cancel.
//! - Save over a change on disk the user has not answered: "The file changed on disk since
//!   you opened it. Overwrite?"; Overwrite or Cancel. Notewell never silently overwrites a
//!   file someone else changed.
//!
//! An agg-gui `ModalSheet` like the "Save changes?" sheet (`confirm.rs`), bound to
//! `AppState::disk_sheet_visible`, its content a `Rebuilder` keyed on
//! `AppState::disk_sheet_version` so it follows the question. Cancel is the default (Enter)
//! and the cancel action (Escape): the safe answer is the easy one.

use std::sync::Arc;

use agg_gui::{
    Button, FlexColumn, FlexRow, HAnchor, Insets, Label, ModalSheet, Rebuilder, Size, Spacer,
    VAnchor, Widget,
};

use super::disk_state::DiskQuestion;
use super::state::AppState;

/// The sheet (place it above the app in the root `Stack`).
pub fn build_disk_sheet(state: &AppState) -> Box<dyn Widget> {
    let (key_state, build_state) = (state.clone(), state.clone());
    let content = Rebuilder::new(
        move || key_state.disk_sheet_version(),
        move || build_content(&build_state),
    )
    .with_h_anchor(HAnchor::STRETCH)
    .with_v_anchor(VAnchor::STRETCH);
    let cancel = state.clone();
    Box::new(
        ModalSheet::new(state.disk_sheet_visible(), Box::new(content))
            .with_panel_size(Size::new(480.0, 170.0))
            .with_cancel_action(move || cancel.disk_cancel()),
    )
}

/// The title, explanation and confirming button of `question`.
pub fn question_text(state: &AppState, question: DiskQuestion) -> (String, String, &'static str) {
    match question {
        DiskQuestion::Reload(doc) => (
            format!("Reload {} from disk?", state.disk_question_name(doc)),
            "Your unsaved changes will be lost.".to_owned(),
            "Reload",
        ),
        DiskQuestion::Overwrite(doc) => (
            "The file changed on disk since you opened it. Overwrite?".to_owned(),
            format!(
                "Saving replaces the newer {} on disk with your version.",
                state.disk_question_name(doc)
            ),
            "Overwrite",
        ),
    }
}

fn build_content(state: &AppState) -> Box<dyn Widget> {
    let font = Arc::clone(&state.fonts().ui);
    let Some(question) = state.disk_question() else {
        return Box::new(FlexColumn::new());
    };
    let (title, detail, confirm_label) = question_text(state, question);
    let (confirm, cancel) = (state.clone(), state.clone());
    let buttons = FlexRow::new()
        .with_gap(8.0)
        .with_h_anchor(HAnchor::STRETCH)
        .add_flex(Box::new(FlexRow::new()), 1.0)
        .add(Box::new(
            Button::new(confirm_label, Arc::clone(&font))
                .with_subtle()
                .with_active_fn(|| false)
                .with_name("disk-confirm")
                .on_click(move || confirm.disk_confirm()),
        ))
        .add(Box::new(
            Button::new("Cancel", Arc::clone(&font))
                .with_default_action()
                .with_cancel_action()
                .with_name("disk-cancel")
                .on_click(move || cancel.disk_cancel()),
        ));
    Box::new(
        FlexColumn::new()
            .with_gap(10.0)
            .with_inner_padding(Insets::all(20.0))
            .with_h_anchor(HAnchor::STRETCH)
            .with_v_anchor(VAnchor::STRETCH)
            .add(Box::new(
                Label::new(title, Arc::clone(&font))
                    .with_font_size(15.0)
                    .with_strong(true)
                    .with_wrap(true),
            ))
            .add(Box::new(
                Label::new(detail, font)
                    .with_font_size(13.0)
                    .with_dim(true)
                    .with_wrap(true),
            ))
            .add_flex(Box::new(Spacer::new()), 1.0)
            .add(Box::new(buttons)),
    )
}

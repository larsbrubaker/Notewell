//! The Go to line sheet (Ctrl+G, or a click on "Ln x, Col y" in the status bar): an agg-gui
//! `ModalSheet` like the "Save changes?" sheet (`confirm.rs`), bound to
//! `AppState::goto_visible`.
//!
//! One field takes `line` or `line:column` (both 1-based); Enter (or Go) moves the caret
//! there, clamped to the document, and the editor scrolls it into view; Esc (or Cancel)
//! closes the sheet. Input that is not a position keeps the sheet open with the reason under
//! the field. The content is a `Rebuilder` keyed on `AppState::goto_generation`, so every
//! opening starts with an empty field that has the keyboard.

use std::sync::Arc;

use agg_gui::{
    Button, FlexColumn, FlexRow, HAnchor, Insets, Label, ModalSheet, Rebuilder, Size, TextField,
    VAnchor, Widget,
};

use super::find_bar::LiveText;
use super::find_state::GOTO_FOCUS_ID;
use super::state::AppState;

/// The sheet (place it above the app in the root `Stack`).
pub fn build_goto_sheet(state: &AppState) -> Box<dyn Widget> {
    let (key_state, build_state) = (state.clone(), state.clone());
    let content = Rebuilder::new(
        move || key_state.goto_generation(),
        move || build_content(&build_state),
    )
    .with_h_anchor(HAnchor::STRETCH)
    .with_v_anchor(VAnchor::STRETCH);
    let cancel = state.clone();
    Box::new(
        ModalSheet::new(state.goto_visible(), Box::new(content))
            .with_panel_size(Size::new(380.0, 170.0))
            .with_cancel_action(move || cancel.goto_cancel()),
    )
}

fn build_content(state: &AppState) -> Box<dyn Widget> {
    let font = Arc::clone(&state.fonts().ui);
    let (lines, line) = {
        let ws = state.workspace().borrow();
        ws.active_document().map_or((1, 1), |d| {
            (d.text().matches('\n').count() + 1, d.cursor_line_col().0)
        })
    };
    let commit = state.clone();
    let input = TextField::new(Arc::clone(&font))
        .with_font_size(14.0)
        .with_text_cell(state.goto_input_cell())
        .with_placeholder(format!("Line 1–{lines}, or line:column (now {line})"))
        .with_autocorrect(false)
        .with_focus_id(GOTO_FOCUS_ID)
        .on_enter(move |_| commit.goto_commit())
        .with_h_anchor(HAnchor::STRETCH)
        .with_name("goto-input");
    let error_state = state.clone();
    let error = LiveText::new(state, move || (error_state.goto_error(), true));
    let (go, cancel) = (state.clone(), state.clone());
    let buttons = FlexRow::new()
        .with_gap(8.0)
        .with_h_anchor(HAnchor::STRETCH)
        .add_flex(Box::new(FlexRow::new()), 1.0)
        .add(Box::new(
            Button::new("Go", Arc::clone(&font))
                .with_default_action()
                .with_name("goto-go")
                .on_click(move || go.goto_commit()),
        ))
        .add(Box::new(
            Button::new("Cancel", Arc::clone(&font))
                .with_subtle()
                .with_active_fn(|| false)
                .with_cancel_action()
                .with_name("goto-cancel")
                .on_click(move || cancel.goto_cancel()),
        ));
    Box::new(
        FlexColumn::new()
            .with_gap(8.0)
            .with_inner_padding(Insets::all(20.0))
            .with_h_anchor(HAnchor::STRETCH)
            .with_v_anchor(VAnchor::STRETCH)
            .add(Box::new(
                Label::new("Go to line", Arc::clone(&font))
                    .with_font_size(16.0)
                    .with_strong(true),
            ))
            .add(Box::new(input))
            .add(Box::new(error))
            .add(Box::new(buttons)),
    )
}

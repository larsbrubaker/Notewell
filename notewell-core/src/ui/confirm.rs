//! The "Save changes?" sheet shown when a tab with unsaved changes is closed.
//!
//! An agg-gui `ModalSheet` bound to `AppState::confirm_visible`, with Save (the default action,
//! Enter), Don't Save, and Cancel (the cancel action, Escape). The question names the tab at the
//! front of `AppState`'s close queue; the content is a `Rebuilder` keyed on
//! `AppState::confirm_version` so it follows the queue from one tab to the next.

use std::sync::Arc;

use agg_gui::{
    Button, FlexColumn, FlexRow, HAnchor, Insets, Label, ModalSheet, Rebuilder, Size, Spacer,
    VAnchor, Widget,
};

use super::state::AppState;

/// The sheet (place it above the app in the root `Stack`).
pub fn build_confirm_sheet(state: &AppState) -> Box<dyn Widget> {
    let (key_state, build_state) = (state.clone(), state.clone());
    let content = Rebuilder::new(
        move || key_state.confirm_version(),
        move || build_content(&build_state),
    )
    .with_h_anchor(HAnchor::STRETCH)
    .with_v_anchor(VAnchor::STRETCH);
    let cancel = state.clone();
    Box::new(
        ModalSheet::new(state.confirm_visible(), Box::new(content))
            .with_panel_size(Size::new(460.0, 170.0))
            .with_cancel_action(move || cancel.confirm_cancel()),
    )
}

fn build_content(state: &AppState) -> Box<dyn Widget> {
    let font = Arc::clone(&state.fonts().ui);
    let name = state.pending_close_name().unwrap_or_default();
    let (save, discard, cancel) = (state.clone(), state.clone(), state.clone());
    let buttons = FlexRow::new()
        .with_gap(8.0)
        .with_h_anchor(HAnchor::STRETCH)
        .add_flex(Box::new(FlexRow::new()), 1.0)
        .add(Box::new(
            Button::new("Save", Arc::clone(&font))
                .with_default_action()
                .with_name("confirm-save")
                .on_click(move || save.confirm_save()),
        ))
        .add(Box::new(
            Button::new("Don't Save", Arc::clone(&font))
                .with_subtle()
                .with_active_fn(|| false)
                .with_name("confirm-dont-save")
                .on_click(move || discard.confirm_discard()),
        ))
        .add(Box::new(
            Button::new("Cancel", Arc::clone(&font))
                .with_subtle()
                .with_active_fn(|| false)
                .with_cancel_action()
                .with_name("confirm-cancel")
                .on_click(move || cancel.confirm_cancel()),
        ));
    Box::new(
        FlexColumn::new()
            .with_gap(10.0)
            .with_inner_padding(Insets::all(20.0))
            .with_h_anchor(HAnchor::STRETCH)
            .with_v_anchor(VAnchor::STRETCH)
            .add(Box::new(
                Label::new(format!("Save changes to {name}?"), Arc::clone(&font))
                    .with_font_size(16.0)
                    .with_strong(true),
            ))
            .add(Box::new(
                Label::new("Your changes will be lost if you don't save them.", font)
                    .with_font_size(13.0)
                    .with_dim(true),
            ))
            .add_flex(Box::new(Spacer::new()), 1.0)
            .add(Box::new(buttons)),
    )
}

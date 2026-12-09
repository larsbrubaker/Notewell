//! The status bar along the bottom: the caret's line and column, the language, the encoding,
//! the line ending (a click switches it between LF and CRLF), "Read-only" when the document
//! is, and on the left the last message (a save error, an open failure, "Saved x").
//!
//! It reads the workspace live on every paint, so it follows typing and caret moves without a
//! rebuild. The items are laid out right to left; each one's rectangle is remembered for the
//! click test.

use std::sync::Arc;

use agg_gui::{
    DrawCtx, Event, EventResult, HAnchor, MouseButton, Point, Rect, Size, Widget, WidgetBase,
};

use super::kit::{chrome_bg, contains, elide, fill_rect, text_left, text_width};
use super::state::AppState;

/// Height of the bar.
pub const STATUS_BAR_HEIGHT: f64 = 24.0;
const FONT_SIZE: f64 = 12.0;
const ITEM_PAD: f64 = 10.0;

/// The bar (see the module header).
pub struct StatusBar {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    base: WidgetBase,
    state: AppState,
    line_ending_rect: Option<Rect>,
    hover_line_ending: bool,
}

impl StatusBar {
    pub fn new(state: AppState) -> StatusBar {
        let mut base = WidgetBase::new();
        base.h_anchor = HAnchor::STRETCH;
        StatusBar {
            bounds: Rect::default(),
            children: Vec::new(),
            base,
            state,
            line_ending_rect: None,
            hover_line_ending: false,
        }
    }

    /// Where the line-ending item was last painted (bar-local), if it was.
    pub fn line_ending_rect(&self) -> Option<Rect> {
        self.line_ending_rect
    }

    /// The items, left to right, and the index of the line-ending one.
    fn items(&self) -> (Vec<String>, Option<usize>) {
        let ws = self.state.workspace().borrow();
        let Some(doc) = ws.active_document() else {
            return (Vec::new(), None);
        };
        let (line, col) = doc.cursor_line_col();
        let mut items = vec![format!("Ln {line}, Col {col}")];
        if doc.is_read_only() {
            items.push("Read-only".to_owned());
        }
        items.push(doc.language().display_name().to_owned());
        items.push(doc.encoding().display_name().to_owned());
        let ending = if doc.has_mixed_endings() {
            format!("Mixed ({})", doc.line_ending().display_name())
        } else {
            doc.line_ending().display_name().to_owned()
        };
        items.push(ending);
        let line_ending = items.len() - 1;
        (items, Some(line_ending))
    }
}

impl Widget for StatusBar {
    crate::widget_common!("StatusBar");

    fn layout(&mut self, available: Size) -> Size {
        Size::new(available.width, STATUS_BAR_HEIGHT)
    }

    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        let v = ctx.visuals();
        let (w, h) = (self.bounds.width, self.bounds.height);
        fill_rect(ctx, Rect::new(0.0, 0.0, w, h), chrome_bg(&v));
        fill_rect(ctx, Rect::new(0.0, h - 1.0, w, 1.0), v.separator);
        let font = Arc::clone(&self.state.fonts().ui);
        let (items, line_ending) = self.items();
        let mut x = w;
        self.line_ending_rect = None;
        for (i, item) in items.iter().enumerate().rev() {
            let iw = text_width(ctx, &font, FONT_SIZE, item) + ITEM_PAD * 2.0;
            x -= iw;
            let r = Rect::new(x, 0.0, iw, h);
            if Some(i) == line_ending {
                self.line_ending_rect = Some(r);
                if self.hover_line_ending {
                    fill_rect(ctx, r, v.widget_bg_hovered);
                }
            }
            ctx.set_fill_color(v.text_color);
            text_left(ctx, &font, FONT_SIZE, item, x + ITEM_PAD, h / 2.0);
        }
        let message = self.state.message();
        if !message.is_empty() {
            let room = (x - ITEM_PAD * 2.0).max(0.0);
            let message = elide(&font, FONT_SIZE, &message, room);
            ctx.set_fill_color(v.text_dim);
            text_left(ctx, &font, FONT_SIZE, &message, ITEM_PAD, h / 2.0);
        }
    }

    fn on_event(&mut self, event: &Event) -> EventResult {
        let on_ending = |p: &Point, r: Option<Rect>| r.is_some_and(|r| contains(r, *p));
        match event {
            Event::MouseMove { pos } => {
                let hover = on_ending(pos, self.line_ending_rect);
                if hover != self.hover_line_ending {
                    self.hover_line_ending = hover;
                    agg_gui::animation::request_draw();
                }
                EventResult::Ignored
            }
            Event::MouseLeave | Event::MouseOut => {
                if std::mem::take(&mut self.hover_line_ending) {
                    agg_gui::animation::request_draw();
                }
                EventResult::Ignored
            }
            Event::MouseDown {
                pos,
                button: MouseButton::Left,
                ..
            } if on_ending(pos, self.line_ending_rect) => {
                self.state.toggle_line_ending();
                EventResult::Consumed
            }
            _ => EventResult::Ignored,
        }
    }

    fn tooltip_text(&self) -> Option<&str> {
        self.hover_line_ending
            .then_some("Line ending: click to switch between LF and CRLF")
    }

    fn tooltip_key(&self) -> Option<u64> {
        self.hover_line_ending.then_some(1)
    }
}

//! The line-number gutter beside the code editor.
//!
//! Adapted from agg-gui's Code Editor demo (`demo-ui/src/windows/code_editor_demo.rs`,
//! `LineGutter` and `visible_gutter_lines`, by the agg-gui authors, MIT). The `TextArea`
//! publishes its scroll offset and its source-line-to-visual-row queries through a shared
//! `TextAreaScrollInfo` (`TextArea::with_scroll_watch`); the gutter reads it every paint and
//! numbers each source line at its first wrapped row (`first_row_of_line`; continuation rows get
//! no number), drawing only the band in view. The current line's number is drawn in the full text colour.
//!
//! The line count (for the gutter's width) and the caret's line come from the buffer's
//! `TextAreaHistory` (`line_count`, `caret_line_col`), which reads them from the editor's line
//! index and keeps them until the text or the caret moves: counting newlines here would cost tens
//! of milliseconds a frame in a 100 MB file.
//!
//! The gutter must use the editor's font size, padding and line spacing (agg-gui's default
//! 1.35) so the numbers sit on the text's rows.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use agg_gui::text::Font;
use agg_gui::{
    DrawCtx, Event, EventResult, Rect, Size, TextAreaHistory, TextAreaScrollInfo, VAnchor, Widget,
    WidgetBase,
};

use super::kit::{fill_rect, measure};

/// agg-gui's `TextArea` line pitch, as a multiple of the font size.
const LINE_SPACING: f64 = 1.35;

/// Line numbers for a sibling `TextArea` (see the module header).
pub struct LineGutter {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    base: WidgetBase,
    history: TextAreaHistory,
    font: Arc<Font>,
    font_size: f64,
    padding: f64,
    scroll_watch: Rc<RefCell<TextAreaScrollInfo>>,
}

impl LineGutter {
    pub fn new(
        history: TextAreaHistory,
        font: Arc<Font>,
        font_size: f64,
        padding: f64,
        scroll_watch: Rc<RefCell<TextAreaScrollInfo>>,
    ) -> LineGutter {
        let mut base = WidgetBase::new();
        base.v_anchor = VAnchor::STRETCH;
        LineGutter {
            bounds: Rect::default(),
            children: Vec::new(),
            base,
            history,
            font,
            font_size,
            padding,
            scroll_watch,
        }
    }

    fn line_count(&self) -> usize {
        self.history.line_count().max(1)
    }

    /// The line numbers the gutter shows at its current size and scroll position, as its
    /// paint draws them.
    pub fn shown_line_numbers(&self) -> Vec<usize> {
        let info = self.scroll_watch.borrow();
        let line_h = self.font_size * LINE_SPACING;
        let (first, last) = visible_gutter_lines(
            info.offset_px,
            self.bounds.height,
            self.padding,
            line_h,
            info.line_count(),
            |line| info.first_row_of_line(line),
        );
        (first + 1..last + 1).collect()
    }

    /// The caret's 0-based source line.
    fn caret_line(&self) -> usize {
        self.history.caret_line_col().0
    }
}

/// Half-open `[start, end)` range of source lines whose first wrapped visual row falls inside
/// the gutter's `[0, viewport_h]` band at scroll offset `scroll_y`. `first_row(i)` is source
/// line `i`'s first visual row ([`TextAreaScrollInfo::first_row_of_line`]) for `i` below
/// `lines`; first rows grow with the line, so the matching lines are a contiguous run found by
/// binary search, a few queries of the editor's line index whatever the file's size.
pub fn visible_gutter_lines(
    scroll_y: f64,
    viewport_h: f64,
    padding: f64,
    line_h: f64,
    lines: usize,
    first_row: impl Fn(usize) -> usize,
) -> (usize, usize) {
    if lines == 0 || line_h <= 0.0 {
        return (0, 0);
    }
    let lo = ((scroll_y - padding) / line_h).floor();
    let hi = ((scroll_y + viewport_h - padding) / line_h).ceil();
    // The first line whose first row fails `keep` (which holds for a prefix).
    let partition = |keep: &dyn Fn(f64) -> bool| {
        let (mut a, mut b) = (0, lines);
        while a < b {
            let mid = a + (b - a) / 2;
            if keep(first_row(mid) as f64) {
                a = mid + 1;
            } else {
                b = mid;
            }
        }
        a
    };
    let start = partition(&|r| r < lo);
    let end = partition(&|r| r <= hi);
    (start, end)
}

impl Widget for LineGutter {
    crate::widget_common!("LineGutter");

    fn layout(&mut self, available: Size) -> Size {
        // Room for the widest number (at least three digits, so the gutter does not jump
        // while a short file grows) plus a margin each side.
        let digits = self.line_count().to_string();
        let digits = if digits.len() < 3 { "999" } else { &digits };
        let w = measure(&self.font, self.font_size, digits) + 20.0;
        let h = available.height.max(self.font_size * 1.6);
        Size::new(w, h)
    }

    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        let (w, h) = (self.bounds.width, self.bounds.height);
        let line_h = self.font_size * LINE_SPACING;
        let v = ctx.visuals();
        fill_rect(ctx, Rect::new(0.0, 0.0, w, h), v.panel_fill);
        ctx.set_font(Arc::clone(&self.font));
        ctx.set_font_size(self.font_size);
        let m = ctx.measure_text("Ag").unwrap_or_default();
        let caret_line = self.caret_line();
        let info = self.scroll_watch.borrow();
        let (first, last) = visible_gutter_lines(
            info.offset_px,
            h,
            self.padding,
            line_h,
            info.line_count(),
            |line| info.first_row_of_line(line),
        );
        for i in first..last {
            let row = info.first_row_of_line(i);
            let num = (i + 1).to_string();
            let num_w = measure(&self.font, self.font_size, &num);
            let x = (w - 10.0 - num_w).max(0.0);
            let line_top = h - self.padding - row as f64 * line_h + info.offset_px;
            let line_bottom = line_top - line_h;
            let baseline = line_bottom + (line_h - (m.ascent - m.descent)) * 0.5 + m.descent;
            ctx.set_fill_color(if i == caret_line {
                v.text_color
            } else {
                v.text_dim
            });
            ctx.fill_text(&num, x, baseline);
        }
    }

    fn on_event(&mut self, _event: &Event) -> EventResult {
        EventResult::Ignored
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_range_starts_at_the_top_and_reaches_the_end() {
        let line_h = 14.0 * LINE_SPACING;
        let rows: Vec<usize> = (0..200).collect();
        let viewport = 30.0 * line_h;
        let (start, end) =
            visible_gutter_lines(0.0, viewport, 8.0, line_h, rows.len(), |i| rows[i]);
        assert_eq!(start, 0);
        assert!((29..=33).contains(&end), "end {end}");
        let bottom = 200.0 * line_h - viewport;
        let (start, end) =
            visible_gutter_lines(bottom, viewport, 8.0, line_h, rows.len(), |i| rows[i]);
        assert_eq!(end, 200);
        assert!(start > 0);
    }

    #[test]
    fn wrapped_lines_keep_the_last_number_in_view() {
        let line_h = 14.0 * LINE_SPACING;
        // Line 100 wraps into three rows; every later line moves down two rows.
        let rows: Vec<usize> = (0..120).map(|i| if i <= 100 { i } else { i + 2 }).collect();
        let viewport = 20.0 * line_h;
        let bottom = 122.0 * line_h - viewport;
        let (_, end) = visible_gutter_lines(bottom, viewport, 8.0, line_h, rows.len(), |i| rows[i]);
        assert_eq!(end, 120);
    }
}

//! Small building blocks the custom widgets share: the boilerplate macro for their `Widget`
//! methods, text helpers (left / centred / right text on a vertical centre line, eliding to a
//! width), and a rectangle hit test.
//!
//! Layout stays stock agg-gui (`FlexColumn`, `FlexRow`, `Splitter`, `ScrollView`); the
//! custom widgets here are the ones agg-gui has no stock widget for (the folder tree, the
//! status bar, the line-number gutter).

use std::sync::Arc;

use agg_gui::text::Font;
use agg_gui::{Color, DrawCtx, Point, Rect, Visuals};

/// Implements the `Widget` methods every custom widget here shares. The struct needs fields
/// `bounds: Rect`, `children: Vec<Box<dyn Widget>>` and `base: WidgetBase`.
#[macro_export]
macro_rules! widget_common {
    ($name:literal) => {
        fn type_name(&self) -> &'static str {
            $name
        }
        fn as_any(&self) -> Option<&dyn std::any::Any> {
            Some(self)
        }
        fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
            Some(self)
        }
        fn bounds(&self) -> agg_gui::Rect {
            self.bounds
        }
        fn set_bounds(&mut self, bounds: agg_gui::Rect) {
            self.bounds = bounds;
        }
        fn children(&self) -> &[Box<dyn agg_gui::Widget>] {
            &self.children
        }
        fn children_mut(&mut self) -> &mut Vec<Box<dyn agg_gui::Widget>> {
            &mut self.children
        }
        fn margin(&self) -> agg_gui::Insets {
            self.base.margin
        }
        fn h_anchor(&self) -> agg_gui::HAnchor {
            self.base.h_anchor
        }
        fn v_anchor(&self) -> agg_gui::VAnchor {
            self.base.v_anchor
        }
        fn min_size(&self) -> agg_gui::Size {
            self.base.min_size
        }
        fn max_size(&self) -> agg_gui::Size {
            self.base.max_size
        }
        fn widget_base(&self) -> Option<&agg_gui::WidgetBase> {
            Some(&self.base)
        }
        fn widget_base_mut(&mut self) -> Option<&mut agg_gui::WidgetBase> {
            Some(&mut self.base)
        }
    };
}

/// Draw `text` with its left edge at `x` and its glyphs vertically centred on `cy`; returns
/// the width drawn.
pub fn text_left(
    ctx: &mut dyn DrawCtx,
    font: &Arc<Font>,
    size: f64,
    text: &str,
    x: f64,
    cy: f64,
) -> f64 {
    ctx.set_font(Arc::clone(font));
    ctx.set_font_size(size);
    match ctx.measure_text(text) {
        Some(m) => {
            ctx.fill_text(text, x, cy - (m.ascent - m.descent) / 2.0);
            m.width
        }
        None => 0.0,
    }
}

/// Draw `text` horizontally centred on `cx`, vertically centred on `cy`.
pub fn text_centered(
    ctx: &mut dyn DrawCtx,
    font: &Arc<Font>,
    size: f64,
    text: &str,
    cx: f64,
    cy: f64,
) {
    ctx.set_font(Arc::clone(font));
    ctx.set_font_size(size);
    if let Some(m) = ctx.measure_text(text) {
        ctx.fill_text(text, cx - m.width / 2.0, cy - (m.ascent - m.descent) / 2.0);
    }
}

/// Width of `text` at `size`.
pub fn text_width(ctx: &mut dyn DrawCtx, font: &Arc<Font>, size: f64, text: &str) -> f64 {
    ctx.set_font(Arc::clone(font));
    ctx.set_font_size(size);
    ctx.measure_text(text).map(|m| m.width).unwrap_or(0.0)
}

/// Width of `text` at `size` without a draw context (layout passes).
pub fn measure(font: &Arc<Font>, size: f64, text: &str) -> f64 {
    agg_gui::measure_text_metrics(font, text, size).width
}

/// `text` cut to fit `width` at `size`, with an ellipsis when cut.
pub fn elide(font: &Arc<Font>, size: f64, text: &str, width: f64) -> String {
    if measure(font, size, text) <= width {
        return text.to_owned();
    }
    let mut chars: Vec<char> = text.chars().collect();
    while !chars.is_empty() {
        chars.pop();
        let candidate: String = chars.iter().collect::<String>() + "…";
        if measure(font, size, &candidate) <= width {
            return candidate;
        }
    }
    String::new()
}

/// Fill a plain rectangle.
pub fn fill_rect(ctx: &mut dyn DrawCtx, rect: Rect, color: Color) {
    ctx.set_fill_color(color);
    ctx.begin_path();
    ctx.rect(rect.x, rect.y, rect.width, rect.height);
    ctx.fill();
}

/// The editor's background: the deepest tone on dark, white on light. It is agg-gui's
/// `document_surface`, the colour `DocumentTabs` gives the active tab, so the tab, the editor and
/// the empty-workspace hint read as one surface.
pub fn editor_bg(v: &Visuals) -> Color {
    agg_gui::widgets::document_tabs::document_surface(v)
}

/// The chrome around the editor (toolbar, tab strip, status bar).
pub fn chrome_bg(v: &Visuals) -> Color {
    v.top_bar_bg
}

/// Whether `p` falls inside `r` (edges included).
pub fn contains(r: Rect, p: Point) -> bool {
    p.x >= r.x && p.x <= r.x + r.width && p.y >= r.y && p.y <= r.y + r.height
}

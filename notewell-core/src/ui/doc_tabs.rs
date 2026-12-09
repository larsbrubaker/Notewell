//! `DocTabs`: the document tab strip, one tab per open document.
//!
//! agg-gui's `TabView` holds a fixed set of tabs with their pages, so Notewell paints its own
//! strip over the workspace: each tab shows its disambiguated title (faux italic and dimmed
//! for the preview tab), a dot while it has unsaved changes (an × on hover), and an × close
//! button; the
//! active tab takes the editor's background and an accent line. A tab whose file was deleted
//! on disk has its title struck through (and its tooltip says so). A click activates, a
//! double click pins a preview tab, a middle click closes; the wheel (either axis) scrolls the
//! strip sideways when the tabs do not fit, and the active tab is scrolled into view whenever
//! it changes. A + after the last tab opens a new one. Right-click opens the tab menu
//! (`doc_tabs_menu.rs`). Drag-reordering is not built yet (`Workspace::move_tab` is ready
//! for it).
//!
//! This is a candidate to move into agg-gui as a stock closable document-tab widget (roadmap
//! step 3); it reads the model only through `AppState`, so the move is mostly mechanical.

use std::sync::Arc;

use agg_gui::{
    DrawCtx, Event, EventResult, HAnchor, MouseButton, Point, Rect, Size, VAnchor, Widget,
    WidgetBase,
};

use super::doc_tabs_menu::TabMenu;
use super::kit::{
    chrome_bg, contains, editor_bg, elide, fill_rect, measure, text_centered, text_left,
};
use super::state::{doc_id, AppState, DocId};
use crate::fonts::fa;

/// Height of the strip.
pub const TAB_STRIP_HEIGHT: f64 = 32.0;
const FONT_SIZE: f64 = 13.0;
const PAD_X: f64 = 12.0;
const CLOSE: f64 = 18.0;
const GAP_BEFORE_CLOSE: f64 = 6.0;
const MIN_W: f64 = 90.0;
const MAX_W: f64 = 240.0;
const PLUS_W: f64 = 32.0;
const WHEEL_STEP: f64 = 48.0;

/// One laid-out tab, in strip content coordinates (before scrolling).
#[derive(Clone, Debug)]
struct TabSlot {
    x: f64,
    w: f64,
    title: String,
    full_title: String,
    id: DocId,
    /// The file is gone from disk.
    missing: bool,
}

/// The document tab strip (see the module header).
pub struct DocTabs {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    base: WidgetBase,
    state: AppState,
    slots: Vec<TabSlot>,
    content_w: f64,
    scroll_x: f64,
    hover: Option<usize>,
    hover_close: bool,
    hover_plus: bool,
    last_active: Option<DocId>,
    tooltip: Option<String>,
    menu: Option<TabMenu>,
}

impl DocTabs {
    pub fn new(state: AppState) -> DocTabs {
        let mut base = WidgetBase::new();
        base.h_anchor = HAnchor::STRETCH;
        base.v_anchor = VAnchor::FIT;
        DocTabs {
            bounds: Rect::default(),
            children: Vec::new(),
            base,
            state,
            slots: Vec::new(),
            content_w: 0.0,
            scroll_x: 0.0,
            hover: None,
            hover_close: false,
            hover_plus: false,
            last_active: None,
            tooltip: None,
            menu: None,
        }
    }

    /// The titles as drawn (elided to fit), left to right.
    pub fn titles(&self) -> Vec<String> {
        self.slots.iter().map(|s| s.title.clone()).collect()
    }

    /// Which tabs are drawn as missing on disk (struck through), left to right.
    pub fn missing_marks(&self) -> Vec<bool> {
        self.slots.iter().map(|s| s.missing).collect()
    }

    /// How far the strip is scrolled sideways (0 = first tab at the left edge).
    pub fn scroll_x(&self) -> f64 {
        self.scroll_x
    }

    /// The strip-local rectangle of tab `index` at the current scroll, if laid out.
    pub fn tab_rect(&self, index: usize) -> Option<Rect> {
        self.slots
            .get(index)
            .map(|s| Rect::new(s.x - self.scroll_x, 0.0, s.w, self.bounds.height))
    }

    /// The strip-local rectangle of tab `index`'s close button.
    pub fn close_rect(&self, index: usize) -> Option<Rect> {
        self.tab_rect(index).map(|r| {
            Rect::new(
                r.x + r.width - GAP_BEFORE_CLOSE - CLOSE,
                (r.height - CLOSE) / 2.0,
                CLOSE,
                CLOSE,
            )
        })
    }

    /// The strip-local rectangle of the + button.
    pub fn plus_rect(&self) -> Rect {
        let x = self.slots.last().map_or(0.0, |s| s.x + s.w) - self.scroll_x;
        Rect::new(x, 0.0, PLUS_W, self.bounds.height)
    }

    fn max_scroll(&self) -> f64 {
        (self.content_w - self.bounds.width).max(0.0)
    }

    fn set_scroll(&mut self, x: f64) {
        let x = x.clamp(0.0, self.max_scroll());
        if (x - self.scroll_x).abs() > f64::EPSILON {
            self.scroll_x = x;
            agg_gui::animation::request_draw();
        }
    }

    /// Lay the tabs out from the workspace's current titles.
    fn rebuild_slots(&mut self) {
        let font = Arc::clone(&self.state.fonts().ui);
        let ws = self.state.workspace().borrow();
        let titles = ws.tab_titles();
        let mut x = 0.0;
        self.slots.clear();
        for (doc, title) in ws.documents().iter().zip(titles) {
            let text_room_max = MAX_W - PAD_X - GAP_BEFORE_CLOSE * 2.0 - CLOSE;
            let text_w = measure(&font, FONT_SIZE, &title).min(text_room_max);
            let w = (PAD_X + text_w + GAP_BEFORE_CLOSE * 2.0 + CLOSE).clamp(MIN_W, MAX_W);
            let room = w - PAD_X - GAP_BEFORE_CLOSE * 2.0 - CLOSE;
            self.slots.push(TabSlot {
                x,
                w,
                title: elide(&font, FONT_SIZE, &title, room),
                full_title: match doc.path() {
                    Some(p) if doc.disk_state().is_missing() => {
                        format!("{} (deleted on disk)", p.display())
                    }
                    Some(p) => p.display().to_string(),
                    None => title,
                },
                id: doc_id(doc),
                missing: doc.disk_state().is_missing(),
            });
            x += w;
        }
        self.content_w = x + PLUS_W;
        let active = ws.active_document().map(doc_id);
        drop(ws);
        if active != self.last_active {
            self.last_active = active;
            if let Some(slot) = active.and_then(|id| self.slots.iter().find(|s| s.id == id)) {
                let (left, right) = (slot.x, slot.x + slot.w);
                if left < self.scroll_x {
                    self.scroll_x = left;
                } else if right > self.scroll_x + self.bounds.width && self.bounds.width > 0.0 {
                    self.scroll_x = right - self.bounds.width;
                }
            }
        }
        self.scroll_x = self.scroll_x.clamp(0.0, self.max_scroll());
    }

    /// The tab under `pos`, and whether `pos` is on its close button.
    fn hit(&self, pos: Point) -> Option<(usize, bool)> {
        (0..self.slots.len()).find_map(|i| {
            let r = self.tab_rect(i)?;
            if !contains(r, pos) || r.x + r.width <= 0.0 {
                return None;
            }
            let on_close = self.close_rect(i).is_some_and(|c| contains(c, pos));
            Some((i, on_close))
        })
    }

    fn update_hover(&mut self, pos: Option<Point>) {
        let (hover, hover_close) = match pos.and_then(|p| self.hit(p)) {
            Some((i, c)) => (Some(i), c),
            None => (None, false),
        };
        let hover_plus = pos.is_some_and(|p| contains(self.plus_rect(), p));
        if hover != self.hover || hover_close != self.hover_close || hover_plus != self.hover_plus {
            self.hover = hover;
            self.hover_close = hover_close;
            self.hover_plus = hover_plus;
            self.tooltip = match (hover, hover_plus) {
                (Some(i), _) => self.slots.get(i).map(|s| s.full_title.clone()),
                (None, true) => Some("New tab".to_owned()),
                _ => None,
            };
            agg_gui::animation::request_draw();
        }
    }

    fn on_press(&mut self, pos: Point, button: MouseButton) -> EventResult {
        if button == MouseButton::Left && contains(self.plus_rect(), pos) {
            self.state.new_tab();
            return EventResult::Consumed;
        }
        let Some((index, on_close)) = self.hit(pos) else {
            return EventResult::Ignored;
        };
        match button {
            MouseButton::Left if on_close => self.state.close_tab(index),
            MouseButton::Left => {
                if agg_gui::event::current_click_count() >= 2 {
                    self.state.pin(index);
                } else {
                    self.state.activate(index);
                }
            }
            MouseButton::Middle => self.state.close_tab(index),
            MouseButton::Right => {
                let id = self.slots[index].id;
                self.menu = Some(TabMenu::open(&self.state, index, id, pos));
                agg_gui::animation::request_draw();
            }
            MouseButton::Other(_) => return EventResult::Ignored,
        }
        EventResult::Consumed
    }

    fn paint_tab(
        &self,
        ctx: &mut dyn DrawCtx,
        index: usize,
        active: bool,
        dirty: bool,
        preview: bool,
    ) {
        let Some(r) = self.tab_rect(index) else {
            return;
        };
        let v = ctx.visuals();
        let font = &self.state.fonts().ui;
        let hovered = self.hover == Some(index);
        if active {
            fill_rect(ctx, r, editor_bg(&v));
            fill_rect(ctx, Rect::new(r.x, r.height - 2.0, r.width, 2.0), v.accent);
        } else if hovered {
            fill_rect(ctx, r, v.widget_bg_hovered.with_alpha(0.5));
        }
        // A hairline between tabs.
        fill_rect(
            ctx,
            Rect::new(r.x + r.width - 1.0, 6.0, 1.0, r.height - 12.0),
            v.separator,
        );
        let color = if active && !preview {
            v.text_color
        } else {
            v.text_dim
        };
        ctx.set_fill_color(color);
        let title = &self.slots[index].title;
        let drawn_w = if preview {
            italic_text(ctx, font, FONT_SIZE, title, r.x + PAD_X, r.height / 2.0)
        } else {
            text_left(ctx, font, FONT_SIZE, title, r.x + PAD_X, r.height / 2.0)
        };
        if self.slots[index].missing {
            // Struck through: the file is gone from disk.
            fill_rect(
                ctx,
                Rect::new(r.x + PAD_X, (r.height / 2.0).round(), drawn_w, 1.0),
                color,
            );
        }
        let Some(c) = self.close_rect(index) else {
            return;
        };
        let (cx, cy) = (c.x + c.width / 2.0, c.y + c.height / 2.0);
        if hovered && self.hover_close {
            ctx.set_fill_color(v.widget_bg_hovered);
            ctx.begin_path();
            ctx.rounded_rect(c.x, c.y, c.width, c.height, 4.0);
            ctx.fill();
        }
        if dirty && !hovered {
            ctx.set_fill_color(v.text_color);
            text_centered(ctx, font, 8.0, &fa::CIRCLE.to_string(), cx, cy);
        } else if hovered || active || dirty {
            ctx.set_fill_color(if hovered { v.text_color } else { v.text_dim });
            text_centered(ctx, font, 12.0, &fa::TIMES.to_string(), cx, cy);
        }
    }
}

/// Faux italics: `text` drawn like [`text_left`] under a 12° shear about its baseline;
/// returns the width drawn.
fn italic_text(
    ctx: &mut dyn DrawCtx,
    font: &Arc<agg_gui::text::Font>,
    size: f64,
    text: &str,
    x: f64,
    cy: f64,
) -> f64 {
    ctx.set_font(Arc::clone(font));
    ctx.set_font_size(size);
    let Some(m) = ctx.measure_text(text) else {
        return 0.0;
    };
    let baseline = cy - (m.ascent - m.descent) / 2.0;
    let saved = ctx.transform();
    let mut t = agg_gui::TransAffine::new_custom(1.0, 0.0, 0.21, 1.0, 0.0, 0.0);
    t.multiply(&agg_gui::TransAffine::new_translation(x, baseline));
    t.multiply(&saved);
    ctx.set_transform(t);
    ctx.fill_text(text, 0.0, 0.0);
    ctx.set_transform(saved);
    m.width
}

impl Widget for DocTabs {
    crate::widget_common!("DocTabs");

    fn layout(&mut self, available: Size) -> Size {
        self.bounds.width = available.width;
        self.bounds.height = TAB_STRIP_HEIGHT;
        self.rebuild_slots();
        Size::new(available.width, TAB_STRIP_HEIGHT)
    }

    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        if let Some(menu) = &mut self.menu {
            menu.sync_root_origin(ctx);
        }
        let v = ctx.visuals();
        let (w, h) = (self.bounds.width, self.bounds.height);
        fill_rect(ctx, Rect::new(0.0, 0.0, w, h), chrome_bg(&v));
        fill_rect(ctx, Rect::new(0.0, 0.0, w, 1.0), v.separator);
        let marks: Vec<(bool, bool, bool)> = {
            let ws = self.state.workspace().borrow();
            let active = ws.active_index();
            ws.documents()
                .iter()
                .enumerate()
                .map(|(i, d)| (Some(i) == active, d.is_dirty(), d.preview))
                .collect()
        };
        ctx.save();
        ctx.clip_rect(0.0, 0.0, w, h);
        for (i, (active, dirty, preview)) in marks.into_iter().enumerate() {
            if i < self.slots.len() {
                self.paint_tab(ctx, i, active, dirty, preview);
            }
        }
        let plus = self.plus_rect();
        if self.hover_plus {
            fill_rect(ctx, plus, v.widget_bg_hovered.with_alpha(0.5));
        }
        ctx.set_fill_color(if self.hover_plus {
            v.text_color
        } else {
            v.text_dim
        });
        text_centered(
            ctx,
            &self.state.fonts().ui,
            12.0,
            &fa::PLUS.to_string(),
            plus.x + plus.width / 2.0,
            plus.height / 2.0,
        );
        ctx.restore();
    }

    fn on_event(&mut self, event: &Event) -> EventResult {
        if let Some(menu) = &mut self.menu {
            let (result, done) = menu.handle(event, &self.state);
            if done {
                self.menu = None;
                agg_gui::animation::request_draw();
            }
            return result;
        }
        match event {
            Event::MouseMove { pos } => {
                self.update_hover(Some(*pos));
                EventResult::Ignored
            }
            Event::MouseLeave | Event::MouseOut => {
                self.update_hover(None);
                EventResult::Ignored
            }
            Event::MouseDown { pos, button, .. } => self.on_press(*pos, *button),
            Event::MouseWheel {
                delta_y, delta_x, ..
            } => {
                let delta = if delta_x.abs() > delta_y.abs() {
                    *delta_x
                } else {
                    -*delta_y
                };
                if self.max_scroll() <= 0.0 {
                    return EventResult::Ignored;
                }
                self.set_scroll(self.scroll_x + delta * WHEEL_STEP);
                EventResult::Consumed
            }
            _ => EventResult::Ignored,
        }
    }

    fn has_active_modal(&self) -> bool {
        self.menu.as_ref().is_some_and(TabMenu::is_open)
    }

    fn hit_test_global_overlay(&self, _local_pos: Point) -> bool {
        self.has_active_modal()
    }

    fn keeps_focus_on_press(&self) -> bool {
        true
    }

    fn paint_global_overlay(&mut self, ctx: &mut dyn DrawCtx) {
        let font = Arc::clone(&self.state.fonts().ui);
        if let Some(menu) = &mut self.menu {
            menu.paint(ctx, font);
        }
    }

    fn tooltip_text(&self) -> Option<&str> {
        self.tooltip.as_deref()
    }

    fn tooltip_key(&self) -> Option<u64> {
        match (self.hover, self.hover_plus) {
            (Some(i), _) => Some(i as u64 + 1),
            (None, true) => Some(u64::MAX),
            _ => None,
        }
    }
}

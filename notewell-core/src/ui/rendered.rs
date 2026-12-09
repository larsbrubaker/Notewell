//! The rendered (WYSIWYG) Markdown view: agg-gui's `RichMarkdownEditor` over the active
//! document, wrapped so it never rewrites a file the user did not edit there.
//!
//! The rich editor parses Markdown into blocks and writes it back out in its own canonical
//! form, which is not byte-for-byte the source (list markers, emphasis characters, blank
//! lines). CLAUDE.md's rule is that opening a Markdown file in this view and closing it must
//! not change it. So after `set_markdown(text)` the wrapper snapshots the editor's own
//! `markdown()` as the *baseline*: the canonical form of the unedited document. Only when the
//! editor's `markdown()` later differs from that baseline has the user changed something here,
//! and only then is it written to the document (`Document::set_text`), which makes the tab
//! dirty. The comparison runs after input events (keys, text, clicks — toolbar buttons
//! included, since their queued edits run in the editor's layout), never on idle frames.

use agg_gui::widgets::markdown_editing::{RichLayoutFonts, RichMarkdownEditor, RichThemeColors};
use agg_gui::{
    DrawCtx, Event, EventResult, HAnchor, Rect, Size, VAnchor, Visuals, Widget, WidgetBase,
};

use super::kit::{editor_bg, fill_rect};

/// Space left and right of the editor.
const SIDE_MARGIN: f64 = 12.0;
use super::state::{doc_id, AppState, DocId};

/// The rich editor over one document (see the module header).
pub struct RenderedMarkdown {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    base: WidgetBase,
    state: AppState,
    doc: DocId,
    baseline: String,
    input_seen: bool,
}

impl RenderedMarkdown {
    /// The editor over document `doc` holding `text`, coloured for `visuals`.
    pub fn new(state: &AppState, doc: DocId, text: &str, visuals: &Visuals) -> RenderedMarkdown {
        let fonts = state.fonts();
        let layout_fonts = RichLayoutFonts {
            regular: fonts.ui.clone(),
            bold: None,
            mono: Some(fonts.mono.clone()),
        };
        let theme = RichThemeColors {
            text: visuals.text_color,
            accent: visuals.text_link,
            background: editor_bg(visuals),
        };
        let mut editor = RichMarkdownEditor::new(layout_fonts, fonts.icons.clone(), Some(theme));
        if let Err(err) = editor.set_markdown(text) {
            state.set_message(format!("Could not render the Markdown: {err:?}"));
        }
        let baseline = editor.markdown();
        let mut base = WidgetBase::new();
        base.h_anchor = HAnchor::STRETCH;
        base.v_anchor = VAnchor::STRETCH;
        RenderedMarkdown {
            bounds: Rect::default(),
            children: vec![Box::new(editor)],
            base,
            state: state.clone(),
            doc,
            baseline,
            input_seen: false,
        }
    }

    fn editor(&self) -> Option<&RichMarkdownEditor> {
        self.children
            .first()
            .and_then(|w| w.as_any())
            .and_then(|a| a.downcast_ref::<RichMarkdownEditor>())
    }

    /// The editor's Markdown when it differs from the baseline (the user edited it).
    pub fn edited_markdown(&self) -> Option<String> {
        let markdown = self.editor()?.markdown();
        (markdown != self.baseline).then_some(markdown)
    }

    /// Write an edit made here back to the document.
    fn write_back(&mut self) {
        let Some(markdown) = self.edited_markdown() else {
            return;
        };
        let mut ws = self.state.workspace().borrow_mut();
        let index = ws.documents().iter().position(|d| doc_id(d) == self.doc);
        if let Some(doc) = index.and_then(|i| ws.document_mut(i)) {
            doc.set_text(markdown.clone());
        }
        drop(ws);
        self.baseline = markdown;
    }
}

impl Widget for RenderedMarkdown {
    crate::widget_common!("RenderedMarkdown");

    fn layout(&mut self, available: Size) -> Size {
        if let Some(child) = self.children.first_mut() {
            // A margin each side, so text does not run into the splitter bar.
            let inner = Size::new(
                (available.width - 2.0 * SIDE_MARGIN).max(0.0),
                available.height,
            );
            let size = child.layout(inner);
            child.set_bounds(Rect::new(SIDE_MARGIN, 0.0, size.width, size.height));
        }
        // After the child's layout: a toolbar click's queued edit has run by now.
        if std::mem::take(&mut self.input_seen) {
            self.write_back();
        }
        available
    }

    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        let v = ctx.visuals();
        fill_rect(
            ctx,
            Rect::new(0.0, 0.0, self.bounds.width, self.bounds.height),
            editor_bg(&v),
        );
    }

    fn preview_event(&mut self, event: &Event) -> EventResult {
        if !matches!(
            event,
            Event::MouseMove { .. }
                | Event::MouseWheel { .. }
                | Event::MouseEnter
                | Event::MouseLeave
                | Event::MouseOver
                | Event::MouseOut
                | Event::ModifiersChanged { .. }
        ) {
            self.input_seen = true;
        }
        EventResult::Ignored
    }

    fn on_event(&mut self, _event: &Event) -> EventResult {
        EventResult::Ignored
    }
}

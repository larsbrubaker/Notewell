//! Following the links of a rendered document. The platform says where a link goes
//! (`Platform::link_target`): nowhere for ordinary documents, natively and in the browser; in
//! the docs the web demo was sent to (`served_docs.rs`) another page opens here, an http(s)
//! address in a browser tab of its own, and anything else only says why in the status bar.
//!
//! A page opens as the preview tab, as a click in the sidebar does, so reading from link to
//! link does not pile up tabs. A link with a `#heading` leaves the heading in `AppState` until
//! [`HeadingScroll`], the widget around the page's scroll view, has laid the page out and
//! scrolls to it. Pictures that arrive later can still move the heading. The heading is only left
//! when the page opened in a view that can scroll to it, and the next rendered page laid out
//! takes it whichever page that is, so it never scrolls a view the user comes to later.

use std::path::{Path, PathBuf};

use agg_gui::{
    DrawCtx, Event, EventResult, HAnchor, Rect, ScrollView, Size, VAnchor, Widget, WidgetBase,
};

use super::state::AppState;
use crate::document::MarkdownView;
use crate::platform::LinkTarget;
use crate::served_docs::DocsStart;

impl AppState {
    /// Follow the link `url` clicked in the document at `doc` (see the module header).
    pub fn follow_link(&self, doc: &Path, url: &str) {
        match self.platform().link_target(doc, url) {
            LinkTarget::Nothing => {}
            LinkTarget::Refused(why) => self.set_message(why),
            LinkTarget::Web(url) => {
                self.set_message("");
                self.platform().open_web_link(&url);
            }
            LinkTarget::Page { path, heading } => {
                // An earlier refusal is out of date once a link works.
                self.set_message("");
                let rendered = self.open_preview(&path) && self.active_is_rendered_markdown();
                *self.pending_heading().borrow_mut() =
                    heading.filter(|_| rendered).map(|heading| (path, heading));
                // A heading of the page already shown needs no rebuild, only a layout.
                agg_gui::animation::request_layout();
            }
        }
    }

    /// Start on the docs the page's url asked for: `loaded` is what `served_docs::load` made of
    /// them, or why they could not be opened, in which case `samples` open instead. Either way
    /// the status bar says what went wrong.
    pub fn open_served_docs(&self, loaded: Result<DocsStart, String>, samples: &[PathBuf]) {
        let (open, notice) = match &loaded {
            Ok(start) => (start.open.as_slice(), start.notice.as_str()),
            Err(reason) => (samples, reason.as_str()),
        };
        if self.open_paths(open) || loaded.is_err() {
            self.set_message(notice);
        }
    }

    /// Whether the active document is Markdown shown rendered, alone or beside its source.
    fn active_is_rendered_markdown(&self) -> bool {
        let ws = self.workspace().borrow();
        ws.active_document().is_some_and(|doc| {
            doc.language().is_markdown() && doc.markdown_view != MarkdownView::Source
        })
    }

    /// Take the heading a link left, if it leads into the document at `path`; one that leads
    /// elsewhere is dropped.
    fn take_pending_heading(&self, path: &Path) -> Option<String> {
        let (page, heading) = self.pending_heading().borrow_mut().take()?;
        (page == path).then_some(heading)
    }
}

/// The link handler of the rendered view of the document at `path` (none while unsaved).
pub(super) fn link_clicks(state: &AppState, path: Option<PathBuf>) -> impl FnMut(&str) + 'static {
    let state = state.clone();
    move |url| {
        if let Some(path) = &path {
            state.follow_link(path, url);
        }
    }
}

/// A pass-through widget around the scroll view of a rendered document that scrolls it to the
/// heading a followed link names (see the module header).
pub struct HeadingScroll {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    base: WidgetBase,
    state: AppState,
    path: Option<PathBuf>,
}

impl HeadingScroll {
    /// `scroll` shows the document at `path`.
    pub fn new(state: &AppState, path: Option<PathBuf>, scroll: ScrollView) -> HeadingScroll {
        let mut base = WidgetBase::new();
        base.h_anchor = HAnchor::STRETCH;
        base.v_anchor = VAnchor::STRETCH;
        HeadingScroll {
            bounds: Rect::default(),
            children: vec![Box::new(scroll)],
            base,
            state: state.clone(),
            path,
        }
    }
}

impl Widget for HeadingScroll {
    crate::widget_common!("HeadingScroll");

    fn layout(&mut self, available: Size) -> Size {
        let Some(child) = self.children.first_mut() else {
            return available;
        };
        let size = child.layout(available);
        child.set_bounds(Rect::new(0.0, 0.0, size.width, size.height));
        let path = self.path.as_deref();
        if let Some(heading) = path.and_then(|path| self.state.take_pending_heading(path)) {
            let scrolled = child
                .as_any_mut()
                .and_then(|any| any.downcast_mut::<ScrollView>())
                .is_some_and(|scroll| scroll.scroll_to_markdown_heading(&heading));
            if !scrolled {
                self.state
                    .set_message("The page has no section of the name in the link");
            }
        }
        size
    }

    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}

    fn on_event(&mut self, _event: &Event) -> EventResult {
        EventResult::Ignored
    }
}

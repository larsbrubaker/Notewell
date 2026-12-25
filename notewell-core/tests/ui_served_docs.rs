//! Headless UI tests of the docs the web demo opens from its url (`served_docs.rs`): a page
//! shows rendered under the lock banner with the docs in the sidebar, a click on a link opens
//! the other page (at its heading), web links go to the browser and other links only to the
//! status bar, no edit path changes a page, and ordinary documents still ignore links. The real
//! widget tree over a `MemoryPlatform` (`common/mod.rs`), clicks sent as the shells send them.

mod common;

use std::path::PathBuf;
use std::rc::Rc;

use agg_gui::{
    find_widget_by_id, find_widget_by_type, Key, MarkdownView as Preview, Modifiers, MouseButton,
    Point, ScrollView,
};
use common::{Harness, DESKTOP};
use notewell_core::samples::{demo_path, demo_platform, DEMO_ROOT};
use notewell_core::served_docs::{load, DocsRequest, DocsStart, Manifest, PageIntake};
use notewell_core::ui::doc_images::DocImages;
use notewell_core::{MarkdownView, Platform};

const INDEX: &str = "# Overview\n\n[Start](start.md)\n\n[Setup](start.md#set-up)\n\n\
                     [Site](https://example.com/)\n\n[Script](javascript:alert)\n\n\
                     [Out](../secret.md)\n\n[Lost](start.md#nowhere)\n\n[Down](#below)\n";

/// [`INDEX`] made long enough to scroll to its `#below`.
fn index() -> String {
    let filler = "Some text.\n\n".repeat(60);
    format!("{INDEX}\n{filler}## Below\n\n{filler}")
}

/// The docs in a platform beside the samples, and what `load` says to open.
fn docs() -> (notewell_core::MemoryPlatform, DocsStart) {
    let platform = demo_platform();
    let request = DocsRequest::from_query("?docs=/x/guide/")
        .expect("docs")
        .expect("accepted");
    let json = br#"{"title": "Guide", "pages": [{"path": "index.md"}, {"path": "start.md"}]}"#;
    let manifest = Manifest::parse(json).expect("a manifest");
    let filler = "Some text.\n\n".repeat(60);
    let start = format!("# Start\n\n{filler}## Set up\n\n{filler}");
    let mut pages = PageIntake::new(&manifest);
    for (i, text) in [index(), start].iter().enumerate() {
        pages.push(i, text.as_bytes()).expect("fits");
        pages.finish(i);
    }
    let start = load(&platform, &request, &manifest, pages).expect("loads");
    (platform, start)
}

fn harness() -> Harness {
    let (platform, start) = docs();
    let mut h = Harness::with_workspace(DESKTOP, platform, None);
    h.state
        .open_served_docs(Ok(start), &[demo_path("README.md")]);
    h.settle();
    h
}

fn active_name(h: &Harness) -> String {
    let ws = h.state.workspace().borrow();
    ws.active_document().expect("a document").name().to_owned()
}

fn is_dirty(h: &Harness) -> bool {
    let ws = h.state.workspace().borrow();
    ws.active_document().expect("a document").is_dirty()
}

/// Click the link to `url` in the rendered page (scrolled to its top).
fn click_link(h: &mut Harness, url: &str) {
    let view: &Preview = h.widget("MarkdownView");
    let bounds = agg_gui::Widget::bounds(view);
    let mut at = None;
    'rows: for y in (0..bounds.height as usize).rev().step_by(3) {
        for x in (0..bounds.width as usize).step_by(3) {
            if view.link_at_point(Point::new(x as f64, y as f64)) == Some(url) {
                at = Some((x as f64, y as f64));
                break 'rows;
            }
        }
    }
    let (x, y) = at.unwrap_or_else(|| panic!("no link to {url}"));
    let page = h.rect("rendered-page");
    let top = page.y + page.height;
    let (x, y) = h.shell(page.x + x + 2.0, top - bounds.height + y - 2.0);
    h.click_at(x, y, MouseButton::Left);
}

#[test]
fn a_page_shows_rendered_and_read_only_with_the_docs_in_the_sidebar() {
    let mut h = harness();
    h.snapshot("served-docs");
    assert_eq!(active_name(&h), "index.md");
    assert!(h.state.active_read_only());
    let root = |h: &Harness| {
        let ws = h.state.workspace().borrow();
        ws.sidebar_root().map(PathBuf::from)
    };
    assert_eq!(root(&h), Some(PathBuf::from("/docs/Guide")));
    let shown = |name| find_widget_by_type(h.app.root(), name).is_some();
    assert!(shown("MarkdownView") && shown("Banner"));
    assert!(!shown("RenderedMarkdown") && !shown("TextArea"));
    assert_eq!(h.state.message(), "");
}

#[test]
fn a_failed_request_opens_the_samples_with_the_reason() {
    let mut h = Harness::with_workspace(DESKTOP, demo_platform(), None);
    let samples = [PathBuf::from(DEMO_ROOT), demo_path("README.md")];
    h.state
        .open_served_docs(Err("Could not open the docs".to_owned()), &samples);
    h.settle();
    assert_eq!(active_name(&h), "README.md");
    assert!(!h.state.active_read_only());
    assert_eq!(h.state.message(), "Could not open the docs");
}

#[test]
fn a_click_on_a_link_opens_the_other_page() {
    let mut h = harness();
    click_link(&mut h, "start.md");
    assert_eq!(active_name(&h), "start.md");
    assert!(h.state.active_read_only());
    let view: &Preview = h.widget("MarkdownView");
    assert_eq!(view.headings()[0].text, "Start");
    assert_eq!(scroll_offset(&h), 0.0);
}

/// How far the page is scrolled (the sidebar has a scroll view of its own).
fn scroll_offset(h: &Harness) -> f64 {
    let page = find_widget_by_id(h.app.root(), "rendered-page").expect("a rendered page");
    find_widget_by_type(page, "ScrollView")
        .and_then(|w| w.as_any())
        .and_then(|any| any.downcast_ref::<ScrollView>())
        .expect("its scroll view")
        .scroll_offset()
}

#[test]
fn a_link_with_a_heading_scrolls_to_it() {
    let mut h = harness();
    click_link(&mut h, "start.md#set-up");
    assert_eq!(active_name(&h), "start.md");
    let view: &Preview = h.widget("MarkdownView");
    let top = view.heading_top("set-up").expect("the heading");
    assert!(top > 100.0);
    let offset = scroll_offset(&h);
    assert!((offset - top).abs() < 1.0, "{offset} for {top}");
    assert_eq!(h.state.message(), "");
}

#[test]
fn a_link_to_a_missing_heading_opens_the_page_and_says_so() {
    let mut h = harness();
    click_link(&mut h, "start.md#nowhere");
    assert_eq!(active_name(&h), "start.md");
    assert_eq!(scroll_offset(&h), 0.0);
    assert!(h.state.message().contains("no section"));
}

#[test]
fn a_link_to_a_heading_of_the_same_page_scrolls_there() {
    let mut h = harness();
    click_link(&mut h, "#below");
    assert_eq!(active_name(&h), "index.md");
    assert_eq!(h.state.workspace().borrow().len(), 1);
    let view: &Preview = h.widget("MarkdownView");
    let top = view.heading_top("below").expect("the heading");
    let offset = scroll_offset(&h);
    assert!(top > 100.0 && (offset - top).abs() < 1.0, "{offset}, {top}");
}

/// A heading no rendered view can scroll to is forgotten, not kept for a later one.
#[test]
fn a_heading_link_into_a_tab_showing_its_source_does_not_scroll_it_later() {
    let mut h = harness();
    click_link(&mut h, "start.md");
    h.state.pin(1);
    h.state.set_markdown_view(MarkdownView::Source);
    h.state.activate(0);
    h.settle();
    click_link(&mut h, "start.md#set-up");
    assert_eq!(active_name(&h), "start.md");
    assert!(find_widget_by_type(h.app.root(), "TextArea").is_some());
    h.state.set_markdown_view(MarkdownView::Rendered);
    h.settle();
    assert_eq!(scroll_offset(&h), 0.0);
}

#[test]
fn a_heading_link_to_a_page_that_fails_to_open_is_forgotten() {
    let mut h = harness();
    let start = PathBuf::from("/docs/Guide/start.md");
    h.platform
        .fail_reads(&start, std::io::ErrorKind::PermissionDenied);
    click_link(&mut h, "start.md#set-up");
    assert_eq!(active_name(&h), "index.md");
    assert!(h.state.message().starts_with("Could not open"));
    h.platform.clear_read_failure(&start);
    h.state.open_preview(&start);
    h.settle();
    assert_eq!(active_name(&h), "start.md");
    assert_eq!(scroll_offset(&h), 0.0);
}

/// A page's pictures are files of the docs' folder: a path out of it, however written, names
/// nothing, while an ordinary document still resolves the same paths.
#[test]
fn a_page_shows_only_pictures_of_its_own_folder() {
    let h = harness();
    let resolve = |doc: &str, url: &str| {
        let platform = Rc::clone(&h.platform) as Rc<dyn Platform>;
        DocImages::new(Some(PathBuf::from(doc)), platform).resolver()(url)
    };
    let page = "/docs/Guide/sub/page.md";
    assert_eq!(resolve(page, "a.png"), "file:///docs/Guide/sub/a.png");
    assert_eq!(
        resolve(page, "../img/a.png"),
        "file:///docs/Guide/img/a.png"
    );
    let sample = "/notewell/assets/samples/sunset.png";
    for url in [
        sample,
        "../../../notewell/assets/samples/sunset.png",
        "%2e%2e/../../notewell/assets/samples/sunset.png",
        "file:///notewell/assets/samples/sunset.png",
        "../../Guide 2/a.png",
        "../../../dropped/a.png",
    ] {
        assert_eq!(resolve(page, url), "", "{url}");
    }
    assert_eq!(resolve("/work/a.md", sample), format!("file://{sample}"));
}

/// A picture that is not in the memory tree is asked for through `Platform::fetch_picture`, at
/// its url in the served folder; an answer shows it.
#[test]
fn a_page_fetches_its_pictures_through_the_platform() {
    let mut h = harness();
    let png = agg_gui::encode_png_rgba_at_density(&[9, 9, 9, 255], 1, 1, 1).expect("encodes");
    h.platform.publish_picture("/x/guide/img/a.png", png);
    let page = "![a](img/a.png)\n\n![b](img/b.png)\n\n![out](/notewell/readme_hero.png)\n";
    h.platform
        .change_externally("/docs/Guide/start.md", page.as_bytes());
    h.open(&["/docs/Guide/start.md"]);
    let mut asked = h.platform.picture_requests();
    asked.sort();
    asked.dedup();
    assert_eq!(asked, ["/x/guide/img/a.png", "/x/guide/img/b.png"]);
    assert_eq!(agg_gui::remote_images_in_flight_on_this_thread(), 0);
}

#[test]
fn web_links_go_to_the_browser_and_other_links_nowhere() {
    let mut h = harness();
    click_link(&mut h, "https://example.com/");
    assert_eq!(h.platform.opened_web_links(), ["https://example.com/"]);
    assert_eq!(h.state.message(), "");
    for url in ["javascript:alert", "../secret.md"] {
        h.state.set_message("");
        click_link(&mut h, url);
        assert!(h.state.message().starts_with("Link not opened"), "{url}");
    }
    assert_eq!(active_name(&h), "index.md");
    assert_eq!(h.state.workspace().borrow().len(), 1);
    assert_eq!(h.platform.opened_web_links().len(), 1);
}

#[test]
fn an_ordinary_document_still_ignores_links() {
    let (platform, _) = docs();
    platform.insert_file("/work/a.md", INDEX);
    let mut h = Harness::with_workspace(DESKTOP, platform, None);
    h.open(&["/work/a.md"]);
    for url in ["start.md", "https://example.com/", "javascript:alert"] {
        let path = PathBuf::from("/work/a.md");
        h.state.follow_link(&path, url);
    }
    h.settle();
    assert_eq!(active_name(&h), "a.md");
    assert_eq!(h.state.message(), "");
    assert!(h.platform.opened_web_links().is_empty());
}

#[test]
fn no_edit_path_changes_a_page() {
    let _clip = agg_gui::clipboard::simulate();
    let mut h = harness();
    let before = h.active_text();
    for view in [
        MarkdownView::Rendered,
        MarkdownView::Source,
        MarkdownView::Split,
    ] {
        h.state.set_markdown_view(view);
        h.settle();
        for key in [Key::Char('z'), Key::Enter, Key::Backspace, Key::Tab] {
            h.app.on_key_down(key.clone(), Modifiers::default());
            h.app.on_key_up(key, Modifiers::default());
        }
        agg_gui::clipboard::set_text("PASTED");
        for key in ['v', 'a', 'x', 'b', 'z'] {
            h.command_key(Key::Char(key), false);
        }
        h.state.open_find(true);
        *h.state.find_query_cell().borrow_mut() = "Start".into();
        h.state.find_query_changed();
        h.state.find_next();
        *h.state.find_replacement_cell().borrow_mut() = "Changed".into();
        h.state.replace_current();
        h.state.replace_all();
        h.state.close_find();
        h.settle();
        assert_eq!(h.active_text(), before, "{view:?}");
        assert!(!is_dirty(&h), "{view:?}");
    }
    h.state.toggle_line_ending();
    assert!(h.state.message().starts_with("Read-only: "));
    assert!(!is_dirty(&h), "the line ending stays");
    h.state.save_active();
    assert!(h.state.message().starts_with("cannot save: this file"));
    h.state.check_disk_now();
    assert!(h.state.active_read_only());
    assert_eq!(
        h.platform.file("/docs/Guide/index.md"),
        Some(index().into_bytes())
    );
}

//! Pictures in Markdown: a relative, `../` or absolute path in a document's image resolves
//! against the document's own folder and is read through the `Platform` (here a
//! `MemoryPlatform`), so the Rendered view and the Split view's preview show the picture
//! itself rather than the grey placeholder. A missing file stays a placeholder, and an
//! http(s) picture is never requested (a notepad does not phone home when a file opens).
//!
//! The pictures are solid magenta, a colour nothing else in the dark theme uses, so the
//! tests look for magenta pixels in the frame.
//!
//! `NOTEWELL_SNAPSHOT_DIR=dir cargo test --test ui_images` writes the rendered and split views
//! (`images-rendered-*.png`, `images-split-*.png`).

mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use agg_gui::{
    clear_remote_image_loader_on_this_thread, remote_images_in_flight_on_this_thread,
    set_remote_image_loader_on_this_thread, RemoteImageDone, RemoteImageLoader,
};
use common::{Harness, DESKTOP};
use notewell_core::samples::demo_platform;
use notewell_core::MarkdownView;

const DOC: &str = "/notes/doc.md";
const PIC_W: u32 = 48;
const PIC_H: u32 = 32;

/// A solid magenta PNG, `PIC_W` × `PIC_H`.
fn magenta_png() -> Vec<u8> {
    let rgba = [255u8, 0, 255, 255].repeat((PIC_W * PIC_H) as usize);
    agg_gui::encode_png_rgba_at_density(&rgba, PIC_W, PIC_H, 1).expect("encodes")
}

/// How many pixels of the frame are (close to) magenta.
fn magenta_pixels(pixels: &[u8]) -> usize {
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[0] > 230 && p[1] < 40 && p[2] > 230)
        .count()
}

/// The app with `DOC` holding `markdown` and the magenta picture at `/notes/img/pic.png`,
/// with `DOC` open in its default (Rendered) view.
fn harness_with(markdown: &str) -> Harness {
    let p = demo_platform();
    p.insert_file("/notes/img/pic.png", magenta_png());
    p.insert_file(DOC, markdown);
    let mut h = Harness::with_workspace(DESKTOP, p, None);
    h.open(&[DOC]);
    assert_eq!(view(&h), MarkdownView::Rendered);
    h.settle();
    h
}

fn view(h: &Harness) -> MarkdownView {
    h.state
        .workspace()
        .borrow()
        .active_document()
        .expect("open")
        .markdown_view
}

/// Most of the picture's pixels are on screen.
fn assert_shows_picture(h: &mut Harness, what: &str) {
    let pixels = h.frame();
    let seen = magenta_pixels(&pixels);
    assert!(
        seen >= (PIC_W * PIC_H / 2) as usize,
        "{what}: the picture is drawn ({seen} magenta pixels)"
    );
}

#[test]
fn the_rendered_view_shows_a_picture_beside_the_document() {
    let mut h = harness_with("# Pictures\n\n![a picture](img/pic.png)\n");
    h.snapshot("images-rendered");
    assert_shows_picture(&mut h, "a relative path");
}

#[test]
fn parent_and_absolute_paths_resolve_too() {
    let mut h = harness_with("![up](../notes/img/pic.png)\n");
    assert_shows_picture(&mut h, "a path through ..");
    let mut h = harness_with("![absolute](/notes/img/pic.png)\n");
    assert_shows_picture(&mut h, "an absolute path");
    let mut h = harness_with("![linked image](./img/pic.png)\n");
    assert_shows_picture(&mut h, "a ./ path");
}

#[test]
fn a_linked_picture_like_the_readme_hero_shows() {
    let mut h = harness_with("[![Notewell](img/pic.png)](https://example.com/)\n");
    assert_shows_picture(&mut h, "an image inside a link");
}

#[test]
fn the_split_view_preview_shows_the_picture() {
    let mut h = harness_with("# Pictures\n\n![a picture](img/pic.png)\n");
    h.state.set_markdown_view(MarkdownView::Split);
    h.settle();
    h.settle();
    assert_eq!(view(&h), MarkdownView::Split);
    h.snapshot("images-split");
    assert_shows_picture(&mut h, "the split preview");
}

#[test]
fn a_missing_picture_stays_a_placeholder() {
    let mut h = harness_with("![gone](img/missing.png)\n\nafter the picture\n");
    let pixels = h.frame();
    assert_eq!(magenta_pixels(&pixels), 0);
    assert_eq!(remote_images_in_flight_on_this_thread(), 0);
    h.state.set_markdown_view(MarkdownView::Split);
    h.settle();
    assert_eq!(magenta_pixels(&h.frame()), 0);
    assert_eq!(remote_images_in_flight_on_this_thread(), 0);
}

#[test]
fn a_file_that_is_not_a_picture_stays_a_placeholder() {
    let p = demo_platform();
    p.insert_file("/notes/img/pic.png", "not a png at all");
    p.insert_file(DOC, "![broken](img/pic.png)\n");
    let mut h = Harness::with_workspace(DESKTOP, p, None);
    h.open(&[DOC]);
    h.settle();
    assert_eq!(magenta_pixels(&h.frame()), 0);
    assert_eq!(remote_images_in_flight_on_this_thread(), 0);
}

/// Counts every load it is asked for and completes none.
struct CountingLoader(Arc<AtomicUsize>);

impl RemoteImageLoader for CountingLoader {
    fn load(&self, _url: &str, done: RemoteImageDone) {
        self.0.fetch_add(1, Ordering::SeqCst);
        done.fail();
    }
}

#[test]
fn a_web_picture_is_never_requested() {
    let asked = Arc::new(AtomicUsize::new(0));
    set_remote_image_loader_on_this_thread(Some(Arc::new(CountingLoader(Arc::clone(&asked)))));
    let mut h = harness_with(
        "![web](https://example.com/a.png)\n\n![plain](http://example.com/b.png)\n\n\
         ![local](img/pic.png)\n",
    );
    assert_shows_picture(&mut h, "the local picture beside the web ones");
    h.state.set_markdown_view(MarkdownView::Split);
    h.settle();
    h.settle();
    assert_shows_picture(&mut h, "the split preview's local picture");
    let asked = asked.load(Ordering::SeqCst);
    clear_remote_image_loader_on_this_thread();
    assert_eq!(asked, 0, "no web picture reached a loader");
    assert_eq!(remote_images_in_flight_on_this_thread(), 0);
}

#[test]
fn save_as_to_another_folder_resolves_against_the_new_one() {
    let p = demo_platform();
    p.insert_file("/other/img/pic.png", magenta_png());
    p.insert_file(DOC, "![a picture](img/pic.png)\n");
    let mut h = Harness::with_workspace(DESKTOP, p, None);
    h.open(&[DOC]);
    h.settle();
    assert_eq!(
        magenta_pixels(&h.frame()),
        0,
        "no picture beside the first path"
    );
    h.platform
        .queue_save_path(Some(std::path::PathBuf::from("/other/doc.md")));
    h.state.save_active_as();
    h.settle();
    h.settle();
    assert_shows_picture(&mut h, "the picture beside the new path");
}

/// A solid PNG of `rgba`, `PIC_W` × `PIC_H`.
fn solid_png(rgba: [u8; 4]) -> Vec<u8> {
    let pixels = rgba.repeat((PIC_W * PIC_H) as usize);
    agg_gui::encode_png_rgba_at_density(&pixels, PIC_W, PIC_H, 1).expect("encodes")
}

const PIC: &str = "/notes/img/pic.png";

/// Type one character at the end of the active document, as the source editor would.
fn type_char(h: &Harness) {
    h.append_to_active("x");
}

#[test]
fn typing_in_the_split_view_keeps_the_picture_and_reads_it_once() {
    let mut h = harness_with("# Pictures\n\n![a picture](img/pic.png)\n\ntext ");
    h.state.set_markdown_view(MarkdownView::Split);
    h.settle();
    h.settle();
    assert_shows_picture(&mut h, "the split preview before typing");
    let reads = h.platform.read_calls(PIC);
    for i in 0..4 {
        type_char(&h);
        // The very next frame rebuilds the preview: the picture is there at once.
        let seen = magenta_pixels(&h.frame());
        assert!(
            seen >= (PIC_W * PIC_H / 2) as usize,
            "keystroke {i}: the frame after it shows the picture ({seen} magenta pixels)"
        );
    }
    h.settle();
    assert_eq!(
        h.platform.read_calls(PIC),
        reads,
        "typing reads the picture no more"
    );
}

#[test]
fn a_picture_changed_on_disk_shows_its_new_pixels() {
    let mut h = harness_with("![a picture](img/pic.png)\n\ntext ");
    h.state.set_markdown_view(MarkdownView::Split);
    h.settle();
    assert_shows_picture(&mut h, "before the change");
    h.platform
        .change_externally(PIC, solid_png([0, 255, 0, 255]));
    type_char(&h);
    h.settle();
    let pixels = h.frame();
    assert_eq!(magenta_pixels(&pixels), 0, "the old pixels are gone");
    let green = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[0] < 40 && p[1] > 230 && p[2] < 40)
        .count();
    assert!(green >= (PIC_W * PIC_H / 2) as usize, "the new pixels show");
}

#[test]
fn only_regular_picture_files_are_read() {
    let p = demo_platform();
    p.insert_file("/notes/notes.txt", "text");
    p.insert_file(
        "/notes/folder.png/inside.txt",
        "a folder named like a picture",
    );
    p.insert_file(DOC, "![a](notes.txt)\n\n![b](folder.png)\n");
    let mut h = Harness::with_workspace(DESKTOP, p, None);
    h.open(&[DOC]);
    h.state.set_markdown_view(MarkdownView::Split);
    h.settle();
    assert_eq!(
        h.platform.read_calls("/notes/notes.txt"),
        0,
        "not a picture"
    );
    assert_eq!(h.platform.read_calls("/notes/folder.png"), 0, "not a file");
    assert_eq!(remote_images_in_flight_on_this_thread(), 0);
}

#[test]
fn a_picture_over_the_size_cap_is_not_read() {
    let p = demo_platform();
    let cap = notewell_core::ui::doc_images::MAX_IMAGE_BYTES as usize;
    p.insert_file("/notes/huge.png", vec![0u8; cap + 1]);
    p.insert_file(DOC, "![huge](huge.png)\n");
    let mut h = Harness::with_workspace(DESKTOP, p, None);
    h.open(&[DOC]);
    h.settle();
    assert_eq!(h.platform.read_calls("/notes/huge.png"), 0);
    assert_eq!(remote_images_in_flight_on_this_thread(), 0);
}

#[test]
fn save_as_in_the_source_view_keeps_the_editor() {
    let mut h = harness_with("![a picture](img/pic.png)\n");
    h.state.set_markdown_view(MarkdownView::Source);
    h.settle();
    let key = notewell_core::ui::editor::editor_key(&h.state);
    h.platform
        .queue_save_path(Some(std::path::PathBuf::from("/notes/renamed.md")));
    h.state.save_active_as();
    h.settle();
    assert_eq!(
        notewell_core::ui::editor::editor_key(&h.state),
        key,
        "the source editor is not rebuilt (caret, focus and scroll stay)"
    );
}

#[test]
fn a_picture_with_a_pixel_density_shows_at_its_logical_size() {
    let p = demo_platform();
    let rgba = [255u8, 0, 255, 255].repeat((PIC_W * PIC_H) as usize);
    let dense = agg_gui::encode_png_rgba_at_density(&rgba, PIC_W, PIC_H, 2).expect("encodes");
    p.insert_file(PIC, dense);
    p.insert_file(DOC, "![retina](img/pic.png)\n\ntext ");
    let mut h = Harness::with_workspace(DESKTOP, p, None);
    h.open(&[DOC]);
    h.settle();
    let logical = (PIC_W / 2 * PIC_H / 2) as usize;
    for view_name in ["rendered", "split"] {
        if view_name == "split" {
            h.state.set_markdown_view(MarkdownView::Split);
            h.settle();
            h.settle();
        }
        let seen = magenta_pixels(&h.frame());
        assert!(
            seen >= logical / 2 && seen <= logical * 2,
            "{view_name}: half the pixel size each way ({seen} magenta pixels, {logical} expected)"
        );
    }
}

#[test]
fn a_link_in_the_documents_folder_is_not_followed() {
    let p = demo_platform();
    p.insert_file(PIC, magenta_png());
    p.insert_link("/notes/img/link.png", PIC);
    p.insert_file(DOC, "![linked](img/link.png)\n\ntext ");
    let mut h = Harness::with_workspace(DESKTOP, p, None);
    h.open(&[DOC]);
    h.settle();
    assert_eq!(magenta_pixels(&h.frame()), 0, "rendered: no picture");
    h.state.set_markdown_view(MarkdownView::Split);
    h.settle();
    assert_eq!(magenta_pixels(&h.frame()), 0, "split: no picture");
    assert_eq!(h.platform.read_calls(PIC), 0);
    assert_eq!(h.platform.read_calls("/notes/img/link.png"), 0);
}

#[test]
fn a_picture_created_after_the_document_opened_shows_after_the_disk_poll() {
    use agg_gui::clock;
    use notewell_core::ui::disk_state::DISK_POLL;
    let _clock = clock::scoped_virtual(None);
    let p = demo_platform();
    p.insert_file(DOC, "![late](img/late.png)\n\ntext ");
    let mut h = Harness::with_workspace(DESKTOP, p, None);
    h.open(&[DOC]);
    h.settle();
    assert_eq!(magenta_pixels(&h.frame()), 0, "missing: a placeholder");
    h.state.check_disk_now();
    h.platform.insert_file("/notes/img/late.png", magenta_png());
    clock::advance(DISK_POLL);
    h.state.poll_disk();
    h.settle();
    h.settle();
    assert_shows_picture(&mut h, "the picture once it exists");
}

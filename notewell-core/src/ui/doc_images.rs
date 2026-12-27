//! Pictures in a Markdown document: where they come from, for the Rendered view's rich editor
//! (`rendered.rs`) and the Split view's preview (`editor.rs`).
//!
//! agg-gui's Markdown widgets ask the host for every picture. Notewell answers like this:
//!
//! - **Where.** The view's url resolver is `image_paths::image_load_url`: a relative path
//!   against the document's folder, an absolute path or a `file://` url as it stands, and
//!   nothing at all (the grey placeholder) for web pictures, network and device paths, and
//!   files that are not pictures. `image_paths.rs` says why each is refused. A document the
//!   platform holds read-only (the web demo's served docs) also shows no picture outside what
//!   is held with it, so a page cannot reach into the visitor's other files.
//! - **Through the `Platform`, from a cache.** [`DocImages`] keeps the decoded pixels of every
//!   picture it has read, keyed by path and the file's [`FileStamp`]. Each view gets it as its
//!   image provider, which agg-gui asks synchronously while laying the view out, so a view has
//!   its pictures at its first layout. That matters for the Split preview, which is a new
//!   `MarkdownView` after every keystroke: it shows the picture in the frame of the keystroke
//!   without reading or decoding the file again. A lookup costs a [`Platform::file_stamp`]
//!   (a metadata call natively); a changed stamp reads the file again, so a picture edited
//!   in another program shows its new pixels at the next rebuild.
//! - **Only regular picture files, never huge.** A file is read only when it has a stamp
//!   (the platform says it is a regular file: not a folder, device or pipe), and then with
//!   [`Platform::read_picture`], which refuses a link as the last path component (a link in
//!   the document's folder could lead to a share or a device; links in the folders above
//!   it are followed, as for the document itself) and anything over [`MAX_IMAGE_BYTES`]. Pictures decode with the viewer's decoder (PNG, JPEG, GIF,
//!   WebP, BMP, ICO, TGA, SVG), on the UI thread: for the README's 1280×800 hero PNG (545 KB) the
//!   read and decode took 4.3–4.7 ms in a release build (Windows, from a `MemoryPlatform`), once
//!   per file version and view, which does not justify a worker thread.
//! - **A missing or broken picture** is cached as such, but the disk poll looks at those
//!   entries' stamps again ([`DocImages::failed_picture_changed`], `disk_state.rs`) and has
//!   the editor area rebuilt when one changed, so a picture created after its document opened
//!   shows.
//! - **A picture whose file declares a pixel density** (a Retina screenshot) is not handed to
//!   the provider, whose contract has no density and would lay it out at its pixel size. It
//!   takes the loader path below, which carries the density, from the same cache.
//! - **The loader.** What the provider does not supply, agg-gui offers to the view's own
//!   [`RemoteImageLoader`] (so no thread or process default loader is ever asked). That
//!   loader must be `Send + Sync` while the `Platform` is a single-threaded `Rc`, so
//!   [`ImageReadQueue`] only queues the request, and [`ImageReads`], a pass-through widget
//!   around the view, completes the queue on the UI thread at its next layout: from the cache,
//!   else (the web demo) from the picture's [`Platform::published_url`] fetched through
//!   [`Platform::fetch_picture`] (the bytes are kept, so later rebuilds decode them without
//!   fetching), else as failed. Natively `published_url` is `None`, so nothing is fetched; in
//!   the tests it is `None` too except in served docs, whose pictures `MemoryPlatform` answers
//!   itself, without a request.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use agg_gui::{
    DecodedImage, DrawCtx, Event, EventResult, HAnchor, Rect, RemoteImageDone, RemoteImageLoader,
    Size, VAnchor, Widget, WidgetBase,
};

use super::image_paths::{image_load_url, path_of_load_url};
use crate::platform::{FileStamp, Platform};

/// The largest picture file read: anything bigger stays a placeholder rather than holding up
/// the UI thread while it is read and decoded.
pub const MAX_IMAGE_BYTES: u64 = 32 * 1024 * 1024;

/// The loader agg-gui hands a view's `file://` pictures to: it queues each request for
/// [`DocImages::drain`] on the UI thread (see the module header). Anything else fails at once;
/// the resolver never produces anything else, so this is a second guard against a web request.
#[derive(Default)]
pub struct ImageReadQueue {
    pending: Mutex<Vec<(String, RemoteImageDone)>>,
}

impl RemoteImageLoader for ImageReadQueue {
    fn load(&self, url: &str, done: RemoteImageDone) {
        if path_of_load_url(url).is_none() {
            done.fail();
            return;
        }
        match self.pending.lock() {
            Ok(mut pending) => pending.push((url.to_owned(), done)),
            Err(_) => done.fail(),
        }
    }
}

impl ImageReadQueue {
    /// Every queued request, oldest first, leaving the queue empty.
    fn take(&self) -> Vec<(String, RemoteImageDone)> {
        self.pending
            .lock()
            .map(|mut pending| std::mem::take(&mut *pending))
            .unwrap_or_default()
    }
}

/// One path's entry in the cache: the stamp it was read at and what it decoded to (`None`
/// when it is not a picture, too large or unreadable, so a broken file is not read again
/// until it changes).
struct Cached {
    stamp: Option<FileStamp>,
    picture: Option<Rc<DecodedImage>>,
}

/// What lives as long as the views of one document: the cache, the queue, the fetched bytes.
struct Inner {
    doc_path: Option<PathBuf>,
    platform: Rc<dyn Platform>,
    cache: RefCell<HashMap<PathBuf, Cached>>,
    /// Bytes of published pictures fetched over http (the web demo), by path; written by the
    /// fetch's completion, which may run on another thread.
    fetched: Arc<Mutex<HashMap<PathBuf, Vec<u8>>>>,
    queue: Arc<ImageReadQueue>,
}

/// The pictures of one document's Markdown views (see the module header). Cloning shares the
/// cache; the editor area makes one per build, so the Split preview's rebuilds share it.
#[derive(Clone)]
pub struct DocImages {
    inner: Rc<Inner>,
}

impl DocImages {
    /// Pictures for the document at `doc_path` (`None` while it is unsaved), read through
    /// `platform`.
    pub fn new(doc_path: Option<PathBuf>, platform: Rc<dyn Platform>) -> DocImages {
        DocImages {
            inner: Rc::new(Inner {
                doc_path,
                platform,
                cache: RefCell::new(HashMap::new()),
                fetched: Arc::new(Mutex::new(HashMap::new())),
                queue: Arc::new(ImageReadQueue::default()),
            }),
        }
    }

    /// The view's url resolver: `image_paths::image_load_url`, confined for a document the
    /// platform holds read-only (see the module header).
    pub fn resolver(&self) -> impl Fn(&str) -> String + 'static {
        let doc_path = self.inner.doc_path.clone();
        let platform = Rc::clone(&self.inner.platform);
        move |url| {
            let held = |path: &Path| platform.read_only_reason(path).is_some();
            let url = image_load_url(doc_path.as_deref(), url);
            let outside = doc_path.as_deref().is_some_and(held)
                && path_of_load_url(&url).is_some_and(|picture| !held(picture));
            if outside {
                return String::new();
            }
            url
        }
    }

    /// The view's image provider: the cached pixels of a picture that declares no pixel
    /// density, read and decoded on a miss.
    pub fn provider(&self) -> impl Fn(&str) -> Option<(Vec<u8>, u32, u32)> + 'static {
        let images = self.clone();
        move |url| {
            let picture = images.picture(path_of_load_url(url)?)?;
            (picture.density == 1).then(|| (picture.rgba.clone(), picture.width, picture.height))
        }
    }

    /// The view's own loader (see [`ImageReadQueue`]).
    pub fn loader(&self) -> Arc<dyn RemoteImageLoader> {
        Arc::clone(&self.inner.queue) as Arc<dyn RemoteImageLoader>
    }

    /// Wrap `child` (the view) in the widget that serves its queued requests.
    pub fn reads(&self, child: Box<dyn Widget>) -> ImageReads {
        ImageReads::new(self.clone(), child)
    }

    /// The decoded picture at `path`: from the cache while the file's stamp is unchanged,
    /// else read through the platform (only a regular file within [`MAX_IMAGE_BYTES`]) or
    /// taken from the fetched bytes of a published picture.
    pub fn picture(&self, path: &Path) -> Option<Rc<DecodedImage>> {
        let inner = &self.inner;
        let stamp = inner.platform.file_stamp(path);
        if let Some(cached) = inner.cache.borrow().get(path) {
            // Without a stamp (no file) a picture fetched since may be waiting.
            if cached.stamp == stamp && (stamp.is_some() || cached.picture.is_some()) {
                return cached.picture.clone();
            }
        }
        let bytes = match stamp {
            Some(_) => inner.platform.read_picture(path, MAX_IMAGE_BYTES).ok(),
            None => inner
                .fetched
                .lock()
                .ok()
                .and_then(|fetched| fetched.get(path).cloned()),
        };
        let picture = bytes
            .filter(|b| b.len() as u64 <= MAX_IMAGE_BYTES)
            .and_then(|b| {
                crate::picture::decode_raster(crate::image_format::identify(path, &b), &b)
            })
            .map(Rc::new);
        inner.cache.borrow_mut().insert(
            path.to_path_buf(),
            Cached {
                stamp,
                picture: picture.clone(),
            },
        );
        picture
    }

    /// True when a picture this cache holds as missing or failed has a different stamp now
    /// (created, replaced or fixed since): the view's own image cache still holds the
    /// placeholder, so the editor area is rebuilt (`AppState::poll_disk`). Only the failed
    /// entries are looked at.
    pub fn failed_picture_changed(&self) -> bool {
        let inner = &self.inner;
        let failed: Vec<(PathBuf, Option<FileStamp>)> = inner
            .cache
            .borrow()
            .iter()
            .filter(|(_, cached)| cached.picture.is_none())
            .map(|(path, cached)| (path.clone(), cached.stamp))
            .collect();
        failed
            .iter()
            .any(|(path, stamp)| inner.platform.file_stamp(path) != *stamp)
    }

    /// A handle that does not keep the pictures alive (see [`WeakDocImages`]).
    pub fn downgrade(&self) -> WeakDocImages {
        WeakDocImages(Rc::downgrade(&self.inner))
    }

    /// Complete every queued request (see the module header). Returns how many it took.
    pub fn drain(&self) -> usize {
        let pending = self.inner.queue.take();
        let count = pending.len();
        for (url, done) in pending {
            match path_of_load_url(&url) {
                Some(path) => self.complete(path, done),
                None => done.fail(),
            }
        }
        count
    }

    /// Complete one request for the picture at `path`.
    fn complete(&self, path: &Path, done: RemoteImageDone) {
        if let Some(picture) = self.picture(path) {
            let DecodedImage {
                rgba,
                width,
                height,
                density,
            } = (*picture).clone();
            done.deliver_rgba_at_density(rgba, width, height, density);
            return;
        }
        let published = match self.inner.platform.file_stamp(path) {
            None => self.inner.platform.published_url(path),
            Some(_) => None,
        };
        let Some(url) = published else {
            done.fail();
            return;
        };
        let fetched = Arc::clone(&self.inner.fetched);
        let key = path.to_path_buf();
        let arrived = move |result: Result<Vec<u8>, String>| match result {
            Ok(bytes) if bytes.len() as u64 <= MAX_IMAGE_BYTES => {
                done.deliver_bytes(&bytes);
                if let Ok(mut fetched) = fetched.lock() {
                    fetched.insert(key, bytes);
                }
            }
            _ => done.fail(),
        };
        let platform = &self.inner.platform;
        platform.fetch_picture(path, url, MAX_IMAGE_BYTES, Box::new(arrived));
    }
}

/// A [`DocImages`] that lives only as long as its views: what `AppState` keeps to look for
/// failed pictures that changed on disk.
#[derive(Clone)]
pub struct WeakDocImages(std::rc::Weak<Inner>);

impl WeakDocImages {
    /// The pictures, while a view still holds them.
    pub fn upgrade(&self) -> Option<DocImages> {
        self.0.upgrade().map(|inner| DocImages { inner })
    }
}

/// A pass-through widget around a Markdown view that serves the view's queued picture
/// requests ([`DocImages::drain`]) on the UI thread, before and after the view lays out: a
/// request the view makes while laying out is answered in the same frame, one made while
/// painting at the next frame (agg-gui keeps drawing while a picture is loading).
pub struct ImageReads {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    base: WidgetBase,
    images: DocImages,
}

impl ImageReads {
    fn new(images: DocImages, child: Box<dyn Widget>) -> ImageReads {
        let mut base = WidgetBase::new();
        base.h_anchor = HAnchor::STRETCH;
        base.v_anchor = VAnchor::STRETCH;
        ImageReads {
            bounds: Rect::default(),
            children: vec![child],
            base,
            images,
        }
    }
}

impl Widget for ImageReads {
    crate::widget_common!("ImageReads");

    fn layout(&mut self, available: Size) -> Size {
        self.images.drain();
        if let Some(child) = self.children.first_mut() {
            let size = child.layout(available);
            child.set_bounds(Rect::new(0.0, 0.0, size.width, size.height));
        }
        self.images.drain();
        available
    }

    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}

    fn on_event(&mut self, _event: &Event) -> EventResult {
        EventResult::Ignored
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::MemoryPlatform;

    fn png(density: u32) -> Vec<u8> {
        let rgba = [1u8, 2, 3, 255].repeat(4 * 2);
        agg_gui::encode_png_rgba_at_density(&rgba, 4, 2, density).expect("encodes")
    }

    fn images(platform: &Rc<MemoryPlatform>) -> DocImages {
        DocImages::new(
            Some(PathBuf::from("/d/doc.md")),
            Rc::clone(platform) as Rc<dyn Platform>,
        )
    }

    #[test]
    fn markdown_resolves_and_decodes_tga() {
        let tga = [
            0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 0, 24, 32, 3, 2, 1,
        ];
        let platform = Rc::new(MemoryPlatform::new().with_file("/d/sprite.TGA", tga));
        let images = images(&platform);
        let url = image_load_url(Some(Path::new("/d/doc.md")), "sprite.TGA");
        assert_eq!(images.provider()(&url), Some((vec![1, 2, 3, 255], 1, 1)));
    }

    #[test]
    fn a_picture_is_read_once_per_version() {
        let platform = Rc::new(MemoryPlatform::new().with_file("/d/a.png", png(1)));
        let images = images(&platform);
        let provide = images.provider();
        let url = image_load_url(Some(Path::new("/d/doc.md")), "a.png");
        let (rgba, w, h) = provide(&url).expect("provided");
        assert_eq!((w, h, &rgba[..4]), (4, 2, &[1u8, 2, 3, 255][..]));
        assert!(provide(&url).is_some());
        assert_eq!(platform.read_calls("/d/a.png"), 1);
        platform.touch("/d/a.png");
        assert!(provide(&url).is_some());
        assert_eq!(
            platform.read_calls("/d/a.png"),
            2,
            "a new stamp reads again"
        );
    }

    #[test]
    fn a_broken_or_missing_picture_is_not_read_again() {
        let platform = Rc::new(MemoryPlatform::new().with_file("/d/a.png", "junk"));
        let images = images(&platform);
        assert!(images.picture(Path::new("/d/a.png")).is_none());
        assert!(images.picture(Path::new("/d/a.png")).is_none());
        assert_eq!(platform.read_calls("/d/a.png"), 1);
        assert!(images.picture(Path::new("/d/none.png")).is_none());
        assert_eq!(platform.read_calls("/d/none.png"), 0, "no stamp, no read");
    }

    #[test]
    fn a_picture_with_a_density_is_left_to_the_loader() {
        let platform = Rc::new(MemoryPlatform::new().with_file("/d/a.png", png(2)));
        let images = images(&platform);
        let url = image_load_url(Some(Path::new("/d/doc.md")), "a.png");
        assert!(images.provider()(&url).is_none());
        let picture = images.picture(Path::new("/d/a.png")).expect("decodes");
        assert_eq!(picture.density, 2);
    }
}

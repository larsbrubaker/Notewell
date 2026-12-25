//! Fetching the docs the page's url asks for (`?docs=/project/guide/&open=page.md`) before the
//! app starts, and their pictures while it runs. What can be decided without a browser (what the
//! url may ask for, the manifest, the limits) is in `notewell_core::served_docs`; this file reads
//! the query string, makes the requests and hands their bytes over as they arrive.
//!
//! Every request is for a path on this site (the core checked it), with mode `same-origin` and
//! `redirect: error`, so the browser fails one that leads anywhere else. A response is read as a
//! stream and given up at its limit. Cache mode `no-cache` has the browser ask the server whether
//! its stored copy is still current, so a copy stored before a deploy is not shown after it.
//!
//! [`DEADLINE_MS`] is the time for the manifest and all pages together, and for each picture.
//! The pages are fetched and read side by side, so one that hangs costs the wait but not the
//! others: at the deadline every page that is complete is kept.
//!
//! Until the app starts, `web/src/main.ts` shows that the docs are loading in an element that
//! [`remove_loading_notice`] takes away. While that element is there, main.ts also shows an
//! uncaught error, which a panic here ends in, as a boot failure.

use std::cell::RefCell;
use std::rc::Rc;

use agg_gui_web_shell::web_sys;
use notewell_core::platform::PictureDone;
use notewell_core::served_docs::{
    load, DocsRequest, DocsStart, LimitedBody, Manifest, PageIntake, MAX_MANIFEST_BYTES, TOO_LATE,
};
use notewell_core::MemoryPlatform;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{future_to_promise, spawn_local, JsFuture};

/// How long the manifest and all pages together may take, and one picture, in milliseconds.
const DEADLINE_MS: i32 = 15_000;

/// The `id` of the notice in `web/index.html` that says the docs are loading.
const LOADING_ID: &str = "notewell-loading";

/// What the page's url asks for (`DocsRequest::from_query`); `None` for the plain demo.
pub fn requested() -> Option<Result<DocsRequest, String>> {
    let search = web_sys::window()?.location().search().ok()?;
    DocsRequest::from_query(&search)
}

/// Take away the notice that the docs are loading, if it is there.
pub fn remove_loading_notice() {
    let document = web_sys::window().and_then(|window| window.document());
    if let Some(notice) = document.and_then(|d| d.get_element_by_id(LOADING_ID)) {
        notice.remove();
    }
}

/// Fetch the docs of `request` into `files`; an error is a sentence for the status bar.
pub async fn fetch_docs(
    request: Result<DocsRequest, String>,
    files: &MemoryPlatform,
) -> Result<DocsStart, String> {
    let request = request?;
    let deadline = Rc::new(Deadline::start().ok_or("Could not open the docs: no way to fetch")?);
    let manifest = fetch_file(&request.manifest_url(), MAX_MANIFEST_BYTES, &deadline)
        .await
        .map_err(|why| format!("Could not open the docs: their manifest {why}"))?;
    let manifest = Manifest::parse(&manifest)?;
    let intake = Rc::new(RefCell::new(PageIntake::new(&manifest)));
    let pages = js_sys::Array::new();
    for (page, path) in manifest.pages().iter().enumerate() {
        let url = request.page_url(path);
        let (deadline, intake) = (Rc::clone(&deadline), Rc::clone(&intake));
        pages.push(&future_to_promise(async move {
            let read = read(&url, &deadline, |piece| {
                intake.borrow_mut().push(page, piece)
            });
            match read.await {
                Ok(()) => intake.borrow_mut().finish(page),
                Err(why) => intake.borrow_mut().fail(page, why),
            }
            Ok(JsValue::UNDEFINED)
        }));
    }
    // Every page settles: it completes, fails, or is aborted at the deadline.
    let _ = JsFuture::from(js_sys::Promise::all(&pages)).await;
    let arrived = intake.replace(PageIntake::default());
    load(files, &request, &manifest, arrived)
}

/// Fetch a picture of the docs from `url`, a path on this site, at most `cap` bytes, and hand
/// `done` the outcome.
pub fn fetch_picture(url: String, cap: u64, done: PictureDone) {
    spawn_local(async move {
        let limit = usize::try_from(cap).unwrap_or(usize::MAX);
        let result = match Deadline::start() {
            Some(deadline) => fetch_file(&url, limit, &deadline).await,
            None => Err("could not be fetched".to_owned()),
        };
        done(result);
    });
}

/// The whole file at `url`, at most `limit` bytes, or why not (worded to follow its name).
async fn fetch_file(url: &str, limit: usize, deadline: &Deadline) -> Result<Vec<u8>, String> {
    let mut body = LimitedBody::new(limit);
    read(url, deadline, |piece| body.push(piece)).await?;
    Ok(body.into_bytes())
}

/// Request `url`, a path on this site, and hand `keep` the body piece by piece. Stops at the
/// first piece `keep` refuses, with its reason.
async fn read(
    url: &str,
    deadline: &Deadline,
    mut keep: impl FnMut(&[u8]) -> Result<(), String>,
) -> Result<(), String> {
    let init = web_sys::RequestInit::new();
    init.set_mode(web_sys::RequestMode::SameOrigin);
    init.set_redirect(web_sys::RequestRedirect::Error);
    // GitHub Pages lets a stored copy be used unasked for ten minutes, so after a deploy an old
    // manifest would hide new pages. An unchanged file still costs only a 304.
    init.set_cache(web_sys::RequestCache::NoCache);
    init.set_signal(Some(&deadline.controller.signal()));
    let request = deadline.window.fetch_with_str_and_init(url, &init);
    let response: web_sys::Response = JsFuture::from(request)
        .await
        .and_then(JsCast::dyn_into)
        .map_err(|_| deadline.why())?;
    if !response.ok() {
        return Err(format!("answered HTTP {}", response.status()));
    }
    // A response without a body is an empty file.
    let Some(stream) = response.body() else {
        return Ok(());
    };
    let reader = web_sys::ReadableStreamDefaultReader::new(&stream).map_err(|_| deadline.why())?;
    loop {
        let step = JsFuture::from(reader.read())
            .await
            .map_err(|_| deadline.why())?;
        let step: web_sys::ReadableStreamReadResult = step.unchecked_into();
        if step.get_done().unwrap_or(true) {
            return Ok(());
        }
        let piece = js_sys::Uint8Array::new(&step.get_value()).to_vec();
        if let Err(why) = keep(&piece) {
            // Ends the download. The future handles the promise's outcome, so dropping it
            // leaves no unhandled rejection.
            drop(JsFuture::from(reader.cancel()));
            return Err(why);
        }
    }
}

/// Aborts every request made with its signal once [`DEADLINE_MS`] have passed; dropping it
/// stops the clock.
struct Deadline {
    window: web_sys::Window,
    controller: web_sys::AbortController,
    timer: i32,
    /// Kept so the timer's callback lives as long as the timer.
    _on_time: Closure<dyn FnMut()>,
}

impl Deadline {
    /// `None` in a browser without what it takes.
    fn start() -> Option<Deadline> {
        let window = web_sys::window()?;
        let controller = web_sys::AbortController::new().ok()?;
        let expired = controller.clone();
        let on_time = Closure::<dyn FnMut()>::new(move || expired.abort());
        let timer = window
            .set_timeout_with_callback_and_timeout_and_arguments_0(
                on_time.as_ref().unchecked_ref(),
                DEADLINE_MS,
            )
            .ok()?;
        Some(Deadline {
            window,
            controller,
            timer,
            _on_time: on_time,
        })
    }

    /// Why a request failed: the deadline, or anything else the browser does not tell apart.
    fn why(&self) -> String {
        if self.controller.signal().aborted() {
            TOO_LATE.to_owned()
        } else {
            "could not be fetched".to_owned()
        }
    }
}

impl Drop for Deadline {
    fn drop(&mut self) {
        self.window.clear_timeout_with_handle(self.timer);
    }
}

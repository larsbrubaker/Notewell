//! The rules of the docs the web demo opens from its url (`served_docs.rs`), without a browser:
//! what a query string and a manifest may ask for, hostile ones included, how the fetched pages
//! land in the `MemoryPlatform`, where links and pictures lead, and that nothing writes to the
//! docs or makes one of their documents editable (opening, reloading, restoring a session).

use std::io;
use std::path::{Path, PathBuf};

use notewell_core::platform::LinkTarget;
use notewell_core::served_docs::{
    load, DocsRequest, DocsStart, LimitedBody, Manifest, PageIntake, MAX_MANIFEST_BYTES, MAX_PAGES,
    MAX_PAGE_BYTES, MAX_TOTAL_BYTES, TOO_LARGE, TOO_LATE,
};
use notewell_core::{Document, MemoryPlatform, Platform, SaveError, Workspace};

const QUERY: &str = "?docs=/agg-gui/guide/&open=getting-started.md";
const MANIFEST: &str = r##"{
    "title": "agg-gui guide",
    "future": {"ignored": true},
    "pages": [
        {"path": "index.md", "title": "Overview", "extra": 1},
        {"path": "getting-started.md"},
        {"path": "widgets/button.md"}
    ]
}"##;
const ROOT: &str = "/docs/agg-gui guide";

fn request(query: &str) -> DocsRequest {
    DocsRequest::from_query(query)
        .expect("asks for docs")
        .expect("accepted")
}

fn manifest(json: &str) -> Manifest {
    Manifest::parse(json.as_bytes()).expect("a manifest")
}

/// Every page of `manifest` fetched, holding its own path.
fn all_pages(manifest: &Manifest) -> PageIntake {
    let mut intake = PageIntake::new(manifest);
    for (i, path) in manifest.pages().iter().enumerate() {
        intake
            .push(i, format!("# {path}\n").as_bytes())
            .expect("fits");
        intake.finish(i);
    }
    intake
}

fn loaded(query: &str) -> (MemoryPlatform, DocsStart) {
    let platform = MemoryPlatform::new();
    let manifest = manifest(MANIFEST);
    let pages = all_pages(&manifest);
    let start = load(&platform, &request(query), &manifest, pages).expect("loads");
    (platform, start)
}

fn page(name: &str) -> PathBuf {
    PathBuf::from(format!("{ROOT}/{name}"))
}

#[test]
fn a_query_without_docs_asks_for_nothing() {
    for query in ["", "?", "?open=index.md", "?doc=/a/", "?xdocs=/a/&v=1"] {
        assert_eq!(DocsRequest::from_query(query), None, "{query}");
    }
}

#[test]
fn a_site_folder_gives_urls_on_this_site() {
    let asked = request(QUERY);
    assert_eq!(asked.manifest_url(), "/agg-gui/guide/manifest.json");
    assert_eq!(asked.page_url("a/b.md"), "/agg-gui/guide/a/b.md");
    let escaped = request("docs=%2Fagg-gui%2Fguide%2F&docs=//evil.example/");
    assert_eq!(escaped.manifest_url(), "/agg-gui/guide/manifest.json");
    assert_eq!(request("?docs=/").manifest_url(), "/manifest.json");
}

#[test]
fn a_folder_that_could_leave_the_site_is_refused() {
    let long = format!("/{}/", "a".repeat(600));
    let hostile = [
        "",
        "guide/",
        "/guide",
        "//evil.example/",
        "//",
        "///a/",
        "/%2Fevil.example/",
        "%2F%2Fevil.example%2F",
        "https://evil.example/",
        "https:/evil.example/",
        "javascript:alert(1)/",
        "/a//b/",
        "/a/../b/",
        "/a/%2e%2E/b/",
        "/a/%252e%252e/b/",
        "/./a/",
        "/\\evil.example/",
        "/%5Cevil.example/",
        "/a/?x=/",
        "/a%3Fx/",
        "/a%23x/",
        "/a%00/",
        "/a%0A/",
        "/a%09b/",
        "/a%/",
        "/a%zz/",
        "/a%+1/",
        "/%C3%A9/",
        "/a%FF/",
        "/user@host/",
        "/a b/",
        "/a+b/",
        &long,
    ];
    for docs in hostile {
        let asked = DocsRequest::from_query(&format!("?docs={docs}"));
        assert!(matches!(asked, Some(Err(_))), "{docs:?} gave {asked:?}");
    }
}

#[test]
fn a_manifest_keeps_only_pages_below_the_folder() {
    let hostile = [
        "/etc/passwd",
        "//evil.example/a.md",
        "https://evil.example/a.md",
        "../a.md",
        "a/../../b.md",
        "./a.md",
        "a//b.md",
        "a/",
        "",
        "a\\b.md",
        "a.md?x=1",
        "a.md#x",
        "%2e%2e/a.md",
        "a b.md",
        "a\u{0}.md",
    ];
    let mut paths: Vec<_> = hostile
        .iter()
        .map(|path| serde_json::json!({ "path": path }))
        .collect();
    paths.push(serde_json::json!({"path": "ok.md"}));
    paths.push(serde_json::json!({"path": "ok.md"}));
    let json = serde_json::json!({"title": "T", "pages": paths}).to_string();
    let kept = manifest(&json);
    assert_eq!(kept.pages(), ["ok.md"]);
    let start = load(
        &MemoryPlatform::new(),
        &request("?docs=/a/"),
        &kept,
        all_pages(&kept),
    )
    .expect("the good page loads");
    let left_out = format!("Left out {} pages", hostile.len());
    assert!(start.notice.contains(&left_out), "{}", start.notice);
}

#[test]
fn a_broken_or_oversized_manifest_is_refused() {
    let pages = |n: usize| {
        let pages: Vec<_> = (0..n)
            .map(|i| serde_json::json!({ "path": format!("{i}.md") }))
            .collect();
        serde_json::json!({ "pages": pages }).to_string()
    };
    assert_eq!(manifest(&pages(MAX_PAGES)).pages().len(), MAX_PAGES);
    let bad = [
        String::new(),
        "<!doctype html>".to_owned(),
        "[]".to_owned(),
        "{}".to_owned(),
        r#"{"pages": []}"#.to_owned(),
        r#"{"pages": [{"path": "../a.md"}]}"#.to_owned(),
        r#"{"pages": [{"title": "no path"}]}"#.to_owned(),
        pages(MAX_PAGES + 1),
        format!("{MANIFEST}{}", " ".repeat(MAX_MANIFEST_BYTES)),
    ];
    for json in bad {
        let short: String = json.chars().take(40).collect();
        assert!(Manifest::parse(json.as_bytes()).is_err(), "{short}");
    }
}

#[test]
fn the_named_page_opens_in_a_folder_named_for_the_title() {
    let (platform, start) = loaded(QUERY);
    assert_eq!(
        start.open,
        [PathBuf::from(ROOT), page("getting-started.md")]
    );
    assert_eq!(start.notice, "");
    assert_eq!(platform.file_paths().len(), 3);
    assert_eq!(platform.served_docs_root(), Some(PathBuf::from(ROOT)));
    let (_, start) = loaded("?docs=/agg-gui/guide/");
    assert_eq!(start.open[1], page("index.md"), "the first page by default");
}

#[test]
fn a_title_that_is_no_folder_name_is_cleaned_or_replaced() {
    let folder = |title: &str| {
        let json = serde_json::json!({"title": title, "pages": [{"path": "a.md"}]}).to_string();
        let manifest = manifest(&json);
        let start = load(
            &MemoryPlatform::new(),
            &request("?docs=/x/guide/"),
            &manifest,
            all_pages(&manifest),
        );
        start.expect("loads").open[0].clone()
    };
    for (title, name) in [
        ("", "guide"),
        ("..", "guide"),
        ("../../notewell", "-..-notewell"),
        ("a/b\\c\n", "a-b-c"),
        ("Größe & Co.", "Größe & Co"),
        ("\u{202e}", "guide"),
    ] {
        assert_eq!(folder(title), Path::new("/docs").join(name), "{title:?}");
    }
}

#[test]
fn an_unknown_or_invalid_page_falls_back_to_the_first_with_a_message() {
    for open in [
        "nope.md",
        "../../etc/passwd",
        "%2e%2e/a.md",
        "//evil.example/a.md",
    ] {
        let (_, start) = loaded(&format!("?docs=/agg-gui/guide/&open={open}"));
        assert_eq!(start.open[1], page("index.md"), "{open}");
        assert!(start.notice.contains("showing index.md"), "{open}");
    }
}

#[test]
fn a_page_that_fails_does_not_lose_the_rest() {
    let platform = MemoryPlatform::new();
    let manifest = manifest(MANIFEST);
    let mut pages = PageIntake::new(&manifest);
    pages.push(0, b"# index").expect("fits");
    pages.finish(0);
    pages.fail(1, "answered HTTP 404".to_owned());
    // The third never finishes.
    pages.push(2, b"# but").expect("fits");
    let start = load(&platform, &request(QUERY), &manifest, pages).expect("loads");
    assert_eq!(start.open[1], page("index.md"));
    assert!(start
        .notice
        .contains("getting-started.md could not be loaded"));
    assert!(start.notice.contains("answered HTTP 404"));
    assert_eq!(platform.file_paths(), [format!("{ROOT}/index.md")]);

    assert!(
        start.notice.contains("2 pages left out"),
        "{}",
        start.notice
    );

    let mut all_failed = PageIntake::new(&manifest);
    for i in 0..manifest.pages().len() {
        all_failed.fail(i, "answered HTTP 500".to_owned());
    }
    let platform = MemoryPlatform::new();
    let err = load(&platform, &request(QUERY), &manifest, all_failed).expect_err("nothing to show");
    assert!(err.contains("answered HTTP 500"), "{err}");
    assert_eq!(platform.served_docs_root(), None);
}

/// A manifest of `n` pages.
fn numbered(n: usize) -> Manifest {
    let list: Vec<_> = (0..n)
        .map(|i| serde_json::json!({ "path": format!("{i}.md") }))
        .collect();
    manifest(&serde_json::json!({ "pages": list }).to_string())
}

#[test]
fn pages_arriving_in_pieces_side_by_side_keep_their_own_bytes() {
    let mut intake = PageIntake::new(&numbered(3));
    for (page, piece) in [(1, "b1"), (0, "a1"), (1, "b2"), (2, "c1"), (0, "a2")] {
        intake.push(page, piece.as_bytes()).expect("fits");
    }
    intake.finish(0);
    intake.finish(1);
    // Page 2 hangs, and a late failure does not undo a finished page.
    intake.fail(0, "late".to_owned());
    let results = intake.into_results();
    assert_eq!(results[0], ("0.md".to_owned(), Ok(b"a1a2".to_vec())));
    assert_eq!(results[1], ("1.md".to_owned(), Ok(b"b1b2".to_vec())));
    assert_eq!(results[2], ("2.md".to_owned(), Err(TOO_LATE.to_owned())));
}

#[test]
fn a_page_stops_at_its_limit() {
    let mut intake = PageIntake::new(&numbered(2));
    let half = vec![b'x'; MAX_PAGE_BYTES / 2];
    intake.push(0, &half).expect("fits");
    intake.push(0, &half).expect("exactly the limit fits");
    assert_eq!(intake.push(0, b"x"), Err(TOO_LARGE.to_owned()));
    assert!(intake.push(0, b"").is_err(), "it stays refused");
    intake.finish(0);
    intake.finish(1);
    let results = intake.into_results();
    assert_eq!(results[0].1, Err(TOO_LARGE.to_owned()));
    assert_eq!(results[1].1, Ok(Vec::new()));

    let mut body = LimitedBody::new(3);
    body.push(b"ab").expect("fits");
    assert_eq!(body.push(b"cd"), Err(TOO_LARGE.to_owned()));
    body.push(b"c").expect("the refused piece was not kept");
    assert_eq!(body.into_bytes(), b"abc");
}

#[test]
fn the_running_total_counts_unfinished_pages_and_forgets_failed_ones() {
    let fit = MAX_TOTAL_BYTES / MAX_PAGE_BYTES;
    let mut intake = PageIntake::new(&numbered(fit + 2));
    let full = vec![b'x'; MAX_PAGE_BYTES];
    for page in 0..fit {
        intake.push(page, &full).expect("within the total");
    }
    assert_eq!(intake.push(fit, b"x"), Err(TOO_LARGE.to_owned()));
    intake.fail(0, "answered badly".to_owned());
    intake
        .push(fit + 1, &full)
        .expect("page 0 gave its share back");
    for page in 0..fit + 2 {
        intake.finish(page);
    }
    let kept = intake.into_results();
    assert_eq!(kept.iter().filter(|(_, r)| r.is_ok()).count(), fit);
}

#[test]
fn links_open_loaded_pages_and_web_addresses_only() {
    let (platform, _) = loaded(QUERY);
    let to = |name: &str, heading: Option<&str>| LinkTarget::Page {
        path: page(name),
        heading: heading.map(str::to_owned),
    };
    let from = |name: &str, url: &str| platform.link_target(&page(name), url);
    assert_eq!(
        from("index.md", "getting-started.md"),
        to("getting-started.md", None)
    );
    assert_eq!(
        from("index.md", "./widgets/button.md#the-label"),
        to("widgets/button.md", Some("the-label"))
    );
    assert_eq!(
        from("widgets/button.md", "../index.md?x=1#gr%C3%B6%C3%9Fe"),
        to("index.md", Some("größe"))
    );
    assert_eq!(
        from("widgets/button.md", "#top"),
        to("widgets/button.md", Some("top"))
    );
    for url in ["https://example.com/a?b#c", "HTTP://example.com"] {
        assert_eq!(from("index.md", url), LinkTarget::Web(url.to_owned()));
    }
    let long = "a".repeat(5000);
    for url in [
        "javascript:alert(1)",
        " JavaScript:alert(1)",
        "java\nscript:alert(1)",
        "data:text/html,x",
        "file:///etc/passwd",
        "mailto:a@example.com",
        "//evil.example/a.md",
        "/agg-gui/guide/index.md",
        "\\\\host\\share",
        "https:evil",
        "https:///evil",
        "https://a b",
        "../index.md",
        "widgets/../../index.md",
        "%2e%2e/index.md",
        "widgets%2Fbutton.md",
        "missing.md",
        "widgets/",
        "a%ZZ.md",
        &long,
    ] {
        let target = from("index.md", url);
        assert!(
            matches!(target, LinkTarget::Refused(_)),
            "{url:?}: {target:?}"
        );
    }
}

#[test]
fn a_document_outside_the_docs_keeps_the_defaults() {
    let (platform, _) = loaded(QUERY);
    platform.insert_file("/notewell/README.md", "[a](index.md)");
    platform.insert_file("/docs/agg-gui guide 2/x.md", "x");
    for path in ["/notewell/README.md", "/docs/agg-gui guide 2/x.md"] {
        let path = Path::new(path);
        assert_eq!(
            platform.link_target(path, "https://example.com"),
            LinkTarget::Nothing
        );
        assert_eq!(platform.read_only_reason(path), None);
        assert_eq!(platform.published_url(&path.with_extension("png")), None);
        platform.write_file(path, b"edited").expect("writable");
    }
    let doc = Document::open(&platform, Path::new("/notewell/README.md")).expect("opens");
    assert!(!doc.is_read_only());
}

#[test]
fn pictures_come_from_the_served_folder() {
    let (platform, _) = loaded(QUERY);
    let url = |path: &str| platform.published_url(Path::new(path));
    assert_eq!(
        url("/docs/agg-gui guide/img/a.PNG").as_deref(),
        Some("/agg-gui/guide/img/a.PNG")
    );
    assert_eq!(url("/docs/agg-gui guide/index.md"), None, "not a picture");
    assert_eq!(url("/docs/agg-gui guide/../../a.png"), None);
    assert_eq!(url("/docs/agg-gui guide/a b.png"), None);
    assert_eq!(url("/a.png"), None);
}

#[test]
fn nothing_writes_into_the_docs() {
    let (platform, _) = loaded(QUERY);
    let before = platform.file(page("index.md"));
    let index = page("index.md");
    let dotted = page("widgets/../index.md");
    for path in [&index, &dotted, &page("new.md")] {
        let err = platform.write_file(path, b"x").expect_err("refused");
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        let err = platform.create_new_file(path, b"x").expect_err("refused");
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
    }
    assert_eq!(platform.file(&index), before);
    assert_eq!(platform.file(page("new.md")), None);

    let mut doc = Document::open(&platform, &index).expect("opens");
    assert!(doc.is_read_only());
    let reason = doc.read_only_reason().expect("a reason");
    assert_eq!(
        reason,
        "this file is part of the \"agg-gui guide\" docs on this site"
    );
    assert!(matches!(doc.save(&platform), Err(SaveError::ReadOnly(_))));
    assert!(matches!(
        doc.save_as(&platform, &index),
        Err(SaveError::ReadOnly(_))
    ));
    // Another document cannot be saved over a page either.
    let mut other = Document::new_untitled(1);
    other.set_text("mine".to_owned());
    assert!(matches!(
        other.save_as(&platform, &index),
        Err(SaveError::Io(_))
    ));
    assert_eq!(platform.file(&index), before);
}

#[test]
fn a_reload_and_a_restored_session_stay_read_only() {
    let (platform, start) = loaded(QUERY);
    let mut ws = Workspace::new();
    assert!(ws.open_paths(&platform, &start.open).is_empty());
    let read_only = |ws: &Workspace| ws.active_document().expect("open").is_read_only();
    platform.change_externally(&start.open[1], "# Changed\n");
    assert_eq!(ws.check_disk(&platform).reloaded, ["getting-started.md"]);
    assert_eq!(ws.active_document().expect("open").text(), "# Changed\n");
    assert!(read_only(&ws), "after the disk poll's reload");
    platform.change_externally(&start.open[1], "# Again\n");
    ws.reload_from_disk(&platform, 0).expect("reloads");
    assert!(read_only(&ws), "after a reload by hand");

    let json = ws.to_session_json();
    assert!(read_only(&Workspace::restore(&platform, &json)));
    // Unsaved text kept for a page (from an app without the docs' rules) comes back beside it.
    let mut edited: serde_json::Value = serde_json::from_str(&json).expect("json");
    edited["tabs"][0]["unsaved_text"] = "mine".into();
    let ws = Workspace::restore(&platform, &edited.to_string());
    assert_eq!(ws.len(), 2);
    assert_eq!(ws.document(0).expect("page").text(), "# Again\n");
    assert!(ws.document(0).expect("page").is_read_only());
    assert!(ws.document(1).expect("edits").is_untitled());
}

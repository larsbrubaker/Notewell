//! Language detection and the syntax highlighter: spans are always valid (sorted, disjoint, on
//! char boundaries) even for random multi-byte text, and the main token classes come out right
//! for a sample of languages. Also the palette and the `TextArea` adapter.

use notewell_core::highlight::{highlight_line, highlighter_for, Span, SyntaxPalette, TokenKind};
use notewell_core::Language;
use std::path::Path;

fn spans_valid(line: &str, spans: &[Span]) -> Result<(), String> {
    let mut last = 0;
    for s in spans {
        if s.start < last || s.end <= s.start || s.end > line.len() {
            return Err(format!("bad span {s:?} after {last} in {line:?}"));
        }
        if !line.is_char_boundary(s.start) || !line.is_char_boundary(s.end) {
            return Err(format!("span {s:?} not on char boundary in {line:?}"));
        }
        last = s.end;
    }
    Ok(())
}

/// The text and kind of every span.
fn tokens(lang: Language, line: &str) -> Vec<(String, TokenKind)> {
    let spans = highlight_line(lang, line);
    spans_valid(line, &spans).expect("valid spans");
    spans
        .iter()
        .map(|s| (line[s.start..s.end].to_owned(), s.kind))
        .collect()
}

fn has(lang: Language, line: &str, text: &str, kind: TokenKind) -> bool {
    tokens(lang, line)
        .iter()
        .any(|(t, k)| t == text && *k == kind)
}

#[test]
fn languages_by_name_and_extension() {
    let cases = [
        ("main.rs", Language::Rust),
        ("x.H", Language::C),
        ("a.hpp", Language::Cpp),
        ("Program.cs", Language::CSharp),
        ("A.java", Language::Java),
        ("app.mjs", Language::JavaScript),
        ("comp.tsx", Language::TypeScript),
        ("s.py", Language::Python),
        ("m.go", Language::Go),
        ("Cargo.toml", Language::Toml),
        ("Cargo.lock", Language::Toml),
        ("package.json", Language::Json),
        ("ci.yml", Language::Yaml),
        ("run.sh", Language::Shell),
        ("Makefile", Language::Shell),
        ("Dockerfile", Language::Shell),
        ("build.ps1", Language::PowerShell),
        ("index.html", Language::Html),
        ("a.svg", Language::Xml),
        ("s.css", Language::Css),
        ("q.sql", Language::Sql),
        ("README.md", Language::Markdown),
        ("doc.markdown", Language::Markdown),
        ("page.mdx", Language::Markdown),
        (".gitignore", Language::Plain),
        ("notes.txt", Language::Plain),
        ("noextension", Language::Plain),
    ];
    for (name, lang) in cases {
        assert_eq!(Language::from_file_name(name), lang, "{name}");
    }
    assert_eq!(
        Language::from_path(Path::new("/a/b/lib.rs")),
        Language::Rust
    );
    assert_eq!(Language::Cpp.display_name(), "C++");
    assert_eq!(Language::Plain.display_name(), "Plain Text");
    assert!(Language::Markdown.is_markdown());
}

#[test]
fn rust_tokens() {
    let l = Language::Rust;
    let line = r##"pub fn go<'a>(x: &'a str) -> Vec<u8> { let c = 'x'; r#"raw"#; 0x1F // done"##;
    assert!(has(l, line, r##"r#"raw"#"##, TokenKind::String));
    assert!(has(l, line, "pub", TokenKind::Keyword));
    assert!(has(l, line, "fn", TokenKind::Keyword));
    assert!(has(l, line, "'a", TokenKind::Type));
    assert!(has(l, line, "str", TokenKind::Type));
    assert!(has(l, line, "Vec", TokenKind::Type));
    assert!(has(l, line, "'x'", TokenKind::String));
    assert!(has(l, line, "0x1F", TokenKind::Number));
    assert!(has(l, line, "// done", TokenKind::Comment));
    assert!(has(
        l,
        "#[derive(Debug)] struct S;",
        "#[derive(Debug)]",
        TokenKind::Attribute
    ));
    assert!(has(
        l,
        r#"let s = "a \" b";"#,
        r#""a \" b""#,
        TokenKind::String
    ));
    assert!(has(l, "x /* c */ y", "/* c */", TokenKind::Comment));
    assert!(has(l, "   * doc line", "* doc line", TokenKind::Comment));
    assert!(has(l, " */ let", "*/", TokenKind::Comment));
    assert!(has(l, " */ let", "let", TokenKind::Keyword));
    assert!(has(l, "for i in 0..10 {}", "0", TokenKind::Number));
    assert!(has(l, r#"b"bytes""#, r#"b"bytes""#, TokenKind::String));
}

#[test]
fn c_family_tokens() {
    assert!(has(
        Language::C,
        "#include <stdio.h>",
        "#include",
        TokenKind::Keyword
    ));
    assert!(has(
        Language::C,
        "#include <stdio.h>",
        "<stdio.h>",
        TokenKind::String
    ));
    assert!(has(
        Language::Cpp,
        "std::vector<int> v; // x",
        "int",
        TokenKind::Type
    ));
    assert!(has(
        Language::CSharp,
        r#"var p = @"C:\x";"#,
        r#"@"C:\x""#,
        TokenKind::String
    ));
    assert!(has(
        Language::Java,
        "@Override public void f()",
        "@Override",
        TokenKind::Attribute
    ));
    assert!(has(
        Language::JavaScript,
        "const s = `t ${x}`;",
        "`t ${x}`",
        TokenKind::String
    ));
    assert!(has(
        Language::TypeScript,
        "let n: number = 1.5e3;",
        "1.5e3",
        TokenKind::Number
    ));
    assert!(has(
        Language::Go,
        "s := `raw\\`",
        "`raw\\`",
        TokenKind::String
    ));
    assert!(has(
        Language::Go,
        "func main() {}",
        "func",
        TokenKind::Keyword
    ));
}

#[test]
fn scripting_tokens() {
    let py = Language::Python;
    assert!(has(py, "def f(): # note", "def", TokenKind::Keyword));
    assert!(has(py, "def f(): # note", "# note", TokenKind::Comment));
    assert!(has(
        py,
        r#"x = f"hi {y}""#,
        r#"f"hi {y}""#,
        TokenKind::String
    ));
    assert!(has(
        py,
        r#"d = """doc""" + 1"#,
        r#""""doc""""#,
        TokenKind::String
    ));
    assert!(has(py, "@property", "@property", TokenKind::Attribute));
    let sh = Language::Shell;
    assert!(has(sh, r#"echo "$HOME" # c"#, "# c", TokenKind::Comment));
    assert!(has(sh, "echo $# ${PATH}", "$#", TokenKind::Variable));
    assert!(has(sh, "echo $# ${PATH}", "${PATH}", TokenKind::Variable));
    assert!(has(sh, "if [ -f x ]; then", "then", TokenKind::Keyword));
    let ps = Language::PowerShell;
    assert!(has(
        ps,
        "If ($env:PATH -eq 'x') {}",
        "If",
        TokenKind::Keyword
    ));
    assert!(has(
        ps,
        "If ($env:PATH -eq 'x') {}",
        "$env:PATH",
        TokenKind::Variable
    ));
    assert!(has(
        ps,
        "If ($env:PATH -eq 'x') {}",
        "-eq",
        TokenKind::Keyword
    ));
    let sql = Language::Sql;
    assert!(has(
        sql,
        "select id from t -- all",
        "select",
        TokenKind::Keyword
    ));
    assert!(has(
        sql,
        "select id from t -- all",
        "-- all",
        TokenKind::Comment
    ));
    assert!(has(sql, "name VARCHAR(20)", "VARCHAR", TokenKind::Type));
}

#[test]
fn data_tokens() {
    let j = Language::Json;
    let line = r#"  "name": "notewell", "n": -1.5, "ok": true"#;
    assert!(has(j, line, r#""name""#, TokenKind::Key));
    assert!(has(j, line, r#""notewell""#, TokenKind::String));
    assert!(has(j, line, "-1.5", TokenKind::Number));
    assert!(has(j, line, "true", TokenKind::Keyword));
    let y = Language::Yaml;
    assert!(has(y, "  - name: Clone # c", "-", TokenKind::Marker));
    assert!(has(y, "  - name: Clone # c", "name", TokenKind::Key));
    assert!(has(y, "  - name: Clone # c", "# c", TokenKind::Comment));
    assert!(has(y, "on: [push]", "on", TokenKind::Key));
    assert!(has(y, "retries: 3", "3", TokenKind::Number));
    assert!(has(y, "url: http://x:1", "url", TokenKind::Key));
    let t = Language::Toml;
    assert!(has(
        t,
        "[workspace.package]",
        "[workspace.package]",
        TokenKind::Type
    ));
    assert!(has(t, "[[bin]]", "[[bin]]", TokenKind::Type));
    assert!(has(
        t,
        r#"serde = { version = "1" }"#,
        "serde",
        TokenKind::Key
    ));
    assert!(has(
        t,
        r#"serde = { version = "1" }"#,
        "version",
        TokenKind::Key
    ));
    assert!(has(
        t,
        r#"serde = { version = "1" }"#,
        r#""1""#,
        TokenKind::String
    ));
    assert!(has(t, "opt-level = 3 # fast", "3", TokenKind::Number));
    assert!(has(t, "opt-level = 3 # fast", "# fast", TokenKind::Comment));
    let c = Language::Css;
    assert!(has(
        c,
        "  color: #fff !important;",
        "color",
        TokenKind::Attribute
    ));
    assert!(has(
        c,
        "  color: #fff !important;",
        "#fff",
        TokenKind::Number
    ));
    assert!(has(c, ".card #main a:hover {", ".card", TokenKind::Tag));
    assert!(has(
        c,
        "@media (max-width: 10px) {",
        "@media",
        TokenKind::Keyword
    ));
    assert!(has(
        c,
        "@media (max-width: 10px) {",
        "10px",
        TokenKind::Number
    ));
}

#[test]
fn markup_tokens() {
    let m = Language::Markdown;
    assert!(has(
        m,
        "## Build, test",
        "## Build, test",
        TokenKind::Heading
    ));
    assert!(has(m, "```rust", "```rust", TokenKind::Code));
    assert!(has(m, "- item with `code`", "-", TokenKind::Marker));
    assert!(has(m, "- item with `code`", "`code`", TokenKind::Code));
    assert!(has(m, "1. **bold** and *em*", "1.", TokenKind::Marker));
    assert!(has(
        m,
        "1. **bold** and *em*",
        "**bold**",
        TokenKind::Strong
    ));
    assert!(has(m, "1. **bold** and *em*", "*em*", TokenKind::Emphasis));
    assert!(has(m, "> quoted [link](http://x)", ">", TokenKind::Marker));
    assert!(has(
        m,
        "> quoted [link](http://x)",
        "[link](http://x)",
        TokenKind::Link
    ));
    assert!(has(m, "![alt](a.png)", "![alt](a.png)", TokenKind::Link));
    assert!(has(m, "- [x] done", "[x]", TokenKind::Marker));
    assert!(has(m, "---", "---", TokenKind::Marker));
    assert!(tokens(m, "snake_case_name here").is_empty());
    let h = Language::Html;
    let line = r#"<a href="x.html" class='c'>T&amp;C</a> <!-- note -->"#;
    assert!(has(h, line, "<a", TokenKind::Tag));
    assert!(has(h, line, "href", TokenKind::Attribute));
    assert!(has(h, line, r#""x.html""#, TokenKind::String));
    assert!(has(h, line, "&amp;", TokenKind::Variable));
    assert!(has(h, line, "</a", TokenKind::Tag));
    assert!(has(h, line, "<!-- note -->", TokenKind::Comment));
    assert!(has(
        h,
        "  end of comment --> <b>",
        "end of comment -->",
        TokenKind::Comment
    ));
    assert!(has(
        Language::Xml,
        r#"<?xml version="1.0"?>"#,
        "<?xml",
        TokenKind::Tag
    ));
}

#[test]
fn plain_text_has_no_spans() {
    assert!(highlight_line(Language::Plain, "fn main() { \"x\" }").is_empty());
}

/// A tiny deterministic generator (no rand dependency).
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
}

#[test]
fn random_text_never_panics_and_spans_stay_valid() {
    // Every character that opens or closes a token somewhere (quotes, comment and regex
    // slashes, `*`, `#`, tags, raw-string `r#`), plus multi-byte text: accents, combining
    // marks, CJK, emoji with zero-width joiners and flags, a BOM and a stray CR.
    let alphabet: Vec<char> = concat!(
        "abcXYZ_09 \t.\"'`\\/*#<>!?-[](){}:;=,$@&%|~+^r",
        "\"\"\"''''//**##<<>>",
        "é漢字日本語中文한국어🙂👍🏽👨\u{200D}👩\u{200D}👧🇳🇿\u{301}\u{FEFF}\r",
    )
    .chars()
    .collect();
    let mut rng = Lcg(0x5eed);
    for round in 0..600 {
        let len = (rng.next() % 201) as usize;
        let line: String = (0..len)
            .map(|_| alphabet[(rng.next() as usize) % alphabet.len()])
            .collect();
        for lang in Language::ALL {
            let spans = highlight_line(lang, &line);
            if let Err(e) = spans_valid(&line, &spans) {
                panic!("round {round}, {lang:?}: {e}");
            }
        }
    }
}

#[test]
fn palette_differs_by_theme_and_covers_every_kind() {
    let dark = SyntaxPalette::for_visuals(true);
    let light = SyntaxPalette::for_visuals(false);
    for kind in TokenKind::ALL {
        assert_ne!(dark.color(kind), light.color(kind), "{kind:?}");
    }
}

#[test]
fn highlighter_adapter_uses_the_current_theme() {
    let hl = highlighter_for(Language::Rust);
    let runs = hl("// hi");
    assert_eq!(runs.len(), 1);
    assert_eq!((runs[0].0, runs[0].1), (0, 5));
    let dark = agg_gui::current_visuals().is_dark();
    assert_eq!(
        runs[0].2,
        SyntaxPalette::for_visuals(dark).color(TokenKind::Comment)
    );
}

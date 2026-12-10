//! Highlighting that carries state between lines (`highlight_line_from`, `LineState`): block
//! comments in every language that has them (nested in Rust), multi-line strings (Rust strings
//! and raw strings, Python triple quotes, template literals, Go raw strings, C# verbatim
//! strings, shell quotes, TOML), HTML comments and CDATA, and Markdown fenced code. Also the
//! `SyntaxHighlighter` adapter the editor installs, and that random text threaded through
//! every language keeps its spans valid. The one-line, no-context tokens are tested in
//! `highlighting.rs`.

use agg_gui::StatefulHighlighter;
use notewell_core::highlight::{
    highlight_line_from, LineState, Span, SyntaxHighlighter, SyntaxPalette, TokenKind,
};
use notewell_core::Language;

/// Each line's `(text, kind)` tokens and the state it ends in, threading the state from the top.
fn run(lang: Language, text: &str) -> Vec<(Vec<(String, TokenKind)>, LineState)> {
    let mut state = LineState::Code;
    text.split('\n')
        .map(|line| {
            let (spans, after) = highlight_line_from(lang, line, state);
            assert_valid(line, &spans);
            state = after;
            let tokens = spans
                .iter()
                .map(|s| (line[s.start..s.end].to_owned(), s.kind))
                .collect();
            (tokens, after)
        })
        .collect()
}

fn assert_valid(line: &str, spans: &[Span]) {
    let mut last = 0;
    for s in spans {
        assert!(
            s.start >= last && s.end > s.start && s.end <= line.len(),
            "bad span {s:?} in {line:?}"
        );
        assert!(line.is_char_boundary(s.start) && line.is_char_boundary(s.end));
        last = s.end;
    }
}

/// The whole of line `i` of `text` is one token of `kind`.
fn whole(lang: Language, text: &str, i: usize, kind: TokenKind) -> bool {
    let line = text.split('\n').nth(i).expect("line");
    run(lang, text)[i].0 == vec![(line.to_owned(), kind)]
}

fn has(lang: Language, text: &str, i: usize, token: &str, kind: TokenKind) -> bool {
    run(lang, text)[i]
        .0
        .iter()
        .any(|(t, k)| t == token && *k == kind)
}

#[test]
fn block_comments_span_lines_in_every_language_that_has_them() {
    let c_like = [
        Language::C,
        Language::Cpp,
        Language::CSharp,
        Language::Java,
        Language::JavaScript,
        Language::TypeScript,
        Language::Go,
        Language::Rust,
        Language::Sql,
        Language::Css,
        Language::Json,
    ];
    for lang in c_like {
        let text = "a /* open\nno star here\nclose */ b\n/* one line */ c";
        assert!(whole(lang, text, 1, TokenKind::Comment), "{lang:?}: inside");
        assert!(
            has(lang, text, 2, "close */", TokenKind::Comment),
            "{lang:?}: up to the close"
        );
        assert_eq!(run(lang, text)[2].1, LineState::Code, "{lang:?}: closed");
        assert!(
            !run(lang, text)[3].0.iter().any(|(t, _)| t == "c"),
            "{lang:?}: code after a one-line comment is not comment"
        );
    }
    let ps = "<# help\n.SYNOPSIS\n#> $x";
    assert!(whole(Language::PowerShell, ps, 1, TokenKind::Comment));
    assert!(has(Language::PowerShell, ps, 2, "$x", TokenKind::Variable));
}

#[test]
fn rust_block_comments_nest() {
    let text = "/* outer /* inner */\nstill outer */ let x = 1;";
    let lines = run(Language::Rust, text);
    assert!(matches!(lines[0].1, LineState::Comment { depth: 1, .. }));
    assert!(has(
        Language::Rust,
        text,
        1,
        "still outer */",
        TokenKind::Comment
    ));
    assert!(has(Language::Rust, text, 1, "let", TokenKind::Keyword));
    // Other languages do not nest: the first `*/` closes.
    let c = run(Language::C, "/* a /* b */ int x;");
    assert!(c[0]
        .0
        .iter()
        .any(|(t, k)| t == "int" && *k == TokenKind::Type));
}

#[test]
fn without_context_guesses_are_off() {
    // A C line starting `* x` in code is multiplication, not a doc-comment continuation.
    let text = "int y = a\n    * b;";
    assert!(!run(Language::C, text)[1]
        .0
        .iter()
        .any(|(_, k)| *k == TokenKind::Comment));
    let html = "<p>a --> b</p>";
    assert!(!run(Language::Html, html)[0]
        .0
        .iter()
        .any(|(_, k)| *k == TokenKind::Comment));
}

#[test]
fn rust_strings_and_raw_strings_span_lines() {
    let raw = "let s = r#\"first \"quoted\"\nsecond\nend\"#; let n = 1;";
    assert!(whole(Language::Rust, raw, 1, TokenKind::String));
    assert!(has(Language::Rust, raw, 2, "end\"#", TokenKind::String));
    assert!(has(Language::Rust, raw, 2, "let", TokenKind::Keyword));
    let plain = "let s = \"one\ntwo \\\" still\nthree\"; fn";
    assert!(whole(Language::Rust, plain, 1, TokenKind::String));
    assert!(has(Language::Rust, plain, 2, "fn", TokenKind::Keyword));
    let bytes = "b\"a\nb\" fn";
    assert!(has(Language::Rust, bytes, 1, "fn", TokenKind::Keyword));
}

#[test]
fn python_triple_quotes_span_lines() {
    for text in [
        "def f():\n    \"\"\"Doc\n    more doc\n    \"\"\"\n    return 1",
        "x = '''a\nmore\n''' ; return 1",
        "x = f\"\"\"a {y}\nmore\n\"\"\"\nreturn 1",
    ] {
        let lines = run(Language::Python, text);
        let inside = lines
            .iter()
            .position(|(_, s)| *s != LineState::Code)
            .expect("opens");
        assert!(
            whole(Language::Python, text, inside + 1, TokenKind::String),
            "{text:?}"
        );
        let last = text.split('\n').count() - 1;
        assert!(
            has(Language::Python, text, last, "return", TokenKind::Keyword),
            "{text:?}"
        );
    }
    // A one-line `"` string does not run on.
    assert_eq!(run(Language::Python, "x = \"open")[0].1, LineState::Code);
}

#[test]
fn template_literals_and_raw_strings_span_lines() {
    for lang in [Language::JavaScript, Language::TypeScript] {
        let text = "const s = `a\n${b} c\nd`; const e = 1;";
        assert!(whole(lang, text, 1, TokenKind::String), "{lang:?}");
        assert!(has(lang, text, 2, "const", TokenKind::Keyword), "{lang:?}");
        // `"` strings stop at the line end.
        assert_eq!(run(lang, "x = \"open")[0].1, LineState::Code);
    }
    let go = "s := `raw\nlines`\nfunc";
    assert!(has(Language::Go, go, 1, "lines`", TokenKind::String));
    assert!(has(Language::Go, go, 2, "func", TokenKind::Keyword));
    let cs = "var p = @\"C:\\\nmore\"; var q = 1;";
    assert!(has(Language::CSharp, cs, 1, "more\"", TokenKind::String));
    assert!(has(Language::CSharp, cs, 1, "var", TokenKind::Keyword));
    let sh = "echo \"one\ntwo\" # done";
    assert!(has(Language::Shell, sh, 1, "two\"", TokenKind::String));
    assert!(has(Language::Shell, sh, 1, "# done", TokenKind::Comment));
}

#[test]
fn toml_multiline_strings_span_lines() {
    let text = "a = \"\"\"\nline = 1\n\"\"\"\nb = 2";
    assert!(whole(Language::Toml, text, 1, TokenKind::String));
    assert!(has(Language::Toml, text, 3, "b", TokenKind::Key));
    let literal = "a = '''\n[not.a.table]\n'''";
    assert!(whole(Language::Toml, literal, 1, TokenKind::String));
}

#[test]
fn html_comments_and_cdata_span_lines() {
    let text = "<p>x</p> <!-- note\n<b>not a tag</b>\n--> <i>";
    assert!(whole(Language::Html, text, 1, TokenKind::Comment));
    assert!(has(Language::Html, text, 2, "-->", TokenKind::Comment));
    assert!(has(Language::Html, text, 2, "<i", TokenKind::Tag));
    let xml = "<a><![CDATA[x\n<y>\n]]></a>";
    assert!(whole(Language::Xml, xml, 1, TokenKind::String));
    assert!(has(Language::Xml, xml, 2, "</a", TokenKind::Tag));
}

#[test]
fn markdown_fenced_code_is_code_down_to_its_closing_fence() {
    let text = "# Title\n```rust\n# not a heading\n*not em*\n```\n## After";
    assert!(whole(Language::Markdown, text, 2, TokenKind::Code));
    assert!(whole(Language::Markdown, text, 3, TokenKind::Code));
    assert!(
        whole(Language::Markdown, text, 4, TokenKind::Code),
        "the closing fence"
    );
    assert!(
        whole(Language::Markdown, text, 5, TokenKind::Heading),
        "after the fence"
    );
    // A tilde fence closes only at a tilde fence at least as long.
    let tilde = "~~~~\n```\n~~~\n~~~~\n# H";
    assert!(whole(Language::Markdown, tilde, 1, TokenKind::Code));
    assert!(whole(Language::Markdown, tilde, 2, TokenKind::Code));
    assert!(whole(Language::Markdown, tilde, 4, TokenKind::Heading));
    // Inline code at the line start opens no fence.
    assert_eq!(
        run(Language::Markdown, "```x``` text")[0].1,
        LineState::Code
    );
}

#[test]
fn the_adapter_colours_with_the_theme_and_carries_state() {
    let hl = SyntaxHighlighter::new(Language::Rust);
    let (runs, state) = hl.highlight_line("/* open", &LineState::Code);
    let palette = SyntaxPalette::for_visuals(agg_gui::current_visuals().is_dark());
    assert_eq!(runs, vec![(0, 7, palette.color(TokenKind::Comment))]);
    let (runs, after) = hl.highlight_line("inside", &state);
    assert_eq!(runs, vec![(0, 6, palette.color(TokenKind::Comment))]);
    assert_eq!(after, state);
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
fn random_text_threaded_through_every_language_keeps_spans_valid() {
    let alphabet: Vec<char> = concat!(
        "abc_09 \t.\"'`\\/*#<>!?-[](){}:;=,$@&~r\n\n",
        "\"\"\"''''//**##<!--->]]>```~~~",
        "é漢字🙂👨\u{200D}👩\u{301}",
    )
    .chars()
    .collect();
    let mut rng = Lcg(0x5eed);
    for _ in 0..200 {
        let len = (rng.next() % 400) as usize;
        let text: String = (0..len)
            .map(|_| alphabet[(rng.next() as usize) % alphabet.len()])
            .collect();
        for lang in Language::ALL {
            run(lang, &text);
        }
    }
}

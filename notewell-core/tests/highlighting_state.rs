//! Highlighting that carries state between lines (`highlight_line_from`, `LineState`): block
//! comments in every language that has them (nested in Rust), multi-line strings (Rust strings
//! and raw strings, Python triple quotes, template literals, Go raw strings, C# verbatim
//! strings, shell quotes, TOML), HTML comments and CDATA, and Markdown fenced code; and the
//! constructs that must close again so the rest of the file is code (PowerShell escapes and
//! here-strings, shell escapes, comments and heredocs, JS/TS regexes, C++/C#/Java raw strings
//! and text blocks, HTML script/style raw text, indented Markdown fences, Rust attribute
//! strings; `highlighting_ends_in_code.rs` is the broad net over whole files). Also the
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

// ---------------------------------------------------------------------------
// Constructs that used to leave the rest of the file coloured as a comment or a string. Each
// asserts that the line after the construct ends in `LineState::Code` and is coloured as code.
// ---------------------------------------------------------------------------

/// The last line of `text` ends in `Code`, has no string or comment spans, and colours
/// `keyword` as a keyword.
fn back_to_code(lang: Language, text: &str, keyword: &str) {
    let lines = run(lang, text);
    let (tokens, state) = lines.last().expect("a line");
    assert_eq!(*state, LineState::Code, "{lang:?}: {text:?}");
    assert!(
        !tokens
            .iter()
            .any(|(_, k)| matches!(k, TokenKind::String | TokenKind::Comment)),
        "{lang:?}: last line still a string or comment: {tokens:?} in {text:?}"
    );
    assert!(
        tokens
            .iter()
            .any(|(t, k)| t == keyword && *k == TokenKind::Keyword),
        "{lang:?}: {keyword:?} is not a keyword: {tokens:?} in {text:?}"
    );
}

#[test]
fn powershell_backslash_is_not_an_escape() {
    let text = "$d = \"C:\\temp\\\"\nif ($x) { return }";
    assert_eq!(run(Language::PowerShell, text)[0].1, LineState::Code);
    back_to_code(Language::PowerShell, text, "return");
    // The backtick is the escape: `" does not close.
    let tick = "$q = \"say `\"hi`\" now\"\nif ($x) { return }";
    assert!(has(
        Language::PowerShell,
        tick,
        0,
        "\"say `\"hi`\" now\"",
        TokenKind::String
    ));
    back_to_code(Language::PowerShell, tick, "return");
}

#[test]
fn powershell_here_strings_close_at_the_line_start() {
    for (open, close) in [("@\"", "\"@"), ("@'", "'@")] {
        let text = format!(
            "$s = {open}\nsay \"hi\" and 'there' {close} not yet\n{close} | Out-File x\nif ($x) {{ return }}"
        );
        assert!(
            whole(Language::PowerShell, &text, 1, TokenKind::String),
            "{text:?}"
        );
        assert!(has(
            Language::PowerShell,
            &text,
            2,
            close,
            TokenKind::String
        ));
        assert_eq!(run(Language::PowerShell, &text)[2].1, LineState::Code);
        back_to_code(Language::PowerShell, &text, "return");
    }
}

#[test]
fn shell_escaped_quote_and_comment_after_a_separator() {
    let text = "echo it\\'s\nif true; then exit; fi";
    assert_eq!(run(Language::Shell, text)[0].1, LineState::Code);
    back_to_code(Language::Shell, text, "then");
    let text = "foo;# don't\nif true; then exit; fi";
    assert!(has(Language::Shell, text, 0, "# don't", TokenKind::Comment));
    back_to_code(Language::Shell, text, "then");
    // `$'…'` takes backslash escapes.
    back_to_code(
        Language::Shell,
        "x=$'it\\'s'\nif true; then exit; fi",
        "then",
    );
}

#[test]
fn shell_heredocs_are_strings_down_to_their_terminator() {
    for (open, end) in [
        ("cat <<EOF", "EOF"),
        ("cat << EOF > out.txt", "EOF"),
        ("cat <<-EOF", "\t\tEOF"),
        ("cat <<'EOF'", "EOF"),
        ("cat <<\"END_TEXT\" | grep x", "END_TEXT"),
        ("RUN <<EOT bash", "EOT"),
    ] {
        let text = format!("{open}\nit's $HOME \"x\n  EOF not yet\n{end}\nif true; then exit; fi");
        let lines = run(Language::Shell, &text);
        assert!(matches!(lines[0].1, LineState::Heredoc { .. }), "{text:?}");
        assert!(
            whole(Language::Shell, &text, 1, TokenKind::String),
            "{text:?}"
        );
        assert!(
            whole(Language::Shell, &text, 2, TokenKind::String),
            "{text:?}"
        );
        assert_eq!(lines[3].1, LineState::Code, "{text:?}");
        back_to_code(Language::Shell, &text, "then");
    }
    // A here-string and an arithmetic shift open no heredoc.
    for line in ["cat <<< \"$x\"", "echo $(( 1 << 2 ))", "(( y = x << n ))"] {
        assert_eq!(run(Language::Shell, line)[0].1, LineState::Code, "{line:?}");
    }
}

#[test]
fn makefiles_and_dockerfiles_end_in_code() {
    let makefile = "# Build it, don't ask\n\
CC ?= cc\n\
SRC := $(wildcard src/*.c) # the sources\n\
all: app\n\
\t@echo \"building $@\" ;# quiet\n\
\t$(CC) -o $@ $^ -DNAME='\"app\"'\n\
clean:\n\
\trm -f app *.o\n\
.PHONY: all clean\n\
if true; then exit; fi";
    back_to_code(Language::Shell, makefile, "then");
    let dockerfile = "FROM rust:1.88 AS build\n\
# It's a comment\n\
WORKDIR /app\n\
RUN apt-get update && \\\n\
    apt-get install -y git # don't cache\n\
RUN <<EOF\n\
echo \"it's a heredoc\n\
EOF\n\
ENV PATH=\"/app/bin:${PATH}\"\n\
CMD [\"app\", \"--port\", \"80\"]\n\
if true; then exit; fi";
    back_to_code(Language::Shell, dockerfile, "then");
}

#[test]
fn js_regex_literals_stay_on_their_line() {
    for lang in [Language::JavaScript, Language::TypeScript] {
        for line in [
            "p = p.replace(/\\/*$/, '');",
            "p = p.replace(/`/g, '');",
            "if (/[/'\"]+/.test(s)) x = 1;",
            "const r = /\\/\\*/gi;",
            "return /\"/.test(s);",
            "x = a ? /'/ : /`/;",
        ] {
            let text = format!("{line}\nconst y = 2;");
            assert!(
                run(lang, &text)[0]
                    .0
                    .iter()
                    .all(|(_, k)| *k != TokenKind::Comment),
                "{lang:?}: {line:?}"
            );
            assert_eq!(run(lang, &text)[0].1, LineState::Code, "{lang:?}: {line:?}");
            back_to_code(lang, &text, "const");
        }
        // Division is not a regex.
        let div = "const q = a / b / c; const s = (d) / 2 / `t`;";
        assert!(has(lang, div, 0, "`t`", TokenKind::String), "{lang:?}");
        assert!(has(lang, div, 0, "2", TokenKind::Number), "{lang:?}");
        let regex = "x = s.match(/a\\/b[/]/g);";
        assert!(
            has(lang, regex, 0, "/a\\/b[/]/g", TokenKind::String),
            "{lang:?}"
        );
    }
}

#[test]
fn cpp_raw_strings_span_lines() {
    for (open, close) in [
        ("auto s = R\"(", ")\";"),
        ("auto s = u8R\"xy(", ")\" )xy\";"),
        ("auto s = LR\"(", ")\";"),
    ] {
        let text = format!("{open}\n/* not a comment \"\n{close}\nreturn x;");
        assert!(
            whole(Language::Cpp, &text, 1, TokenKind::String),
            "{text:?}"
        );
        assert_eq!(run(Language::Cpp, &text)[2].1, LineState::Code, "{text:?}");
        back_to_code(Language::Cpp, &text, "return");
    }
    // The delimiter must match: `)"` alone does not close `R"xy(`.
    let text = "auto s = R\"xy(\n)\"\n)xy\";\nreturn x;";
    assert!(whole(Language::Cpp, text, 1, TokenKind::String));
    back_to_code(Language::Cpp, text, "return");
}

#[test]
fn java_text_blocks_span_lines() {
    let text = "String s = \"\"\"\n    /* not a comment \"\n    \"\"\";\nreturn x;";
    assert!(whole(Language::Java, text, 1, TokenKind::String));
    back_to_code(Language::Java, text, "return");
}

#[test]
fn csharp_raw_and_verbatim_strings_span_lines() {
    for (open, close) in [
        ("var s = \"\"\"", "\"\"\";"),
        ("var s = $$\"\"\"", "\"\"\";"),
        ("var s = \"\"\"\"", "\"\"\"\";"),
    ] {
        let text = format!("{open}\n/* not a comment \"\" \"\n{close}\nreturn x;");
        assert!(
            whole(Language::CSharp, &text, 1, TokenKind::String),
            "{text:?}"
        );
        back_to_code(Language::CSharp, &text, "return");
    }
    // Four quotes hold a run of three.
    let text = "var s = \"\"\"\"\n\"\"\" inside\n\"\"\"\";\nreturn x;";
    assert!(whole(Language::CSharp, text, 1, TokenKind::String));
    back_to_code(Language::CSharp, text, "return");
    // One-line raw strings.
    let one = "var s = \"\"\"a \"b\" c\"\"\"; return x;";
    assert!(has(Language::CSharp, one, 0, "return", TokenKind::Keyword));
    back_to_code(Language::CSharp, &format!("{one}\nreturn y;"), "return");
    // Verbatim strings double their quotes.
    let text = "var p = @\"say \"\"hi\n/* more \"\"x\"\"\"; return x;";
    assert!(has(Language::CSharp, text, 1, "return", TokenKind::Keyword));
    back_to_code(Language::CSharp, &format!("{text}\nreturn y;"), "return");
}

#[test]
fn html_script_and_style_are_raw_text() {
    let text = "<script>\nvar s = \"<!--\";\n</script>\n<p class=\"a\">x</p>";
    let lines = run(Language::Html, text);
    assert!(!lines[1].0.iter().any(|(_, k)| *k == TokenKind::Comment));
    assert_eq!(lines[1].1, run(Language::Html, text)[0].1);
    assert!(has(Language::Html, text, 2, "</script", TokenKind::Tag));
    assert_eq!(lines[3].1, LineState::Code);
    assert!(has(Language::Html, text, 3, "<p", TokenKind::Tag));
    let style = "<STYLE media=\"x\">a::before { content: \"<!--\"; }\n</style><p>";
    assert!(has(Language::Html, style, 1, "<p", TokenKind::Tag));
    assert_eq!(run(Language::Html, style)[1].1, LineState::Code);
    // On one line.
    let inline = "<script>if (a <!--b) x = '<!--';</script><p>";
    assert!(has(Language::Html, inline, 0, "<p", TokenKind::Tag));
    assert_eq!(run(Language::Html, inline)[0].1, LineState::Code);
    // XML has no raw-text elements.
    assert_eq!(run(Language::Xml, "<script>")[0].1, LineState::Code);
}

#[test]
fn markdown_fences_open_only_with_up_to_three_spaces() {
    let text = "    ```\n# Heading";
    assert_eq!(run(Language::Markdown, text)[0].1, LineState::Code);
    assert!(whole(Language::Markdown, text, 1, TokenKind::Heading));
    let text = "\t```\n# Heading";
    assert!(whole(Language::Markdown, text, 1, TokenKind::Heading));
    let text = "   ```\n# code\n    ```\n# still code\n   ```\n# Heading";
    assert!(whole(Language::Markdown, text, 3, TokenKind::Code));
    assert!(whole(Language::Markdown, text, 5, TokenKind::Heading));
}

#[test]
fn rust_attribute_strings_span_lines() {
    let text = "#[deprecated(note = \"use foo\n    instead\")]\nfn f() {}";
    let lines = run(Language::Rust, text);
    assert!(matches!(lines[0].1, LineState::String { .. }));
    assert!(has(
        Language::Rust,
        text,
        1,
        "    instead\"",
        TokenKind::String
    ));
    assert_eq!(lines[1].1, LineState::Code);
    back_to_code(Language::Rust, text, "fn");
}

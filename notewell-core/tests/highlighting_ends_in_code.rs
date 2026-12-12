//! A broad regression net for highlighting that carries state between lines: ordinary, valid
//! source in every language must end in `LineState::Code`. A construct the tokenizer
//! misreads (an escape it does not know, a regex taken for a comment, a heredoc it does not
//! track) tends to open a string or comment that never closes, colouring the rest of the
//! file; this catches that. It runs Notewell's own sources (`samples.rs`, which the web demo
//! shows) and a small realistic snippet per language. The construct-by-construct cases live in
//! `highlighting_state.rs`.
//!
//! The same texts, random edits of them and random text check the state-only scan the editor
//! runs over the lines it does not paint (`next_state_from`, the highlighter's `next_state`):
//! for every language, line by line, it must find the state `highlight_line_from` ends in.

use std::path::Path;

use agg_gui::StatefulHighlighter;
use notewell_core::highlight::{
    highlight_line_from, next_state_from, LineState, SyntaxHighlighter,
};
use notewell_core::samples::SAMPLE_FILES;
use notewell_core::Language;

/// The state each line of `text` ends in, threading it from the top.
fn states(lang: Language, text: &str) -> Vec<LineState> {
    let mut state = LineState::Code;
    text.lines()
        .map(|line| {
            state = highlight_line_from(lang, line, state).1;
            state
        })
        .collect()
}

/// `text` ends in `Code`; the message names the first line of the construct left open.
fn assert_ends_in_code(lang: Language, name: &str, text: &str) {
    let states = states(lang, text);
    if states.last().is_some_and(|s| *s != LineState::Code) {
        let open_from = states
            .iter()
            .rposition(|s| *s == LineState::Code)
            .map_or(0, |i| i + 1);
        let line = text.lines().nth(open_from).unwrap_or("");
        panic!(
            "{name} ({lang:?}) ends in {:?}, left open at line {}: {line:?}",
            states.last(),
            open_from + 1
        );
    }
}

#[test]
fn notewell_sources_end_in_code() {
    let mut checked = 0;
    for (path, text) in SAMPLE_FILES {
        let lang = Language::from_path(Path::new(path));
        if lang == Language::Plain {
            continue;
        }
        assert_ends_in_code(lang, path, text);
        checked += 1;
    }
    assert!(checked > 20, "only {checked} sample files highlighted");
}

const RUST: &str = r##"
//! Module docs with a quote: "it's
#![allow(dead_code)]
/* block /* nested */ still */
#[deprecated(note = "use `bar`
    instead")]
#[derive(Debug, Clone)]
struct S<'a> { name: &'a str, c: char }
fn f<'a>(s: &'a str) -> &'a str {
    let raw = r#"a "quoted" # thing"#;
    let multi = "one
two";
    let b = b'\'';
    let c = '"';
    'outer: loop { break 'outer; }
    let _ = (raw, multi, b, c);
    s
}
"##;

const C: &str = r#"
#include <stdio.h>
#define QUOTE '"'
/* a block
 * comment */
int main(void) {
    char c = '\'';
    const char *s = "a \"b\" // not a comment";
    printf("%s %c\n", s, c); // done
    return 0;
}
"#;

const CPP: &str = r#"
#include <string>
// It's C++
auto json = R"json({"a": "b /* c"})json";
auto lines = R"(
first */ "
)";
std::string s = u8"text";
int n = 1'000'000;
template <typename T> T id(T t) { return t; }
"#;

const CSHARP: &str = r#####"
using System;
// It's C#
var path = @"C:\temp\";
var quoted = @"say ""hi""
and more";
var name = $"x {y} \"z\"";
var raw = """
    { "a": "/* b" }
    """;
var raw4 = $$""""
    """ inside {{x}}
    """";
char c = '\'';
"#####;

const JAVA: &str = r#"
package demo;
// It's Java
@Override
public String toString() {
    String block = """
        <p>"/* not a comment"</p>
        """;
    char c = '\'';
    return "a \"b\"" + block + c;
}
"#;

const JAVASCRIPT: &str = r#"
// It's JavaScript
const trimmed = p.replace(/\/*$/, '');
const ticks = p.replace(/`/g, '');
const slash = /[/"'`]+/gi.test(s) ? a / b / c : `t ${x} '`;
const html = `<!-- ${a} -->
multi`;
if (/\/\*/.test(s)) { x = y / 2; }
function f() { return /"/.source; }
/* block
 * comment */
"#;

const TYPESCRIPT: &str = r#"
// It's TypeScript
interface P { name: string; }
const re: RegExp = /^'(.*)'$/;
const n = (a as number) / 2 / 3;
@Component({ selector: 'app' })
class A { f(): string { return s.replace(/"/g, "'"); } }
"#;

const PYTHON: &str = r##"
# It's Python
def f(x):
    """Doc "string"
    more"""
    s = 'it\'s'
    r = r"C:\temp\"" if x else rb'\d'
    t = f'''{x}
    '''
    return "#not a comment"  # a comment
"##;

const GO: &str = r#"
package main
// It's Go
import "fmt"
func main() {
    raw := `C:\temp\
multi`
    r := '\''
    fmt.Println("a \"b\"", raw, r) /* done */
}
"#;

const SHELL: &str = r#"
#!/usr/bin/env bash
# It's a script
set -euo pipefail
name="it's \"quoted\""
echo it\'s fine;# don't
echo $'a \'b\''
cat <<EOF > out.txt
it's $name "unclosed
EOF
cat <<-'END'
	literal $x '
	END
case "$1" in
  a) echo "a" ;;
esac
echo $(( 1 << 2 )) ${#arr[@]} $# a#b
"#;

const MAKEFILE: &str = "# It's a Makefile\n\
CC ?= cc\n\
SRC := $(wildcard src/*.c) # don't\n\
all: app\n\
\t@echo \"building $@\" ;# quiet\n\
\t$(CC) -o $@ $^ -DNAME='\"app\"'\n\
\tfor f in $$(ls); do echo $$f; done\n\
.PHONY: all\n";

const DOCKERFILE: &str = "# syntax=docker/dockerfile:1\n\
FROM rust:1.88 AS build\n\
# It's a Dockerfile\n\
RUN apt-get update && \\\n\
    apt-get install -y git # don't cache\n\
RUN <<EOF\n\
echo \"it's a heredoc\n\
EOF\n\
COPY --from=build /app/target/release/app /usr/local/bin/\n\
CMD [\"app\", \"--port\", \"80\"]\n";

const POWERSHELL: &str = r#"
# It's PowerShell
$dir = "C:\temp\"
$q = "say `"hi`" now"
$s = @"
"quoted" and 'single' $dir
"@
$t = @'
literal "@ not yet
'@ | Out-File x.txt
<# help
#>
if ($dir -eq 'it''s') { Write-Host "ok" }
"#;

const SQL: &str = r#"
-- It's SQL
SELECT 'it''s', "col" FROM t /* block
comment */ WHERE a = 'multi
line';
"#;

const HTML: &str = r#"
<!DOCTYPE html>
<!-- It's HTML -->
<html>
<head>
<style>
  a::before { content: "<!--"; }
</style>
<script>
  const s = "<!--";
  if (a <!--b) {}
</script>
<script src="x.js"></script>
</head>
<body><p class="a">It's &amp; done</p></body>
</html>
"#;

const XML: &str = r#"
<?xml version="1.0"?>
<!-- It's XML -->
<root a="it's">
  <![CDATA[ <not> "a tag"
  ]]>
</root>
"#;

const CSS: &str = r#"
/* It's CSS */
a::before { content: "it's"; color: #fff; }
.b { background: url('x.png'); }
"#;

const JSON: &str = r#"
{
  "a": "it's \"quoted\"",
  "b": [1, 2.5, true, null]
}
"#;

const YAML: &str = r#"
# It's YAML
a: "it's"
b: 'it''s'
c: |
  it's "text
"#;

const TOML: &str = r#"
# It's TOML
a = "it's \"q\""
b = '''
multi "line'''
c = """
x"""
[table]
"#;

const MARKDOWN: &str = r#"
# It's Markdown

- item
   ```rust
   let s = "unclosed
   ```
    ```
# Heading

~~~
code
~~~
"#;

/// Every snippet above: `(language, name, text)`.
const SNIPPETS: [(Language, &str, &str); 21] = [
    (Language::Rust, "Rust", RUST),
    (Language::C, "C", C),
    (Language::Cpp, "C++", CPP),
    (Language::CSharp, "C#", CSHARP),
    (Language::Java, "Java", JAVA),
    (Language::JavaScript, "JavaScript", JAVASCRIPT),
    (Language::TypeScript, "TypeScript", TYPESCRIPT),
    (Language::Python, "Python", PYTHON),
    (Language::Go, "Go", GO),
    (Language::Shell, "Shell", SHELL),
    (Language::Shell, "Makefile", MAKEFILE),
    (Language::Shell, "Dockerfile", DOCKERFILE),
    (Language::PowerShell, "PowerShell", POWERSHELL),
    (Language::Sql, "SQL", SQL),
    (Language::Html, "HTML", HTML),
    (Language::Xml, "XML", XML),
    (Language::Css, "CSS", CSS),
    (Language::Json, "JSON", JSON),
    (Language::Yaml, "YAML", YAML),
    (Language::Toml, "TOML", TOML),
    (Language::Markdown, "Markdown", MARKDOWN),
];

#[test]
fn realistic_snippets_end_in_code() {
    let snippets = SNIPPETS;
    for (lang, name, text) in snippets {
        assert_ends_in_code(lang, name, text);
    }
    // Every highlighted language is covered.
    for lang in Language::ALL {
        assert!(
            lang == Language::Plain || snippets.iter().any(|(l, _, _)| *l == lang),
            "no snippet for {lang:?}"
        );
    }
}

/// Thread `text` through `lang` line by line, checking at each line that the state-only scan
/// finds the state highlighting ends in, from the same state.
fn assert_next_state_matches(lang: Language, name: &str, text: &str) {
    let mut state = LineState::Code;
    for (n, line) in text.split('\n').enumerate() {
        let after = highlight_line_from(lang, line, state).1;
        assert_eq!(
            next_state_from(lang, line, state),
            after,
            "{name} as {lang:?}, line {n} {line:?} entered in {state:?}"
        );
        state = after;
    }
}

/// A small deterministic generator (xorshift), so a failure replays.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

#[test]
fn the_state_only_scan_ends_where_highlighting_ends() {
    // Every snippet and sample file in every language (a text in another language's
    // tokenizer reaches states its own never does).
    let texts = SNIPPETS
        .iter()
        .map(|(_, name, text)| (*name, *text))
        .chain(SAMPLE_FILES.iter().map(|(path, text)| (*path, *text)));
    for (name, text) in texts {
        for lang in Language::ALL {
            assert_next_state_matches(lang, name, text);
        }
    }
    // The adapter the editor installs answers with the same scan.
    for (lang, name, text) in SNIPPETS {
        let highlighter = SyntaxHighlighter::new(lang);
        let mut state = LineState::Code;
        for line in text.split('\n') {
            let (_, after) = highlighter.highlight_line(line, &state);
            assert_eq!(
                highlighter.next_state(line, &state),
                after,
                "{name}: {line:?}"
            );
            state = after;
        }
    }
    // Random edits of the snippets: delimiters, quotes, escapes and line breaks put in or
    // taken out, every language checked after each.
    let pieces = [
        "/*",
        "*/",
        "\"",
        "'",
        "`",
        "\\",
        "\n",
        "\"\"\"",
        "'''",
        "#",
        "//",
        "<!--",
        "-->",
        "<<EOF\n",
        "\nEOF\n",
        "@\"",
        "\"@",
        "r#\"",
        "\"#",
        "R\"x(",
        ")x\"",
        "${",
        "}",
        "```\n",
        "<script>",
        "</script>",
        "<![CDATA[",
        "]]>",
        "$'",
        "é",
        "漢",
        " ",
        "x",
    ];
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    for (_, name, snippet) in SNIPPETS {
        let mut text = snippet.to_owned();
        for round in 0..40 {
            let bounds: Vec<usize> = (0..=text.len())
                .filter(|&i| text.is_char_boundary(i))
                .collect();
            let at = bounds[rng.below(bounds.len())];
            if rng.below(3) == 0 {
                let end = bounds
                    [(bounds.partition_point(|&b| b <= at) + rng.below(6)).min(bounds.len() - 1)];
                text.replace_range(at..end.max(at), "");
            } else {
                text.insert_str(at, pieces[rng.below(pieces.len())]);
            }
            for lang in Language::ALL {
                assert_next_state_matches(lang, &format!("{name} edit {round}"), &text);
            }
        }
    }
    // Random text from an alphabet of delimiters.
    let alphabet: Vec<char> = concat!(
        "abc_09 \t.\"'`\\/*#<>!?-[](){}:;=,$@&~r\n\n",
        "\"\"\"''''//**##<!--->]]>```~~~",
        "é漢字🙂",
    )
    .chars()
    .collect();
    for n in 0..300 {
        let len = rng.below(400);
        let text: String = (0..len)
            .map(|_| alphabet[rng.below(alphabet.len())])
            .collect();
        for lang in Language::ALL {
            assert_next_state_matches(lang, &format!("random text {n}"), &text);
        }
    }
}

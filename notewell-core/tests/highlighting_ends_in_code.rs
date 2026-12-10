//! A broad regression net for highlighting that carries state between lines: ordinary, valid
//! source in every language must end in `LineState::Code`. A construct the tokenizer
//! misreads (an escape it does not know, a regex taken for a comment, a heredoc it does not
//! track) tends to open a string or comment that never closes, colouring the rest of the
//! file; this catches that. It runs Notewell's own sources (`samples.rs`, which the web demo
//! shows) and a small realistic snippet per language. The construct-by-construct cases live in
//! `highlighting_state.rs`.

use std::path::Path;

use notewell_core::highlight::{highlight_line_from, LineState};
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

#[test]
fn realistic_snippets_end_in_code() {
    let snippets = [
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

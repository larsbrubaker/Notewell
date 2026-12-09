# Notewell

*Nota bene* for your files: a fast, tabbed notepad for reading and editing code and Markdown,
with a folder sidebar so the rest of the folder is one click away. Written in Rust on
[agg-gui](https://github.com/larsbrubaker/agg-gui); runs natively on Windows, macOS and Linux,
and in the browser.

[![Notewell](readme_hero.png)](https://larsbrubaker.github.io/Notewell/)

[**Try it in your browser**](https://larsbrubaker.github.io/Notewell/) — the demo opens
Notewell's own source code.

## Features

- **Tabs** — open many files at once; an unsaved file shows a dot. Single-click in the sidebar
  opens a preview tab that the next click replaces; edit it or double-click to keep it.
- **Code** — syntax colouring chosen by file extension, line numbers, word wrap.
- **Markdown, natively** — a rendered view you can type in, the source, or both side by side.
- **Folder sidebar** — the folder you are working in, as a tree (Ctrl+B to hide).
- **Your files stay yours** — encoding (UTF-8, UTF-8 with BOM, UTF-16) and line endings
  (LF, CRLF, CR) are kept on save and shown in the status bar; a file that is not valid text
  opens read-only, and saves replace the file only once the new copy is fully written.
- **Languages** — Rust, C, C++, C#, Java, JavaScript, TypeScript, Python, Go, TOML, JSON,
  YAML, shell, PowerShell, HTML, XML, CSS, SQL and Markdown.
- **Picks up where you left off** — open tabs, including unsaved text, come back next time.

## Build and run

Notewell builds against agg-gui as a sibling checkout (see `CLAUDE.md`); the easiest way to get
everything is the [rust-apps](https://github.com/larsbrubaker/rust-apps) superproject:

```sh
git clone --recurse-submodules https://github.com/larsbrubaker/rust-apps.git
cd rust-apps/Notewell
cargo run --release -p notewell-native -- path/to/a/folder-or-file
```

## Keyboard

| Keys | Action |
|---|---|
| Ctrl+N / Ctrl+O / Ctrl+Shift+O | New tab / open files / open folder |
| Ctrl+S / Ctrl+Shift+S / Ctrl+Alt+S | Save / save as / save all |
| Ctrl+W, middle-click a tab | Close tab |
| Ctrl+PageDown / Ctrl+PageUp | Next / previous tab |
| Ctrl+B | Show or hide the sidebar (outside the Markdown editor, where it is bold) |

On macOS, Cmd takes the place of Ctrl.

## License

MIT. Cascadia Code is © Microsoft, under the SIL Open Font License 1.1
(`notewell-core/assets/fonts/CascadiaCode-LICENSE-OFL.txt`).

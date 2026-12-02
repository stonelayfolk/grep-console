# Grep Console for OpenIDEA

[中文](README.md)

Highlight Run and Debug console output by regular expression — the way Grep
Console does in IntelliJ IDEA. Colour a whole line or just the matched text with
foreground/background colours and bold, italic, underline, strikethrough or dim.
Rules live in a tool window with a live preview, presets, import/export, a
"highlight selection" command and a log-text filter.

![Rule editor](screenshots/rules.png)

## Features

- **Console highlighting** through OpenIDEA's API 1.12
  (`host::set_console_rules`): the IDE colours each stdout/stderr line of the
  Run and Debug consoles. The first enabled whole-line rule that matches styles
  the line; match-only rules layer on the matched text, earlier rules winning
  overlaps.
- **Rule editor**: add, duplicate, delete, reorder, enable/disable, a live test
  box, five text styles, and four colour fields — **foreground**, **background**,
  **status bar** and **console**. New rules default to whole-line matching.
- **Flexible colour values**: HEX (`#ff0000` / `#f00`), `rgb(r,g,b)`, or a palette
  name. HEX/RGB values are mapped to the nearest ANSI palette colour before
  dispatch, because the console API only accepts palette names.
- **Presets**: log levels, Spring Boot, SQL (MyBatis — Preparing / Parameters /
  result headers), HTTP status. All preset rules are whole-line.
- **Preview page**: a realistic sample log rendered with the current rules, plus
  "Use Selection".
- **Filter page**: paste text (or take the editor selection) and keep or drop
  lines by regex, with original line numbers and highlighted matches.

![Log filter](screenshots/filter.png)

- **Import / Export**: JSON in a modal, for backups or moving rules between
  machines.
- **Status bar**: `Grep: N` with the active rule count; click to open the panel.
- **Commands**: open the panel, toggle highlighting, highlight the current
  selection, restore the defaults.
- **Bilingual UI**, Chinese by default. Use the 中/EN button in the panel header,
  or set the language in Settings › Plugins › Grep Console. Invalid rules show
  the exact reason on hover.
- **Donate**: the ♥ 赞赏 button opens the author's WeChat donation QR.

![Donation](screenshots/donate.png)

## Build

```sh
./build.sh
```

or manually:

```sh
cargo build --release --target wasm32-wasip2
mkdir -p dist
cp target/wasm32-wasip2/release/openidea_plugin_grep_console.wasm dist/plugin.wasm
```

Run `cargo test` for the unit tests. The page is a single HTML fragment
(`src/page.html`); without `window.openidea` it runs in demo mode with sample
data, so it can be opened in a browser for a quick look.

## Install

In OpenIDEA: **Settings › Plugins › Marketplace**, search for "Grep Console",
or install `stonelayfork.grep-console.0.1.1.oiplugin` from this repository's
releases via **Settings › Plugins › Install Plugin from Disk…**.

## License

Apache-2.0. See [LICENSE](LICENSE).

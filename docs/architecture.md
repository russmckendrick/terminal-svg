# How terminal-svg works

The pipeline is four stages, each a module that only talks to the next:

```
capture/          term/              render/            font/
bytes from  ──▶   avt VT engine ──▶  grid → SVG    ◀──  subset → WOFF2
PTY | stdin       final screen       chrome, text       base64 @font-face
| file            as styled runs     rects, lines
```

## 1. Capture (`src/capture/`)

Three sources produce the same thing — raw bytes:

- **PTY** (`pty.rs`): the command is spawned under a pseudo-terminal via
  `portable-pty`, so `isatty()` is true and programs emit colour and
  interactive output. `TERM=xterm-256color` and `COLORTERM=truecolor` are
  set. A reader thread drains the master side; the main thread waits on the
  child with an optional timeout (kill + keep whatever was captured).
- **stdin / file** (`input.rs`): read to end, nothing clever.

Recording is a layer of its own. A `Session` (`session.rs`) owns the PTY, the
child process and the asciicast being written, and knows nothing about who is
driving it. Three front ends sit on top:

- **`rec`** (`record.rs`) mirrors a session to your terminal and passes your
  keystrokes and window resizes through.
- **The Mac app** (`src/app/recording.rs`) shows a session's terminal in its
  window and turns key presses into the bytes a terminal would send.
- **The MCP server** (`src/mcp/`) drives one with no terminal at all: it
  types, presses keys (`keys.rs`), and waits for text to appear. With nobody
  there to answer when a program asks its terminal a question (cursor
  position, device type, background colour), the session answers.

Every event is flushed as it happens, so a recording can be followed live and
survives the process being killed. Reads are decoded as one stream, so a
character split across two of them arrives whole.

## 2. Interpret (`src/term/`)

The bytes are fed through [avt](https://github.com/asciinema/avt),
asciinema's virtual terminal. This is the fidelity core: carriage-return
progress bars, `ESC[K` clears, cursor-up repaints, scroll regions and wide
characters all resolve exactly as a real terminal would resolve them. We
read back `lines()` — scrollback plus visible screen — so output height
follows content rather than the terminal size.

One wrinkle: a VT treats `\n` as strict "move down" (index). On a real
terminal it's the tty driver's ONLCR that turns program `\n` into `\r\n`.
PTY captures already contain `\r\n`; piped/file input has bare `\n`, so
`normalize_newlines` emulates the line discipline (idempotently).

Each grid row is collapsed into **styled runs** (`screen.rs`): maximal
horizontal spans sharing identical *resolved* attributes. Resolution happens
here, not in the SVG layer — inverse swaps fg/bg, faint blends fg 50% toward
the effective bg, indexed colours become concrete RGB via the theme, blink
renders static. Wide (2-cell) characters always get their own run.

## 3. Render (`src/render/`)

Layout metrics come from the actual bundled font via `ttf-parser`
(`metrics.rs`): cell width from the 'M' advance, baseline from
ascender/descender centred in the line box, underline/strikeout position
and thickness from the font's `post`/`OS/2` tables. Because the same font
is embedded in the output, geometry and glyphs can't disagree.

The document (`svg.rs`) is assembled with plain `write!` templating in
layers:

1. `feDropShadow` filter + window body `<rect rx="10">` (`chrome.rs`),
   traffic lights, centred title;
2. background rects — one per run with a non-default background, exactly
   `line_h` tall so rows tile without seams;
3. text runs — one `<text x y>` per space-free segment (`text.rs`);
4. underline/strikethrough as real `<line>` elements (CSS
   `text-decoration` is unreliable across SVG renderers).

Two renderer-compatibility rules are load-bearing:

- **No space glyphs, ever.** Chrome ignores `xml:space="preserve"` and
  collapses whitespace, which would shift columns. Every run is split into
  space-free segments, each with an explicit `x`. Spaces carry no visual
  information anyway — backgrounds and decorations are separate elements.
- **Uncovered characters get isolated.** Anything the bundled font can't
  render (emoji) is split into its own single-char run before rendering, so
  the viewer's fallback font can advance however it likes without pushing
  later columns out of alignment.

## 4. Embed (`src/font/`)

`build.rs` deflate-compresses the vendored JetBrainsMono Nerd Font Mono
faces (Regular + Bold) into `OUT_DIR`; `assets.rs` bakes them into the
binary and decompresses once at runtime (~5 MB binary instead of ~7).

Per screenshot, `subset.rs` collects the characters each weight actually
uses (bold runs → Bold face, everything else + the title → Regular),
subsets with `allsorts`, encodes WOFF2 with `ttf2woff2` (pure Rust), and
inlines the result as base64 `@font-face` blocks. Typical cost: a few KB.

Two constraints discovered the hard way:

- The subsetter must **keep a Unicode cmap** — `allsorts` with
  `CmapTarget::Unicode` does; typst's `subsetter` crate strips cmap
  entirely and browsers reject the font.
- Emoji are deliberately **not** subset: JetBrains Mono has no colour
  emoji, and monochrome subsets can't carry them. The font-family chain
  ends in `Apple Color Emoji / Segoe UI Emoji / Noto Color Emoji` so they
  render natively everywhere.

## PNG output (`src/png.rs`)

PNGs are the static SVG rasterized by [resvg](https://github.com/linebender/resvg)
in-process. resvg doesn't read embedded WOFF2, so it is given the bundled
faces directly, registered under the family name the SVG uses; system fonts
are loaded only for titles and emoji. The MCP server's previews come out of
the same code.

## Secrets (`src/secrets.rs`)

The MCP server checks each recording for credentials in known formats. It
searches the visible text, the raw stream (window titles and links hide in
escape sequences), and every rendered screen, since a program that redraws
with cursor movement never emits a token in one piece. `edit` masks with the
same visible-text pass.

## The Mac app (`src/app/`)

Built with [GPUI](https://gpui.rs) and [GPUI Kit](https://gpui-kit.com), only
with the `app` feature and only on macOS. One binary is the app, the command
and the MCP server: the bundle's Info.plist sets `TERMINAL_SVG_LAUNCH`, which
is how it knows it was opened from Finder. Typed in a terminal, `terminal-svg
app` asks macOS to open the bundle it lives in.

- `document.rs` holds what's open, its edits and undo, and writes it out. It
  knows nothing about the app.
- `pipeline::preview` gives the app the same layout and frames the export
  uses, and `stage.rs` paints them, down to splitting text into the same
  pieces, so the two can't drift apart.
- `timeline.rs` works out commands and pauses from a recording, and maps
  recorded time to playing time.
- `app/update.rs` finds, checks and installs a new version with tools that are
  part of macOS, and `app/updates.rs` holds where that has got to.
- `render/shapes.rs` draws the Powerline shapes (U+E0B0 to U+E0BF) to fit the
  cell, for the SVG and the app's preview alike; a font draws them at its own
  height.
- `live.rs` is how the app follows an assistant. The MCP server keeps a small
  file beside a recording while it's being made; the app reads that and the
  recording, and asks for a stop by leaving a file of its own.

## Testing

- **Unit tests** live next to the code (theme parsing, 256-colour cube math,
  run merging, VT edge cases like cursor-up redraws).
- **Golden tests** (`tests/golden.rs`) render every fixture in
  `tests/fixtures/*.ansi` with a fixed config and string-compare against
  `tests/golden/*.svg`. Rendering changes are reviewed as golden diffs:
  `UPDATE_GOLDEN=1 cargo test --test golden`.
- **PTY integration tests** (`tests/pty.rs`) spawn real commands and assert
  on captured colour and timeout enforcement.
- **Session tests** (`tests/session.rs`) drive the recorder directly:
  waiting, input, time limits, and stopping programs that refuse to stop.
- **MCP tests** (`tests/mcp.rs`) start the real binary and speak JSON-RPC to
  it, as a client would.
- **App pictures**: `python3 scripts/app-screenshots.py` works the real app
  through each screen with GPUI Kit's driver and takes the docs' screenshots.
- **Visual sweep**: `./scripts/gallery.sh` renders all fixtures × themes
  into `gallery.html`. For spot checks use headless Chrome — Quick Look
  does not load embedded WOFF2.
